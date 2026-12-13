//! Orkestrasi perangkat dan layanan untuk mode operasional.
//!
//! UI mengantre peristiwa lewat [`crate::ui::Bridge`]. Modul ini menjalankan
//! satu utas latar yang:
//!
//! * memantau pengendali palang — LAN (`GEvent.xml`) atau Ureka (serial) —
//!   lalu mengirim [`Event::LaneObserved`] dan [`Event::VehicleSelected`];
//! * membaca pembaca kartu standar/tiket dan mengirim [`Event::CardScanned`];
//! * meneruskan perintah prepaid ke layanan prepaid lewat Socket.IO dan
//!   menerjemahkan balasannya menjadi [`Event`] untuk controller;
//! * membuka palang untuk [`Outcome::OpenGate`] dan mencetak struk untuk
//!   [`Outcome::Print`];
//! * melaporkan kesehatan perangkat ke UI dan mencoba menyambung ulang.
//!
//! Yang belum tersedia di mesin ini adalah kanal Socket.IO klien: crate
//! `rust_socketio` belum disertakan pada build pertama. Perintah prepaid
//! tetap dicatat lalu diteruskan ke [`PrepaidLink::send`] — titik sambung
//! tunggal yang bisa diisi klien Socket.IO tanpa mengubah controller.

#![allow(dead_code)]

use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::config::{ControllerKind, TerminalConfig};
use crate::controller::core::{Clock, Controller, Event, Mode, Outcome};
use crate::domain::{GateDirection, LaneStatus, VehicleKind};
use crate::nett::checkin::{self, CheckinRequest};
use crate::nett::confirm::{self, ConfirmRequest};
use crate::controller::prepaid::ExitReceipt;
use crate::controller::prepaid::BillDisplay;
use crate::ui::{Bridge, DeviceHealth, InboxEvent};

/// Mulai utas pengendali.
pub fn spawn(
    config: &TerminalConfig,
    bridge: Arc<Bridge>,
    state: Option<PathBuf>,
) -> Arc<AtomicBool> {
    let config = config.clone();
    let running = Arc::new(AtomicBool::new(true));
    let flag = running.clone();
    std::thread::Builder::new()
        .name("parkir-controller".into())
        .spawn(move || {
            let runtime = Runtime::new(config, bridge, state, flag);
            runtime.run();
        })
        .expect("utas pengendali tidak bisa dibuat");
    running
}

/// Kanal perintah prepaid. Implementasi kosong ini mencatat perintah; ganti
/// dengan klien Socket.IO bila layanan prepaid sudah tersedia.
pub trait PrepaidLink: Send {
    fn send(&mut self, command: &crate::nett::prepaid::PrepaidCommand) -> Result<(), String>;
}

#[derive(Default)]
pub struct LoggingLink;

impl PrepaidLink for LoggingLink {
    fn send(&mut self, command: &crate::nett::prepaid::PrepaidCommand) -> Result<(), String> {
        tracing::info!(
            event = command.event(),
            "perintah prepaid dikirim (kanal log)"
        );
        Ok(())
    }
}

struct Runtime {
    config: TerminalConfig,
    bridge: Arc<Bridge>,
    controller: Controller,
    link: Box<dyn PrepaidLink>,
    last_lane: Option<(LaneStatus, VehicleKind)>,
    last_lan_poll: Instant,
    last_ping: Instant,
    device_error: Option<String>,
    gate: Option<GateDevice>,
    reader: Option<crate::driver::serial::CardReader>,
    reader_ready_at: Instant,
    running: Arc<AtomicBool>,
    active_audio: Option<Child>,
    active_audio_is_welcome: bool,
    pending_inquiry_id: Option<String>,
}

enum GateDevice {
    Lan {
        doors: crate::nett::gate::DoorMapping,
    },
    Ureka(crate::driver::ureka::UrekaGate),
}

impl Runtime {
    fn new(
        config: TerminalConfig,
        bridge: Arc<Bridge>,
        state: Option<PathBuf>,
        running: Arc<AtomicBool>,
    ) -> Self {
        let mut controller = Controller::new(config.clone(), Mode::Operational, Default::default());
        if let Some(dir) = state {
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join("kontrol-sesi.sqlite");
            match crate::ledger::Recorder::open(Some(&path)) {
                Ok(recorder) => controller = controller.with_recorder(recorder),
                Err(error) => tracing::warn!("{error}"),
            }
        }
        Self {
            config,
            bridge,
            controller,
            link: Box::new(LoggingLink),
            last_lane: None,
            last_lan_poll: Instant::now(),
            last_ping: Instant::now(),
            device_error: None,
            gate: None,
            reader: None,
            reader_ready_at: Instant::now(),
            running,
            active_audio: None,
            active_audio_is_welcome: false,
            pending_inquiry_id: None,
        }
    }

    fn run(mut self) {
        if !self.running.load(Ordering::Relaxed) {
            return;
        }
        self.connect_gate();
        self.connect_reader();
        self.report_health();
        while self.running.load(Ordering::Relaxed) {
            let started = Instant::now();
            self.read_events();
            self.poll_gate();
            self.poll_reader();
            self.poll_audio();
            let reaction = self.controller.poll(&Clock::system());
            self.dispatch(reaction);
            self.process_outcomes();
            if self.last_ping.elapsed() >= Duration::from_secs(3) {
                self.last_ping = Instant::now();
                if self.gate.is_none() {
                    self.connect_gate();
                }
                if self.reader.is_none() {
                    self.connect_reader();
                }
                self.report_health();
            }
            let spent = started.elapsed();
            if spent < Duration::from_millis(120) {
                std::thread::sleep(Duration::from_millis(120) - spent);
            }
        }
    }

    fn poll_audio(&mut self) {
        let Some(child) = self.active_audio.as_mut() else {
            return;
        };
        match child.try_wait() {
            Ok(Some(_)) => {
                self.active_audio = None;
                if self.active_audio_is_welcome {
                    self.controller.welcome_audio_finished(Instant::now());
                }
                self.active_audio_is_welcome = false;
            }
            Ok(None) if self.active_audio_is_welcome => self.controller.welcome_audio_playing(),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!("status suara gagal dibaca: {error}");
                self.active_audio = None;
                if self.active_audio_is_welcome {
                    self.controller.welcome_audio_finished(Instant::now());
                }
                self.active_audio_is_welcome = false;
            }
        }
    }

    fn stop_audio(&mut self) {
        if let Some(mut child) = self.active_audio.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.active_audio_is_welcome = false;
        self.controller.welcome_audio_playing();
    }

    fn connect_gate(&mut self) {
        match self.config.controller {
            ControllerKind::Ureka => {
                let path = self.config.ureka_serial_port.trim();
                if path.is_empty() {
                    let message = "Port serial Ureka belum diatur";
                    tracing::warn!("{message}");
                    self.device_error = Some(message.into());
                    return;
                }
                match crate::driver::ureka::UrekaGate::open(
                    path,
                    self.config.ureka_baud_rate,
                    self.config.is_ureka_turnstile_left,
                ) {
                    Ok(gate) => {
                        tracing::info!("pengendali Ureka tersambung di {path}");
                        self.gate = Some(GateDevice::Ureka(gate));
                    }
                    Err(error) => {
                        tracing::warn!("{error}");
                        self.device_error = Some(error);
                    }
                }
            }
            ControllerKind::Lan => {
                // Alamat pengendali LAN dipakai oleh lapisan jaringan yang
                // memasang klien HTTP; pemetaan kolom disimpan terpisah.
                self.gate = Some(GateDevice::Lan {
                    doors: crate::nett::gate::DoorMapping::default(),
                });
            }
        }
    }

    fn connect_reader(&mut self) {
        match crate::driver::serial::CardReader::open(&self.config) {
            Ok(reader) => {
                tracing::info!(
                    "pembaca {} tersambung di {}",
                    reader.kind().label(),
                    reader.path()
                );
                self.reader = Some(reader);
            }
            Err(error) => {
                tracing::warn!("{error}");
                self.device_error = Some(error);
                self.reader_ready_at = Instant::now() + Duration::from_secs(4);
            }
        }
    }

    /// Peristiwa dari UI: perintah prepaid diteruskan ke kanal prepaid.
    fn read_events(&mut self) {
        // Hanya perintah prepaid yang ditujukan ke runtime. Event lain
        // (kesehatan, log, hasil check-in) tetap harus dibaca UI.
        for command in self.bridge.take_commands() {
            match self.link.send(&command) {
                Ok(()) => {}
                Err(error) => self.push_log(format!("Prepaid: {error}")),
            }
        }
    }

    fn poll_gate(&mut self) {
        let gate_ready = self.controller.effective_lane(Instant::now());
        let vehicle = self.controller.lane.vehicle;
        let mut observed = None;
        match self.gate.as_mut() {
            Some(GateDevice::Lan { doors }) => {
                // Jangan panggil curl lebih sering daripada interval pantau.
                if self.last_lan_poll.elapsed()
                    < Duration::from_millis(self.config.lan_poll_ms.max(200))
                {
                    return;
                }
                self.last_lan_poll = Instant::now();
                match poll_lan(&self.config) {
                    Ok((door1, door2)) => {
                        self.device_error = None;
                        observed = Some((doors.lane(door1, door2), VehicleKind::Unknown));
                    }
                    Err(error) => self.device_error = Some(error),
                }
            }
            Some(GateDevice::Ureka(gate)) => {
                let messages = match gate.poll() {
                    Ok(messages) => messages,
                    Err(error) => {
                        self.gate = None;
                        self.device_error = Some(error);
                        self.last_lane = None;
                        *self.bridge.detected_vehicle.lock().unwrap() = None;
                        *self.bridge.gate_is_open.lock().unwrap() = false;
                        self.report_health();
                        return;
                    }
                };
                if !messages.is_empty() {
                    *self.bridge.controller_inputs.lock().unwrap() = [
                        gate.status.loop_detected,
                        gate.status.gate_ready,
                        gate.status.mobil_loop,
                        gate.status.bus_loop,
                    ];
                    observed = Some((
                        LaneStatus {
                            loop_detected: gate.status.loop_detected,
                            gate_ready: gate.status.gate_ready,
                        },
                        gate.status.vehicle(self.config.is_multi_loop),
                    ));
                }
            }
            None => {}
        }
        if let Some((status, vehicle)) = observed {
            self.observe(status, vehicle);
                                } else {
            let _ = (gate_ready, vehicle);
        }
    }

    /// Kirim status lajur dan kendaraan ke controller; abaikan yang tidak
    /// berubah agar layar tidak berkedip.
    fn observe(&mut self, status: LaneStatus, vehicle: VehicleKind) {
        if let Some((last_status, last_vehicle)) = self.last_lane {
            if last_status == status && last_vehicle == vehicle {
                return;
            }
        }
        self.last_lane = Some((status, vehicle));
        *self.bridge.detected_vehicle.lock().unwrap() = status.loop_detected.then_some(vehicle);
        *self.bridge.gate_is_open.lock().unwrap() = !status.gate_ready;
        // Controller UI adalah instance terpisah: cerminkan status lajur agar
        // halaman sukses bisa kembali ke awal ketika palang tutup/loop ON.
        self.bridge.push_event(InboxEvent::LaneObserved(status));
        for event in [Event::LaneObserved(status), Event::VehicleSelected(vehicle)] {
            let reaction = self.controller.handle(event, &Clock::system());
            self.dispatch(reaction);
        }
    }

    fn poll_reader(&mut self) {
        // Jenis pembaca bisa diubah dari pengaturan; sambungkan ulang bila
        // pembaca yang terbuka tidak lagi sesuai.
        if self
            .reader
            .as_ref()
            .is_some_and(|reader| !reader.matches(self.config.reader_kind))
        {
            self.reader = None;
        }
        if self.reader.is_none() {
            if Instant::now() >= self.reader_ready_at {
                self.connect_reader();
            }
            return;
        }
        let mut start_deduct = None;
        let qprox = self
            .config
            .reader_manufacturer
            .eq_ignore_ascii_case("qprox")
            || self.config.reader_manufacturer.eq_ignore_ascii_case("mkp");
        if qprox {
            if let Some(reader) = self.reader.as_mut() {
                if !self.controller.lane.status.loop_detected {
                    reader.reset_qprox_cycle();
                } else if self.controller.lane.status.accepts_transaction() {
                    reader.start_balance_read();
                } else {
                    reader.forget_pending();
                }
            }
        }
        let lines = match self.reader.as_mut() {
            Some(reader) => reader.poll_lines(),
            None => return,
        };
        if let Some(reader) = self.reader.as_mut() {
            for line in reader.take_qprox_logs() {
                self.bridge.push_event(InboxEvent::Log(format!("QPROX {line}")));
            }
        }
        if !lines.is_empty() {
            let pcsc_card = self.reader.as_ref().and_then(|reader| reader.last_pcsc_card());
            if let Some(card) = pcsc_card {
                // Kartu PC/SC hanya diproses bila loop ON dan palang siap
                // (tertutup). Jika tidak, kirim alasan ke UI tanpa POST.
                let lane = self.controller.lane.status;
                if lane.transaction_block_reason().is_some() {
                    let (code, message) = if !lane.gate_ready {
                        (
                            "GATE01",
                            "Palang masih terbuka. Tunggu hingga palang tertutup.",
                        )
                    } else {
                        (
                            "GATE02",
                            "Kendaraan tidak terdeteksi. Maju perlahan ke area sensor.",
                        )
                    };
                    tracing::info!("{message}");
                    let event = Event::CardBlocked {
                        code: code.to_string(),
                        message: message.to_string(),
                    };
                    let reaction = self.controller.handle(event.clone(), &Clock::system());
                    self.dispatch(reaction);
                    // Halaman UI juga harus menampilkan alasan, bukan hanya log.
                    self.bridge.push_event(InboxEvent::CardBlocked {
                        code: code.to_string(),
                        message: message.to_string(),
                    });
                    self.reader_ready_at = Instant::now();
                    return;
                }
                let request = CheckinRequest {
                    check_in_datetime: checkin::now_trx(),
                    product_code: self.config.product_id.clone(),
                    device_id: self.config.terminal_id.clone(),
                    ip_terminal: crate::system::network_ip(),
                    type_card: card.card_type.clone(),
                    beginning_balance: card.balance,
                    card_number: card.card_number.clone(),
                    uid_card: card.uid.clone(),
                };
                // Urutan penting: log kartu (di poll_lines) → POST check-in →
                // hasil server → palang/suara → tampilan UI → kartu ditarik.
                let (ok, code, message) =
                    match checkin::send_checkin_to_server(&self.config.checkin_url, &request) {
                        Ok(response) if response.status == 200 => {
                            (true, String::new(), response.message)
                        }
                        Ok(response) => (
                            false,
                            if response.status == 0 {
                                "9000".to_string()
                            } else {
                                response.status.to_string()
                            },
                            if response.message.is_empty() {
                                "Check-in gagal".to_string()
                            } else {
                                response.message
                            },
                        ),
                        // Error transport/jaringan check-in bukan gangguan pembaca.
                        Err(error) => (false, "CHK01".to_string(), error),
                    };
                tracing::info!(ok, code = %code, message = %message, "check-in server merespons");
                let event = Event::CheckinResult {
                    ok,
                    card_number: Some(card.card_number.clone()),
                    balance: Some(card.balance),
                    code: code.clone(),
                    message: message.clone(),
                };
                let reaction = self.controller.handle(event.clone(), &Clock::system());
                self.dispatch(reaction);
                // Controller UI adalah instance terpisah; kabarkan hasilnya
                // agar halaman sukses/gagal ikut berubah.
                self.bridge.push_event(InboxEvent::CheckinResult(event));
            } else {
                for line in &lines {
                    if qprox && self.config.is_gate_out {
                        if let Some(fields) = Self::parse_qprox_deduct(line) {
                            let request = ConfirmRequest {
                                transaction_type: "deduct".into(),
                                 id: self
                                     .pending_inquiry_id
                                     .clone()
                                     .unwrap_or_else(|| fields.uuid.clone()),
                                device_id: self.config.terminal_id.clone(),
                                ip_terminal: crate::system::network_ip(),
                                log_trans: fields.log.clone(),
                                card_type: fields.card_type.clone(),
                                reader_tid: fields.tid.clone(),
                                reader_mid: fields.mid.clone(),
                                card_number: fields.card_number.clone(),
                                datetime: fields.datetime.clone(),
                                grand_total: fields.total,
                                last_balance: fields.last_balance,
                                current_balance: fields.current_balance,
                                uuid_card: fields.uuid.clone(),
                                product_code: self.config.product_id.clone(),
                                 check_out_datetime: checkin::now_trx().replace(' ', "T"),
                                product_name: self.config.product_id.clone(),
                            };
                            match confirm::send_confirm(&self.config.parking_backend_url, &request) {
                                Ok(response) if response.status == 200 => {
                                    self.pending_inquiry_id = None;
                                    if let Some(reader) = self.reader.as_mut() {
                                        reader.stop_qprox_read_card();
                                    }
                                    let receipt = ExitReceipt {
                                        doc_no: request.id.parse().unwrap_or(0),
                                        grand_total: request.grand_total,
                                        card_number: Some(request.card_number),
                                        uuid_card: Some(request.uuid_card),
                                        current_balance: Some(request.current_balance),
                                        product_name: Some(request.product_name),
                                        ..Default::default()
                                    };
                                    let event = Event::ExitApproved(receipt);
                                    let reaction = self.controller.handle(event.clone(), &Clock::system());
                                    self.dispatch(reaction);
                                    self.bridge.push_event(InboxEvent::Controller(event));
                                }
                                Ok(response) => {
                                    self.pending_inquiry_id = None;
                                    let message = if response.message.is_empty() {
                                        format!("Konfirmasi pembayaran ditolak (status {})", response.status)
                                    } else {
                                        response.message
                                    };
                                    if let Some(reader) = self.reader.as_mut() {
                                        reader.forget_pending();
                                    }
                                    let event = Event::Rejected {
                                        code: response.status.to_string(),
                                        message,
                                    };
                                    let reaction = self.controller.handle(event.clone(), &Clock::system());
                                    self.dispatch(reaction);
                                    self.bridge.push_event(InboxEvent::Controller(event));
                                }
                                Err(error) => {
                                    self.pending_inquiry_id = None;
                                    tracing::warn!("confirm deduct gagal: {error}");
                                    if let Some(reader) = self.reader.as_mut() {
                                        reader.forget_pending();
                                    }
                                    let event = Event::Rejected {
                                        code: "CONFIRM01".into(),
                                        message: format!("Konfirmasi pembayaran gagal: {error}"),
                                    };
                                    let reaction = self.controller.handle(event.clone(), &Clock::system());
                                    self.dispatch(reaction);
                                    self.bridge.push_event(InboxEvent::Controller(event));
                                }
                            }
                            continue;
                        }
                    }
                    if qprox && self.config.is_gate_out && Self::parse_qprox_card(line).is_some() {
                        // CMD 42 selesai: pada mode gate-out inquiry dilakukan
                        // langsung dari serial, lalu lanjut ke CMD 43.
                        if let Some((card_type, uid, _card_number, _balance)) =
                            Self::parse_qprox_card(line)
                        {
                            let payload = serde_json::json!({
                                "productCode": self.config.product_id,
                                "terminalId": self.config.terminal_id,
                                "cardType": card_type,
                                "uuidCard": uid,
                                "ipAddress": crate::system::network_ip(),
                                "inquiryDatetime": checkin::now_trx(),
                            });
                            match confirm::send_inquiry(
                                &self.config.parking_backend_url,
                                &payload,
                            ) {
                                Ok(response) => {
                                    let accepted = response.get("status").is_none()
                                        || response.get("status").is_some_and(|value| {
                                            value.as_i64() == Some(200)
                                                || value.as_str() == Some("200")
                                                || value.as_str() == Some("0000")
                                        });
                                    let success = Self::inquiry_bool(&response, "success");
                                    let total = Self::inquiry_number(
                                        &response,
                                        &["grandTotal", "grand_total", "total", "nominal"],
                                    );
                                    if accepted && success != Some(false) && total.is_some()
                                    {
                                        let bill = BillDisplay {
                                            product_name: Self::inquiry_text(
                                                &response,
                                                &["productName", "product_name"],
                                            ),
                                            total,
                                            doc_no: Self::inquiry_number(
                                                &response,
                                                &["docNo", "doc_no", "id"],
                                            )
                                            .map(|value| value as u64),
                                            vehicle_number: Self::inquiry_text(
                                                &response,
                                                &["vehicleNumber", "vehicle_number"],
                                            ),
                                            member_name: Self::inquiry_text(
                                                &response,
                                                &["memberName", "member_name"],
                                            ),
                                            duration: Self::inquiry_duration(&response),
                                            ..Default::default()
                                        };
                                        self.pending_inquiry_id = Self::inquiry_text(
                                            &response,
                                            &["_id", "id"],
                                        );
                                        let event = Event::Bill(bill);
                                        let reaction =
                                            self.controller.handle(event.clone(), &Clock::system());
                                        self.dispatch(reaction);
                                        self.bridge
                                            .push_event(InboxEvent::Controller(event));
                                        start_deduct = total;
                                    } else {
                                        let message = Self::inquiry_text(
                                            &response,
                                            &["message", "error", "statusMessage"],
                                        )
                                        .unwrap_or_else(|| "Inquiry gate-out gagal".to_string());
                                        let event = Event::Rejected {
                                            code: "INQUIRY01".to_string(),
                                            message: message.clone(),
                                        };
                                        let reaction =
                                            self.controller.handle(event.clone(), &Clock::system());
                                        self.dispatch(reaction);
                                        self.bridge
                                            .push_event(InboxEvent::Controller(event));
                                        if let Some(reader) = self.reader.as_mut() {
                                            // Inquiry gagal: izinkan CMD 42 dikirim ulang
                                            // pada putaran pembacaan berikutnya.
                                            if !reader.qprox_inquiry_timed_out() {
                                                reader.retry_qprox_inquiry();
                                            }
                                        }
                                        tracing::warn!(
                                            response = %response,
                                            "inquiry gate-out ditolak atau total tidak tersedia"
                                        );
                                    }
                                }
                                Err(error) => {
                                    tracing::warn!("inquiry gate-out gagal: {error}");
                                    if let Some(reader) = self.reader.as_mut() {
                                        if !reader.qprox_inquiry_timed_out() {
                                            reader.retry_qprox_inquiry();
                                        }
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    if qprox && !self.config.is_gate_out {
                        if let Some((card_type, uid, card_number, balance)) =
                            Self::parse_qprox_card(line)
                        {
                            // Mode gate-out menggunakan data serial: setelah inquiry
                            // CMD 42 selesai, lanjutkan langsung ke deduct CMD 43.
                            // Tidak ada ketergantungan pada Socket.IO.
                            let request = CheckinRequest {
                                check_in_datetime: checkin::now_trx(),
                                product_code: self.config.product_id.clone(),
                                device_id: self.config.terminal_id.clone(),
                                ip_terminal: crate::system::network_ip(),
                                type_card: card_type,
                                beginning_balance: balance,
                                card_number,
                                uid_card: uid,
                            };
                            let (ok, code, message) = match checkin::send_checkin_to_server(
                                &self.config.checkin_url,
                                &request,
                            ) {
                                Ok(response) if response.status == 200 => {
                                    (true, String::new(), response.message)
                                }
                                Ok(response) => (
                                    false,
                                    if response.status == 0 {
                                        "9000".to_string()
                                    } else {
                                        response.status.to_string()
                                    },
                                    if response.message.is_empty() {
                                        "Check-in gagal".to_string()
                                    } else {
                                        response.message
                                    },
                                ),
                                Err(error) => (false, "CHK01".to_string(), error),
                            };
                            let event = Event::CheckinResult {
                                ok,
                                card_number: Some(request.card_number.clone()),
                                balance: Some(request.beginning_balance),
                                code,
                                message,
                            };
                            let reaction = self.controller.handle(event.clone(), &Clock::system());
                            self.dispatch(reaction);
                            self.bridge.push_event(InboxEvent::CheckinResult(event));
                            continue;
                        }
                    }
                    let scan_code = if qprox {
                        Self::parse_qprox_card(line)
                            .map(|(_, _, card_number, _)| card_number)
                            .unwrap_or_else(|| line.clone())
                    } else {
                        line.clone()
                    };
                    let reaction = self
                        .controller
                        .handle(Event::CardScanned(scan_code), &Clock::system());
                    self.dispatch(reaction);
                }
            }
        }
        if let Some(amount) = start_deduct {
            if let Some(reader) = self.reader.as_mut() {
                reader.start_deduct_with_amount(amount);
            }
        }
        // Perbaiki waktu penantian: baca setiap ~150 ms.
        self.reader_ready_at = Instant::now();
    }

    fn inquiry_number(value: &serde_json::Value, names: &[&str]) -> Option<i64> {
        if let Some(object) = value.as_object() {
            for name in names {
                if let Some(found) = object.get(*name) {
                    if let Some(number) = found.as_i64() {
                        return Some(number);
                    }
                    if let Some(number) = found.as_str().and_then(|text| text.parse().ok()) {
                        return Some(number);
                    }
                }
            }
            for child in object.values() {
                if let Some(number) = Self::inquiry_number(child, names) {
                    return Some(number);
                }
            }
        }
        None
    }

    fn inquiry_text(value: &serde_json::Value, names: &[&str]) -> Option<String> {
        if let Some(object) = value.as_object() {
            for name in names {
                if let Some(text) = object.get(*name).and_then(serde_json::Value::as_str) {
                    return Some(text.to_string());
                }
            }
            for child in object.values() {
                if let Some(text) = Self::inquiry_text(child, names) {
                    return Some(text);
                }
            }
        }
        None
    }

    fn inquiry_bool(value: &serde_json::Value, name: &str) -> Option<bool> {
        if let Some(object) = value.as_object() {
            if let Some(found) = object.get(name) {
                return match found {
                    serde_json::Value::Bool(value) => Some(*value),
                    serde_json::Value::String(value) => match value.trim().to_ascii_lowercase().as_str() {
                        "true" | "1" => Some(true),
                        "false" | "0" => Some(false),
                        _ => None,
                    },
                    _ => None,
                };
            }
            for child in object.values() {
                if let Some(result) = Self::inquiry_bool(child, name) {
                    return Some(result);
                }
            }
        }
        None
    }

    fn inquiry_duration(value: &serde_json::Value) -> Option<String> {
        if let Some(object) = value.as_object() {
            if let Some(duration) = object.get("duration").and_then(serde_json::Value::as_object)
            {
                let number = |name: &str| {
                    duration
                        .get(name)
                        .and_then(serde_json::Value::as_i64)
                        .or_else(|| {
                            duration
                                .get(name)
                                .and_then(serde_json::Value::as_str)
                                .and_then(|value| value.parse().ok())
                        })
                        .unwrap_or(0)
                };
                let days = number("Days");
                let hours = number("Hours");
                let minutes = number("Minutes");
                let seconds = number("Second");
                return Some(format!(
                    "{days} hari {hours} jam {minutes} menit {seconds} detik"
                ));
            }
            for child in object.values() {
                if let Some(result) = Self::inquiry_duration(child) {
                    return Some(result);
                }
            }
        }
        None
    }

    fn parse_qprox_deduct(line: &str) -> Option<DeductFields> {
        let mut f = line.trim().split('|');
        if f.next()? != "CMD43" { return None; }
        let card_type = f.next()?.into();
        let tid = f.next()?.into();
        let mid = f.next()?.into();
        let card_number = f.next()?.into();
        let datetime = f.next()?.into();
        let total = f.next()?.parse().ok()?;
        let last_balance = f.next()?.parse().ok()?;
        let current_balance = f.next()?.parse().ok()?;
        let uuid = f.next()?.into();
        // Field terakhir berasal langsung dari response CMD 43:
        // data setelah status 0000 + CRC32 uppercase. Jangan kirim wrapper
        // internal `CMD43|...` ke server.
        let log = f.next()?.into();
        Some(DeductFields { card_type, tid, mid, card_number, datetime, total, last_balance, current_balance, uuid, log })
    }

    fn parse_qprox_card(line: &str) -> Option<(String, String, String, i64)> {
        let mut fields = line.trim().split('|');
        let card_type = fields.next()?.trim().to_string();
        let uid = fields.next()?.trim().to_string();
        let card_number = fields.next()?.trim().to_string();
        let balance = fields.next()?.trim().parse().ok()?;
        if card_type.len() != 2 || uid.len() != 14 || card_number.len() != 16 {
            return None;
        }
        Some((card_type, uid, card_number, balance))
    }

    fn process_outcomes(&mut self) {
        for outcome in self.bridge.take_outcomes() {
            match outcome {
                Outcome::OpenGate => match self.gate.as_mut() {
                    Some(GateDevice::Lan { .. }) => match open_lan(&self.config) {
                        Ok(()) => tracing::info!("palang LAN dibuka"),
                        Err(error) => self.push_log(format!("Palang: {error}")),
                    },
                    Some(GateDevice::Ureka(gate)) => match gate.open_gate() {
                        Ok(()) => tracing::info!("palang Ureka dibuka"),
                        Err(error) => self.push_log(format!("Palang: {error}")),
                    },
                    None => self.push_log("Pengendali palang belum siap".into()),
                },
                Outcome::CloseGate => {}
                Outcome::StopReading => {
                    if let Some(reader) = self.reader.as_mut() {
                        reader.forget_pending();
                    }
                }
                Outcome::Print => {
                    let Some(receipt) = self.controller.receipt().cloned() else {
                        self.push_log("Tidak ada struk untuk dicetak".into());
                        continue;
                    };
                    let (date, time) =
                        crate::ui::canvas::local_datetime(crate::controller::core::unix_now());
                    let label = format!("{date} {time} WIB");
                    let event =
                        match crate::driver::printer::print(
                            &self.config,
                            &receipt,
                            &label,
                            &self.config.printer_name,
                        ) {
                            Ok(()) => Event::PrinterFinished {
                                ok: true,
                                error: None,
                            },
                            Err(error) => Event::PrinterFinished {
                                ok: false,
                                error: Some(error),
                            },
                        };
                    let reaction = self.controller.handle(event, &Clock::system());
                    self.dispatch(reaction);
                }
            }
        }
    }

    fn dispatch(&mut self, reaction: crate::controller::core::Reaction) {
        for command in reaction.commands {
            if let Err(error) = self.link.send(&command) {
                self.push_log(format!("Prepaid: {error}"));
            }
        }
        for outcome in reaction.outcomes {
            self.bridge.send_outcome(outcome);
        }
        for cue in reaction.audio {
            tracing::info!("panduan suara: {}", cue.caption());
            self.stop_audio();
            let result = if cue.is_welcome() {
                crate::driver::sound::spawn(cue).map(|child| {
                    self.active_audio = Some(child);
                    self.active_audio_is_welcome = true;
                })
            } else {
                crate::driver::sound::spawn(cue).map(|child| {
                    self.active_audio = Some(child);
                    self.active_audio_is_welcome = false;
                })
            };
            if let Err(error) = result {
                tracing::warn!("{error}");
            }
        }
        if let Some(message) = reaction.message {
            self.push_log(message);
        }
    }

    fn report_health(&self) {
        let health = DeviceHealth {
            gate_ok: self.gate.is_some(),
            reader_ok: self.reader.is_some(),
            printer_ok: false,
            network_ok: true,
            detail: self.device_error.clone(),
        };
        self.bridge.push_event(InboxEvent::Health(health));
    }

    fn push_log(&self, line: String) {
        tracing::info!("{line}");
        self.bridge.push_event(InboxEvent::Log(line));
    }

    /// Arah lajur (untuk pemanggil luar yang membutuhkan).
    pub fn direction(&self) -> GateDirection {
        self.config.direction()
    }
}

struct DeductFields {
    card_type: String,
    tid: String,
    mid: String,
    card_number: String,
    datetime: String,
    total: i64,
    last_balance: i64,
    current_balance: i64,
    uuid: String,
    log: String,
}

/// Baca `GEvent.xml` memakai curl. Mengembalikan pasangan `door1`/`door2`.
fn poll_lan(config: &TerminalConfig) -> Result<(bool, bool), String> {
    let base = config.controller_ip.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("Alamat pengendali LAN belum diatur".into());
    }
    let url = format!("{base}/GEvent.xml?ID=0");
    let output = std::process::Command::new("curl")
        .args([
            "--silent",
            "--show-error",
            "--max-time",
            "2",
            "--basic",
            "-u",
        ])
        .arg(format!("admin:{}", lan_password()))
        .arg(&url)
        .output()
        .map_err(|error| format!("curl tidak tersedia: {error}"))?;
    if !output.status.success() {
        return Err(format!("pengendali LAN tidak menjawab ({})", output.status));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    crate::nett::gate::parse_lan_event(&text)
        .ok_or_else(|| "respons pengendali tidak dikenali".to_string())
}

fn open_lan(config: &TerminalConfig) -> Result<(), String> {
    let base = config.controller_ip.trim().trim_end_matches('/');
    let path = if config.is_ureka_turnstile_left {
        "/cdor.cgi?open=1&door=0".to_string()
    } else {
        "/cdor.cgi&open=1,door=1".to_string()
    };
    let output = std::process::Command::new("curl")
        .args([
            "--silent",
            "--show-error",
            "--max-time",
            "2",
            "--basic",
            "-u",
        ])
        .arg(format!("admin:{}", lan_password()))
        .arg(format!("{base}{path}"))
        .output()
        .map_err(|error| format!("curl tidak tersedia: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("pengendali menjawab {}", output.status))
    }
}

fn lan_password() -> String {
    std::env::var("PARKIR_LAN_PASSWORD").unwrap_or_else(|_| "888888".to_string())
}
