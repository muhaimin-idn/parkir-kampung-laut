//! Inti pengendali terminal: tahap layar, tombol, dan transisi.
//!
//! Bagian ini tidak bergantung pada egui, jaringan, atau perangkat. Semua
//! keputusan (kapan membuka palang, kapan mencetak, kapan menunggu
//! konfirmasi) diuji di sini lalu dipakai oleh UI dan pengendali nyata.
//!
//! Alur singkat:
//! * kendaraan tiba + gerbang siap → `Checking` dan perintah baca dikirim;
//! * kartu/tiket dipindai → perintah inquiry ke prepaid;
//! * prepaid menyetujui check-in → `Success` + buka palang;
//! * prepaid menampilkan tagihan → `Bill` (palang tetap tertutup);
//! * QRIS dibayar / debit berhasil → `Checking::Payment` → `Paid` + buka;
//! * kendaraan meninggalkan lajur → pembacaan berhenti, layar bersih.

use std::time::{Duration, Instant};

use crate::config::TerminalConfig;
use crate::controller::prepaid::{BillDisplay, ExitReceipt, QrisDisplay};
use crate::defs::PanelTone;
use crate::domain::{
    code_number, failure_text, product_for, ticket_code, waiting_text, Approval, GateDirection,
    LaneStatus, VehicleKind,
};
use crate::ledger::{Bill, NewSession, Recorder, Tariff};
use crate::nett::prepaid::{LaneSignal, PrepaidCommand};

/// Batas waktu hasil prepaid (`onResp*`) setelah perintah dikirim.
pub const APPROVAL_TIMEOUT: Duration = Duration::from_secs(40);
/// Lama ringkasan keluar tampil sebelum kembali ke sambutan.
pub const RECEIPT_LINGER: Duration = Duration::from_secs(4);
/// Lama palang dianggap sudah terbuka setelah perintah buka.
pub const OPEN_OVERRIDE: Duration = Duration::from_secs(6);
/// Jeda pengulangan suara sambutan selama kendaraan masih berada di lajur siap.
pub const WELCOME_REPEAT: Duration = Duration::from_secs(1);

/// Tahap tampilan.
#[derive(Clone, Debug, PartialEq)]
pub enum View {
    Idle,
    Checking {
        what: Checking,
    },
    Success {
        card: Option<String>,
    },
    Failure {
        code: String,
    },
    /// BR-06: tagihan ditampilkan; palang tetap tertutup.
    Bill {
        bill: BillView,
        qris: Option<QrisDisplay>,
        expires_at: Option<Instant>,
    },
    /// BR-06: menunggu konfirmasi pembayaran QRIS.
    Paying {
        bill: BillView,
        qr_text: String,
    },
    /// BR-07: transaksi keluar berhasil; ringkasan ditampilkan.
    Paid(ReceiptView),
    /// BR-08: cetak struk sedang berjalan.
    Printing(ReceiptView),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checking {
    Card,
    Ticket,
    Payment,
}

/// Tagihan untuk layar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BillView {
    pub entry_photo_url: Option<String>,
    pub doc_no: Option<u64>,
    pub product_name: Option<String>,
    pub total: i64,
    pub duration: Option<String>,
    pub card_number: Option<String>,
    pub vehicle_number: Option<String>,
    pub member_name: Option<String>,
}

impl BillView {
    pub fn from_prepaid(bill: &BillDisplay) -> Self {
        Self {
            entry_photo_url: bill.entry_photo_url.clone(),
            doc_no: bill.doc_no,
            product_name: bill.product_name.clone(),
            total: bill.total.unwrap_or(0),
            duration: bill.duration.clone(),
            card_number: None,
            vehicle_number: bill.vehicle_number.clone(),
            member_name: bill.member_name.clone(),
        }
    }

    pub fn from_sim(bill: &Bill) -> Self {
        Self {
            entry_photo_url: None,
            doc_no: Some(bill.doc_no),
            product_name: Some(bill.product_name.clone()),
            total: bill.total,
            duration: Some(format_duration(bill.minutes)),
            card_number: bill.card_number.clone(),
            vehicle_number: bill.vehicle_number.clone(),
            member_name: None,
        }
    }
}

/// Ringkasan keluar untuk layar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReceiptView {
    pub doc_no: Option<u64>,
    pub total: i64,
    pub duration: Option<String>,
    pub card_number: Option<String>,
    pub product_name: Option<String>,
    pub vehicle_number: Option<String>,
}

impl ReceiptView {
    pub fn from_prepaid(receipt: &ExitReceipt) -> Self {
        Self {
            doc_no: (receipt.doc_no > 0).then_some(receipt.doc_no),
            total: receipt.grand_total,
            duration: receipt.duration.clone(),
            card_number: receipt.card_number.clone(),
            product_name: receipt.product_name.clone(),
            vehicle_number: receipt.vehicle_number.clone(),
        }
    }
}

/// Perintah perangkat setelah satu peristiwa.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    OpenGate,
    CloseGate,
    StopReading,
    Print,
}

/// Panduan suara.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    WelcomeIn,
    WelcomeOut,
    Thanks,
    CardRetry,
    ErrorTechnical,
    ErrorCard,
    ErrorBalance,
    ErrorSession,
    ErrorNotFound,
    ErrorInvalid,
    PrinterUnavailable,
    TicketPrinted,
    /// Kartu ditempel saat palang masih terbuka.
    GateStillOpen,
    /// Kartu ditempel saat kendaraan belum terdeteksi.
    NoVehicle,
}

impl Cue {
    pub fn is_welcome(self) -> bool {
        matches!(self, Self::WelcomeIn | Self::WelcomeOut)
    }

    /// Nama berkas pada folder `sound/` sistem lama.
    pub fn file(self) -> &'static str {
        match self {
            Self::WelcomeIn => "selamat_datang_parkir_in.mp3",
            Self::WelcomeOut => "silakan_tempelkan_kartu.mp3",
            Self::Thanks => "terimakasih.mp3",
            Self::CardRetry => "coba_lagi.mp3",
            Self::ErrorTechnical => "terjadi_kesalahan_teknis.mp3",
            Self::ErrorCard => "kode_tiket_tidak_sesuai.mp3",
            Self::ErrorBalance => "saldo_tidak_cukup.mp3",
            Self::ErrorSession => "data_sesi_masih_ada.mp3",
            Self::ErrorNotFound => "data_tidak_ditemukan.mp3",
            Self::ErrorInvalid => "transaksi_gagal.mp3",
            Self::PrinterUnavailable => "printer_tidak_tersedia.mp3",
            Self::TicketPrinted => "silahkan_masuk.mp3",
            Self::GateStillOpen => "palang_masih_terbuka.mp3",
            Self::NoVehicle => "kendaraan_tidak_terdeteksi.mp3",
        }
    }

    /// Teks log bila pemutaran suara tidak tersedia.
    pub fn caption(self) -> &'static str {
        match self {
            Self::WelcomeIn => "Selamat datang, silakan tempel kartu atau tekan tombol.",
            Self::WelcomeOut => "Silakan tempelkan kartu atau pindai tiket.",
            Self::Thanks => "Terima kasih.",
            Self::CardRetry => "Silakan tempelkan ulang kartu.",
            Self::ErrorTechnical => "Terjadi kesalahan teknis.",
            Self::ErrorCard => "Kartu tidak terbaca.",
            Self::ErrorBalance => "Saldo tidak cukup.",
            Self::ErrorSession => "Kendaraan masih tercatat di area parkir.",
            Self::ErrorNotFound => "Data parkir tidak ditemukan.",
            Self::ErrorInvalid => "Transaksi gagal.",
            Self::PrinterUnavailable => "Printer tidak tersedia.",
            Self::TicketPrinted => "Silakan masuk.",
            Self::GateStillOpen => "Palang masih terbuka. Silakan tunggu.",
            Self::NoVehicle => "Kendaraan tidak terdeteksi.",
        }
    }
}

/// Suara untuk kode kesalahan prepaid atau server.
pub fn cue_for_code(code: &str) -> Cue {
    match code {
        "804F" => Cue::ErrorBalance,
        "0002" => Cue::ErrorSession,
        "0001" | "0003" | "0004" | "0006" => Cue::ErrorNotFound,
        "0005" | "211" => Cue::ErrorInvalid,
        "8004" | "80FD" | "80FE" => Cue::CardRetry,
        _ => Cue::ErrorTechnical,
    }
}

/// Status pembaca kartu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScannerState {
    pub busy: Option<Checking>,
    pub touch_active: bool,
    pub ticket_scanned: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrinterState {
    pub busy: bool,
    pub last_error: Option<String>,
}

/// Kondisi lajur.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub status: LaneStatus,
    pub vehicle: VehicleKind,
    pub product: String,
}

impl Lane {
    pub fn signal(&self) -> LaneSignal {
        LaneSignal {
            loop_detected: self.status.loop_detected,
            gate_ready: self.status.gate_ready,
        }
    }
}

/// Mode operasi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Simulator,
    Operational,
}

/// Peristiwa masuk.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    LaneObserved(LaneStatus),
    VehicleSelected(VehicleKind),
    /// Kartu dari pembaca standar, format opsional `jenis|nomor`.
    CardScanned(String),
    /// Kartu ditempel saat lajur belum siap (palang terbuka / tanpa kendaraan).
    CardBlocked {
        code: String,
        message: String,
    },
    CheckinResult {
        ok: bool,
        card_number: Option<String>,
        balance: Option<i64>,
        code: String,
        message: String,
    },
    /// Tagihan dan QRIS dari penyedia pembayaran (uji QRIS di simulasi).
    Advertisement {
        qr: String,
        total: i64,
        doc_no: Option<u64>,
    },
    TouchPressed,
    TicketPressed,
    QrisPaid {
        qr_code: String,
        amount: Option<i64>,
        transaction_id: Option<String>,
    },
    CheckInApproved {
        card_number: Option<String>,
        product_name: Option<String>,
        is_card: bool,
    },
    ExitApproved(ExitReceipt),
    Bill(BillDisplay),
    QrisReady(QrisDisplay),
    Rejected {
        code: String,
        message: String,
    },
    PrinterFinished {
        ok: bool,
        error: Option<String>,
    },
    PrintAgain,
    ApprovalTimedOut,
    Reset,
    Help,
}

/// Keputusan satu peristiwa.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reaction {
    pub commands: Vec<PrepaidCommand>,
    pub outcomes: Vec<Outcome>,
    pub audio: Vec<Cue>,
    pub message: Option<String>,
}

impl Reaction {
    fn of(commands: Vec<PrepaidCommand>, outcomes: Vec<Outcome>) -> Self {
        Self {
            commands,
            outcomes,
            ..Self::default()
        }
    }

    fn note(text: &str) -> Self {
        Self {
            message: Some(text.to_string()),
            ..Self::default()
        }
    }

    fn merge(mut self, other: Reaction) -> Self {
        self.commands.extend(other.commands);
        self.outcomes.extend(other.outcomes);
        self.audio.extend(other.audio);
        if other.message.is_some() {
            self.message = other.message;
        }
        self
    }
}

/// Waktu pengendali (bisa dipalsukan pada uji).
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub now: Instant,
    pub unix: i64,
}

impl Clock {
    pub fn system() -> Self {
        Self {
            now: Instant::now(),
            unix: unix_now(),
        }
    }
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Permintaan yang sedang ditunggu hasilnya.
#[derive(Debug)]
enum Pending {
    /// BR-02/BR-03: pembacaan kartu masuk.
    CardRead { card: Option<String> },
    /// BR-04: tiket tanpa kartu sedang dibuat.
    TicketIssue { bill: Option<Bill> },
    /// BR-05: pencarian sesi keluar.
    Inquiry { bill: Option<Bill> },
    /// BR-06: QRIS sudah dibayar, menunggu konfirmasi server.
    Payment,
}

/// Pengendali terminal.
pub struct Controller {
    pub config: TerminalConfig,
    pub mode: Mode,
    pub view: View,
    pub last_message: Option<String>,
    pub success_balance: Option<i64>,
    pub lane: Lane,
    pub scanner: ScannerState,
    pub printer: PrinterState,
    pub tariff: Tariff,
    /// Struk terakhir yang belum dicetak lewat sensor (BR-08).
    pub last_receipt: Option<ReceiptView>,
    pub last_cue: Option<Cue>,
    /// Batas waktu hasil prepaid.
    pub approval_due: Option<Instant>,
    /// Batas waktu transaksi aktif (pembacaan, tagihan, pembayaran).
    pub active_until: Option<Instant>,
    /// Nomor dokumen sesi keluar yang sedang diproses.
    pub pending_doc: Option<u64>,
    pub current_code: Option<String>,
    pub next_retry: Option<Instant>,
    pub override_until: Option<Instant>,
    receipt_shown_at: Option<Instant>,
    announced: bool,
    welcome_audio_at: Option<Instant>,
    mirrored_welcome_at: Option<Instant>,
    pending: Option<Pending>,
    sim: Recorder,
    ticket_seed: u64,
}

impl Controller {
    pub fn transaction_idle(&self) -> bool {
        self.view == View::Idle && self.pending.is_none() && !self.printer.busy
    }

    /// Dipanggil UI setelah suara sambutan benar-benar selesai diputar.
    pub fn welcome_audio_finished(&mut self, at: Instant) {
        self.welcome_audio_at = Some(at);
        self.mirrored_welcome_at = None;
    }

    /// Menahan timer selama audio sambutan masih berjalan.
    pub fn welcome_audio_playing(&mut self) {
        self.welcome_audio_at = None;
        self.mirrored_welcome_at = None;
    }
    pub fn new(config: TerminalConfig, mode: Mode, tariff: Tariff) -> Self {
        let vehicle = VehicleKind::Unknown;
        Self {
            lane: Lane {
                status: LaneStatus::default(),
                vehicle,
                product: product_for(vehicle, &config.product_id),
            },
            config,
            mode,
            view: View::Idle,
            last_message: None,
            success_balance: None,
            scanner: ScannerState::default(),
            printer: PrinterState::default(),
            tariff,
            last_receipt: None,
            last_cue: None,
            approval_due: None,
            active_until: None,
            pending_doc: None,
            current_code: None,
            next_retry: None,
            override_until: None,
            receipt_shown_at: None,
            announced: false,
            welcome_audio_at: None,
            mirrored_welcome_at: None,
            pending: None,
            sim: Recorder::memory(),
            ticket_seed: unix_now() as u64,
        }
    }

    pub fn with_recorder(mut self, recorder: Recorder) -> Self {
        self.sim = recorder;
        self
    }

    pub fn direction(&self) -> GateDirection {
        self.config.direction()
    }

    pub fn simulator(&self) -> &Recorder {
        &self.sim
    }

    /// Status lajur termasuk palang yang baru dibuka terminal.
    pub fn effective_lane(&self, at: Instant) -> LaneStatus {
        let mut status = self.lane.status;
        if self.override_until.is_some_and(|until| at < until) {
            status.gate_ready = true;
        }
        status
    }

    pub fn product(&self) -> String {
        product_for(self.lane.vehicle, &self.config.product_id)
    }

    /// Apakah ada transaksi aktif yang harus diselesaikan dulu.
    pub fn busy(&self) -> bool {
        self.pending.is_some() || !matches!(self.view, View::Idle) || self.scanner.busy.is_some()
    }

    /// Tangani satu peristiwa.
    pub fn handle(&mut self, event: Event, clock: &Clock) -> Reaction {
        self.dispatch(event, clock)
    }

    fn dispatch(&mut self, event: Event, clock: &Clock) -> Reaction {
        match event {
            Event::Reset => {
                let reaction = self.clear(clock);
                self.view = View::Idle;
                self.next_retry = None;
                reaction
            }
            Event::Help => Reaction::note("Hubungi petugas parkir pada tombol bantuan."),
            Event::LaneObserved(status) => self.lane_observed(status, clock),
            Event::VehicleSelected(kind) => self.vehicle_selected(kind),
            Event::CardScanned(code) => self.card_scanned(code, clock),
            Event::CardBlocked { code, message } => self.card_blocked(code, message, clock),
            Event::CheckinResult {
                ok,
                card_number,
                balance,
                code,
                message,
            } => self.checkin_result(ok, card_number, balance, code, message, clock),
            Event::TouchPressed => self.touch_pressed(clock),
            Event::TicketPressed => self.ticket_pressed(clock),
            Event::QrisPaid {
                qr_code,
                amount,
                transaction_id,
            } => self.qris_paid(qr_code, amount, transaction_id, clock),
            Event::Advertisement { qr, total, doc_no } => {
                self.advertisement(qr, total, doc_no, clock)
            }
            Event::CheckInApproved {
                card_number,
                product_name,
                is_card,
            } => self.check_in_approved(card_number, product_name, is_card, clock),
            Event::ExitApproved(receipt) => self.exit_approved(receipt, clock),
            Event::Bill(bill) => self.bill_displayed(bill, clock),
            Event::QrisReady(qris) => self.qris_ready(qris, clock),
            Event::Rejected { code, message } => self.rejected(code, message, clock),
            Event::PrinterFinished { ok, error } => self.printer_finished(ok, error),
            Event::PrintAgain => self.print_last(),
            Event::ApprovalTimedOut => self.expire(clock),
        }
    }

    /// Pemeriksaan berkala dari UI: jeda ulang, mode simulasi, batas waktu.
    pub fn poll(&mut self, clock: &Clock) -> Reaction {
        if self.mode == Mode::Simulator {
            if let Some(reaction) = self.sim_step(clock) {
                return reaction;
            }
        }
        if self.active_until.is_some_and(|until| clock.now >= until)
            && self.pending.is_none()
            && matches!(self.view, View::Bill { .. } | View::Paying { .. })
        {
            self.active_until = None;
            self.view = View::Idle;
            self.pending_doc = None;
            return Reaction {
                outcomes: vec![Outcome::StopReading],
                commands: vec![self.stop_command(clock.now)],
                ..Reaction::default()
            };
        }
        if let View::Paid(_) = self.view {
            if self.receipt_shown_at.is_some_and(|at| clock.now >= at) {
                self.view = View::Idle;
                self.active_until = None;
            }
        }
        let welcome_at = self.welcome_audio_at.or(self.mirrored_welcome_at);
        let welcome_active = self
            .pending
            .as_ref()
            .is_some_and(|pending| matches!(pending, Pending::CardRead { .. }))
            || (self.mirrored_welcome_at.is_some() && self.view == View::Idle);
        if welcome_active
            && self.lane.status.accepts_transaction()
            && welcome_at.is_some_and(|at| clock.now.duration_since(at) >= WELCOME_REPEAT)
        {
            self.welcome_audio_at = Some(clock.now);
            self.mirrored_welcome_at = None;
            let cue = match self.direction() {
                GateDirection::In => Cue::WelcomeIn,
                GateDirection::Out => Cue::WelcomeOut,
            };
            return Reaction {
                audio: vec![cue],
                ..Reaction::default()
            };
        }
        if self.override_until.is_some_and(|until| clock.now >= until) {
            self.override_until = None;
        }
        if let Some(at) = self.next_retry {
            if clock.now >= at {
                self.next_retry = None;
                if let View::Failure { .. } = self.view {
                    self.view = View::Idle;
                }
            }
        }
        Reaction::default()
    }

    /// Cetak otomatis setelah transaksi keluar berhasil (BR-08).
    pub fn want_auto_print(&self) -> bool {
        matches!(self.view, View::Paid(_))
            && self.config.print_after
            && !self.printer.busy
            && self.last_receipt.is_some()
    }

    /// Ambil referensi struk untuk dicetak otomatis.
    pub fn take_last_receipt(&mut self) -> Option<ReceiptView> {
        if self.want_auto_print() {
            self.last_receipt.take()
        } else {
            None
        }
    }

    // -- peristiwa ---------------------------------------------------------

    fn lane_observed(&mut self, status: LaneStatus, clock: &Clock) -> Reaction {
        let previous = self.lane.status;
        self.lane.status = status;

        if previous.loop_detected && !status.loop_detected {
            // BR-09: kendaraan meninggalkan lajur.
            let busy = self.busy();
            self.announced = false;
            self.welcome_audio_at = None;
            self.mirrored_welcome_at = None;
            let clear = self.clear(clock);
            let mut reaction = clear;
            if busy {
                reaction.outcomes.push(Outcome::StopReading);
                reaction.commands.push(self.stop_command(clock.now));
            }
            self.view = View::Idle;
            return reaction;
        }
        if !status.loop_detected {
            self.announced = false;
            self.welcome_audio_at = None;
            self.mirrored_welcome_at = None;
        }
        if let Some(reason) = status.transaction_block_reason() {
            // Palang masih terbuka / tidak ada kendaraan: kartu tidak diproses.
            self.announced = false;
            self.welcome_audio_at = None;
            self.mirrored_welcome_at = None;
            return Reaction::note(reason);
        }
        if self.announced {
            return Reaction::default();
        }
        // BR-02: kendaraan tiba dan gerbang siap.
        self.announced = true;
        self.welcome_audio_at = Some(clock.now);
        let cue = match self.direction() {
            GateDirection::In => Cue::WelcomeIn,
            GateDirection::Out => Cue::WelcomeOut,
        };
        if let Some(code) = self.scanner.ticket_scanned.take() {
            return self.ticket_inquiry(code, clock).merge(Reaction {
                audio: vec![cue],
                ..Reaction::default()
            });
        }
        self.pending = Some(Pending::CardRead { card: None });
        self.set_checking(Checking::Card, clock);
        Reaction {
            commands: vec![self.read_command()],
            audio: vec![cue],
            ..Reaction::default()
        }
    }

    fn vehicle_selected(&mut self, kind: VehicleKind) -> Reaction {
        if self.lane.vehicle == kind {
            return Reaction::default();
        }
        self.lane.vehicle = kind;
        self.lane.product = self.product();
        Reaction {
            commands: vec![PrepaidCommand::ProductChanged {
                parking_product_id: self.lane.product.clone(),
            }],
            message: (self.mode == Mode::Simulator && kind != VehicleKind::Unknown)
                .then(|| format!("Kendaraan terdeteksi: {}", kind.label())),
            ..Reaction::default()
        }
    }

    fn card_scanned(&mut self, code: String, clock: &Clock) -> Reaction {
        if !self.lane.status.loop_detected {
            // Tanpa kendaraan tidak ada transaksi (BR-02).
            self.view = View::Failure { code: "211".into() };
            self.active_until = Some(clock.now + APPROVAL_TIMEOUT);
            return Reaction {
                audio: vec![Cue::ErrorTechnical],
                message: Some("Kendaraan tidak terdeteksi".into()),
                ..Reaction::default()
            };
        }
        if self.direction() == GateDirection::Out {
            if !self.lane.status.gate_ready {
                self.scanner.ticket_scanned = Some(code);
                return Reaction::note("Tiket tersimpan; menunggu lajur siap");
            }
            return self.ticket_inquiry(code, clock);
        }
        if !self.lane.status.gate_ready {
            return self.card_blocked(
                "GATE01".into(),
                "Palang masih terbuka. Tunggu hingga palang tertutup.".into(),
                clock,
            );
        }
        let code = code.trim().to_string();
        // BR-03: pembaca standar menolak jenis kartu yang diblokir.
        if let Some((kind, _)) = code.split_once('|') {
            if self
                .config
                .card_type_blocked
                .iter()
                .any(|blocked| blocked.eq_ignore_ascii_case(kind.trim()))
            {
                self.pending = None;
                self.approval_due = None;
                return self.fail("804D", clock, vec![Cue::ErrorCard]);
            }
        }
        if self.pending.is_some() {
            return Reaction::note("Masih memproses transaksi sebelumnya");
        }
        self.current_code = Some(format!("KARTU:{}", normalize_card(&code)));
        self.pending = Some(Pending::CardRead {
            card: Some(normalize_card(&code)),
        });
        self.set_checking(Checking::Card, clock);
        Reaction::of(vec![self.read_command()], Vec::new())
    }

    fn ticket_inquiry(&mut self, code: String, clock: &Clock) -> Reaction {
        self.current_code = Some(code.clone());
        self.set_checking(Checking::Ticket, clock);
        let bill = self.sim_find(&code);
        if let Some(bill) = &bill {
            self.pending_doc = Some(bill.doc_no);
        }
        self.pending = Some(Pending::Inquiry { bill });
        Reaction::of(
            vec![PrepaidCommand::TicketInquiry {
                terminal_id: self.config.payment_id.clone(),
                parking_product_id: self.product(),
                qr_code: code,
            }],
            Vec::new(),
        )
    }

    fn ticket_pressed(&mut self, clock: &Clock) -> Reaction {
        if self.direction() == GateDirection::Out {
            return Reaction::note("Tombol tiket hanya berlaku di gerbang masuk");
        }
        if !self.lane.status.loop_detected {
            return self.rejected("0005".into(), "Kendaraan tidak terdeteksi".into(), clock);
        }
        if self.config.is_parkir_trailer && !self.scanner.touch_active {
            return self.rejected("0005".into(), "Kendaraan tidak terdeteksi".into(), clock);
        }
        if self.pending.is_some() {
            return Reaction::note("Transaksi sebelumnya belum selesai");
        }
        if self.mode == Mode::Simulator {
            return self.sim_ticket(clock);
        }
        self.pending = Some(Pending::TicketIssue { bill: None });
        self.set_checking(Checking::Ticket, clock);
        Reaction::of(
            vec![PrepaidCommand::TicketIssue {
                terminal_id: self.config.payment_id.clone(),
                parking_product_id: self.product(),
                ref_id: None,
            }],
            Vec::new(),
        )
    }

    fn touch_pressed(&mut self, clock: &Clock) -> Reaction {
        self.scanner.touch_active = true;
        // BR-08: sensor tanpa sentuh yang sama dipakai untuk cetak struk.
        if self.last_receipt.is_some()
            && matches!(self.view, View::Idle | View::Paid(_) | View::Failure { .. })
        {
            return self.print_last();
        }
        if self.direction() == GateDirection::In {
            if let Some(code) = self.scanner.ticket_scanned.take() {
                return self.ticket_inquiry(code, clock);
            }
            return self.ticket_pressed(clock);
        }
        Reaction::note("Tidak ada struk untuk dicetak")
    }

    fn qris_paid(
        &mut self,
        qr_code: String,
        amount: Option<i64>,
        transaction_id: Option<String>,
        clock: &Clock,
    ) -> Reaction {
        if !matches!(self.view, View::Bill { .. } | View::Paying { .. }) {
            return Reaction::note("Pembayaran QRIS diterima tanpa tagihan aktif");
        }
        self.pending = Some(Pending::Payment);
        self.set_checking(Checking::Payment, clock);
        Reaction::of(
            vec![
                self.stop_command(clock.now),
                PrepaidCommand::ConfirmQris {
                    terminal_id: self.config.payment_id.clone(),
                    parking_product_id: self.product(),
                    qr_code,
                    transaction_id,
                    amount,
                },
            ],
            Vec::new(),
        )
    }

    fn advertisement(
        &mut self,
        qr: String,
        total: i64,
        doc_no: Option<u64>,
        clock: &Clock,
    ) -> Reaction {
        if self.direction() != GateDirection::Out {
            return Reaction::note("Tagihan diabaikan di gerbang masuk");
        }
        self.pending_doc = doc_no;
        self.view = View::Bill {
            bill: BillView {
                doc_no,
                product_name: Some(self.lane.vehicle.display().to_string()),
                total,
                ..BillView::default()
            },
            qris: Some(QrisDisplay {
                qr_text: qr,
                total: Some(total),
                doc_no,
                ..QrisDisplay::default()
            }),
            expires_at: Some(clock.now + Duration::from_secs(self.config.qris_expiry_seconds)),
        };
        self.active_until = Some(clock.now + Duration::from_secs(self.config.qris_expiry_seconds));
        Reaction::note("QRIS ditampilkan; palang tetap tertutup sampai pembayaran dikonfirmasi")
    }

    fn check_in_approved(
        &mut self,
        card_number: Option<String>,
        product_name: Option<String>,
        is_card: bool,
        clock: &Clock,
    ) -> Reaction {
        let pending = match self.pending.take() {
            Some(pending @ (Pending::CardRead { .. } | Pending::TicketIssue { .. })) => pending,
            other => {
                self.pending = other;
                return Reaction::note("Hasil check-in tanpa permintaan aktif diabaikan");
            }
        };
        self.approval_due = None;
        self.scanner.busy = None;
        self.welcome_audio_at = None;
        if self.direction() == GateDirection::Out {
            return Reaction::note("Persetujuan check-in di gerbang keluar diabaikan");
        }
        let bill = match pending {
            Pending::TicketIssue { bill } => bill,
            _ => None,
        };
        self.record_sim_check_in(card_number.clone(), product_name.clone(), is_card);
        self.override_until = Some(clock.now + OPEN_OVERRIDE);
        self.active_until = Some(clock.now + RECEIPT_LINGER);
        let mut reaction = Reaction {
            commands: vec![self.stop_command(clock.now)],
            outcomes: vec![Outcome::OpenGate],
            audio: vec![Cue::Thanks],
            ..Reaction::default()
        };
        if let Some(bill) = bill {
            // BR-04: tiket tanpa kartu tampil sebagai ringkasan dan dicetak
            // bila cetak otomatis aktif.
            let receipt = ReceiptView {
                doc_no: Some(bill.doc_no),
                total: 0,
                duration: None,
                card_number: None,
                product_name: Some(bill.product_name),
                vehicle_number: None,
            };
            self.last_receipt = Some(receipt.clone());
            self.view = View::Paid(receipt);
            self.receipt_shown_at = Some(clock.now + RECEIPT_LINGER);
            reaction.audio.push(Cue::TicketPrinted);
        } else {
            self.view = View::Success { card: card_number };
        }
        reaction
    }

    fn exit_approved(&mut self, receipt: ExitReceipt, clock: &Clock) -> Reaction {
        let may = match &self.pending {
            Some(Pending::Inquiry { .. } | Pending::Payment) => true,
            // Di mode operasional, hasil keluar dari prepaid bisa datang
            // kapan saja setelah sesi ditemukan (termasuk sebelum tagihan
            // ditampilkan). Syarat akhir tetap: gerbang masih siap.
            _ => {
                self.mode == Mode::Operational
                    || matches!(self.view, View::Bill { .. } | View::Paying { .. })
            }
        };
        if !may {
            return Reaction::note("Hasil keluar tanpa tagihan aktif diabaikan");
        }
        self.pending = None;
        self.approval_due = None;
        self.scanner.busy = None;
        self.pending_doc = None;
        if self.mode == Mode::Simulator {
            if let Some(session) = self.sim.find_by_id(receipt.doc_no as i64) {
                let _ = self.sim.close(session.id, clock.unix);
            }
        }
        let lane = self.effective_lane(clock.now);
        if !crate::domain::may_open_gate(
            Some(Approval::Exit {
                doc_no: receipt.doc_no,
            }),
            lane,
        ) {
            return self.fail("9000", clock, vec![Cue::ErrorTechnical]);
        }
        let view = ReceiptView::from_prepaid(&receipt);
        self.last_receipt = Some(view.clone());
        self.view = View::Paid(view);
        self.receipt_shown_at = Some(clock.now + RECEIPT_LINGER);
        self.override_until = Some(clock.now + OPEN_OVERRIDE);
        self.active_until = Some(clock.now + RECEIPT_LINGER);
        Reaction {
            commands: vec![self.stop_command(clock.now)],
            outcomes: vec![Outcome::OpenGate, Outcome::StopReading],
            audio: vec![Cue::Thanks],
            ..Reaction::default()
        }
    }

    fn bill_displayed(&mut self, bill: BillDisplay, clock: &Clock) -> Reaction {
        if self.direction() != GateDirection::Out {
            return Reaction::note("Tagihan diabaikan di gerbang masuk");
        }
        self.pending = None;
        self.approval_due = None;
        self.pending_doc = bill.doc_no;
        let mut view = BillView::from_prepaid(&bill);
        if view.card_number.is_none() {
            view.card_number = self
                .current_code
                .as_deref()
                .and_then(|code| code.strip_prefix("KARTU:").map(str::to_string));
        }
        self.approval_due = None;
        self.view = View::Bill {
            bill: view,
            qris: None,
            expires_at: Some(clock.now + Duration::from_secs(self.config.qris_expiry_seconds)),
        };
        // Tagihan bukan izin keluar: tidak ada Outcome::OpenGate.
        self.active_until = Some(clock.now + Duration::from_secs(self.config.qris_expiry_seconds));
        Reaction::note("Tagihan ditampilkan; palang tetap tertutup")
    }

    fn qris_ready(&mut self, qris: QrisDisplay, clock: &Clock) -> Reaction {
        if self.direction() != GateDirection::Out || !self.config.qris_enabled {
            return Reaction::note("QRIS tidak ditampilkan di lajur ini");
        }
        let bill = match &self.view {
            View::Bill { bill, .. } | View::Paying { bill, .. } => bill.clone(),
            _ => BillView {
                doc_no: qris.doc_no,
                product_name: qris.product_name.clone(),
                total: qris.total.unwrap_or(0),
                ..BillView::default()
            },
        };
        if let Some(doc) = qris.doc_no.or(bill.doc_no) {
            self.pending_doc = Some(doc);
        }
        self.approval_due = None;
        self.view = View::Bill {
            bill,
            qris: Some(qris),
            expires_at: Some(clock.now + Duration::from_secs(self.config.qris_expiry_seconds)),
        };
        self.active_until = Some(clock.now + Duration::from_secs(self.config.qris_expiry_seconds));
        Reaction::note("QRIS siap dipindai; palang tetap tertutup")
    }

    /// Kartu ditempel saat lajur belum siap. Tampilkan halaman gagal tanpa
    /// memproses transaksi, tanpa suara, dan tanpa perintah ke perangkat.
    fn card_blocked(&mut self, code: String, message: String, clock: &Clock) -> Reaction {
        self.pending = None;
        self.approval_due = None;
        self.scanner.busy = None;
        let audio = match code.as_str() {
            "GATE01" => vec![Cue::GateStillOpen],
            "GATE02" => vec![Cue::NoVehicle],
            _ => Vec::new(),
        };
        self.view = View::Failure { code };
        self.last_message = Some(message);
        self.next_retry = Some(clock.now + Duration::from_millis(self.config.retry_after_error_ms));
        self.active_until =
            Some(clock.now + Duration::from_millis(self.config.retry_after_error_ms));
        Reaction {
            audio,
            ..Reaction::default()
        }
    }

    /// Cermin hasil blokir kartu untuk controller UI tanpa efek samping.
    pub fn apply_card_blocked(&mut self, code: String, message: String) {
        let _ = self.card_blocked(code, message, &Clock::system());
    }

    fn rejected(&mut self, code: String, message: String, clock: &Clock) -> Reaction {
        let code = if code.trim().is_empty() {
            "9000".to_string()
        } else {
            code
        };
        let asking_retry = matches!(code.as_str(), "8004" | "80FD" | "80FE");
        self.pending = None;
        self.approval_due = None;
        self.scanner.busy = None;
        self.view = View::Failure { code: code.clone() };
        self.last_message = Some(message.clone());
        self.next_retry = Some(clock.now + Duration::from_millis(self.config.retry_after_error_ms));
        self.active_until =
            Some(clock.now + Duration::from_millis(self.config.retry_after_error_ms));
        let mut audio = vec![cue_for_code(&code)];
        if asking_retry {
            audio.push(Cue::CardRetry);
        }
        Reaction {
            commands: vec![self.stop_command(clock.now)],
            audio,
            message: Some(message),
            outcomes: Vec::new(),
        }
    }

    /// Terapkan hasil check-in ke controller UI tanpa menjalankan efek samping
    /// (palang/suara sudah ditangani oleh runtime operasional).
    pub fn apply_checkin_result(
        &mut self,
        ok: bool,
        card_number: Option<String>,
        code: String,
        message: String,
    ) {
        let _ = self.checkin_result(ok, card_number, None, code, message, &Clock::system());
    }

    pub fn apply_checkin_result_with_balance(
        &mut self,
        ok: bool,
        card_number: Option<String>,
        balance: Option<i64>,
        code: String,
        message: String,
    ) {
        let _ = self.checkin_result(ok, card_number, balance, code, message, &Clock::system());
    }

    /// Cerminkan status lajur dari runtime ke controller UI tanpa menjalankan
    /// perintah baca, suara, atau aksi palang (sudah dilakukan runtime).
    /// Mengembalikan pesan yang perlu ditampilkan UI, bila ada.
    pub fn mirror_lane(&mut self, status: LaneStatus) -> Option<String> {
        let previous = self.lane.status;
        self.lane.status = status;
        let vehicle_left = previous.loop_detected && !status.loop_detected;
        let success_shown = matches!(self.view, View::Success { .. } | View::Paid(_));
        if vehicle_left || (success_shown && status.accepts_transaction()) {
            // Transaksi selesai dan lajur siap lagi: kembali ke halaman awal.
            self.pending = None;
            self.approval_due = None;
            self.active_until = None;
            self.pending_doc = None;
            self.current_code = None;
            self.scanner.busy = None;
            self.scanner.ticket_scanned = None;
            self.receipt_shown_at = None;
            self.override_until = None;
            self.next_retry = None;
            self.announced = false;
            self.welcome_audio_at = None;
            self.mirrored_welcome_at = None;
            self.view = View::Idle;
        }
        if let Some(reason) = status.transaction_block_reason() {
            self.announced = false;
            self.mirrored_welcome_at = None;
            return Some(reason.to_string());
        }
        if self.announced {
            return None;
        }
        self.announced = true;
        self.mirrored_welcome_at = Some(Instant::now());
        // Sambutan cukup lewat suara/halaman; tidak perlu toast.
        None
    }

    fn checkin_result(
        &mut self,
        ok: bool,
        card_number: Option<String>,
        balance: Option<i64>,
        code: String,
        message: String,
        clock: &Clock,
    ) -> Reaction {
        self.success_balance = balance;
        self.pending = None;
        self.approval_due = None;
        self.scanner.busy = None;
        if ok {
            self.view = View::Success { card: card_number };
            self.last_message = Some(if message.is_empty() {
                "Check-in berhasil".into()
            } else {
                message.clone()
            });
            // Transaksi ini selesai. Bila lajur kembali siap (loop ON dan
            // palang tertutup) status harus memulai sikap sambutan lagi,
            // bukan tetap menampilkan halaman sukses.
            self.announced = false;
            self.override_until = Some(clock.now + OPEN_OVERRIDE);
            self.active_until = Some(clock.now + RECEIPT_LINGER);
            Reaction {
                commands: Vec::new(),
                outcomes: vec![Outcome::OpenGate, Outcome::StopReading],
                // Suara berhasil: "Silakan masuk."
                audio: vec![Cue::TicketPrinted],
                message: Some(if message.is_empty() {
                    "Check-in berhasil".into()
                } else {
                    message
                }),
                ..Reaction::default()
            }
        } else {
            let code = if code.trim().is_empty() {
                "9000".to_string()
            } else {
                code
            };
            self.view = View::Failure { code: code.clone() };
            self.last_message = Some(if message.is_empty() {
                "Check-in gagal".into()
            } else {
                message.clone()
            });
            self.next_retry =
                Some(clock.now + Duration::from_millis(self.config.retry_after_error_ms));
            self.active_until =
                Some(clock.now + Duration::from_millis(self.config.retry_after_error_ms));
            Reaction {
                commands: Vec::new(),
                outcomes: vec![Outcome::StopReading],
                audio: vec![Cue::ErrorTechnical],
                message: Some(if message.is_empty() {
                    "Check-in gagal".into()
                } else {
                    message
                }),
                ..Reaction::default()
            }
        }
    }

    fn fail(&mut self, code: &str, clock: &Clock, audio: Vec<Cue>) -> Reaction {
        let code = code.to_string();
        self.view = View::Failure { code: code.clone() };
        self.pending = None;
        self.approval_due = None;
        // Kegagalan tampil sekurang-kurangnya satu jeda penuh.
        self.next_retry = Some(clock.now + Duration::from_millis(self.config.retry_after_error_ms));
        self.active_until =
            Some(clock.now + Duration::from_millis(self.config.retry_after_error_ms));
        Reaction {
            audio,
            message: Some(failure_text(&code).1.to_string()),
            ..Reaction::default()
        }
    }

    fn expire(&mut self, _clock: &Clock) -> Reaction {
        self.approval_due = None;
        self.pending = None;
        self.scanner.busy = None;
        self.active_until = None;
        self.next_retry = None;
        self.last_message = None;
        self.view = View::Idle;
        self.announced = false;
        self.welcome_audio_at = None;
        self.mirrored_welcome_at = None;
        tracing::info!("Waktu baca kartu habis; transaksi dibatalkan tanpa pesan ke pengguna");
        Reaction {
            // Hanya menghentikan pembacaan lokal.
            outcomes: vec![Outcome::StopReading],
            ..Reaction::default()
        }
    }

    fn printer_finished(&mut self, ok: bool, error: Option<String>) -> Reaction {
        self.printer.busy = false;
        self.printer.last_error = error.clone();
        if let View::Printing(receipt) = self.view.clone() {
            self.view = View::Paid(receipt);
        }
        if ok {
            Reaction::note("Struk tercetak")
        } else {
            let cue = if error
                .as_deref()
                .is_some_and(|message| {
                    message.contains("No default destination")
                        || message.contains("printer tidak tersedia")
                })
            {
                Cue::PrinterUnavailable
            } else {
                Cue::ErrorTechnical
            };
            Reaction {
                audio: vec![cue],
                message: Some(error.unwrap_or_else(|| "Printer gagal mencetak struk".into())),
                ..Reaction::default()
            }
        }
    }

    /// BR-08: cetak lewat sensor mengosongkan referensi struk.
    fn print_last(&mut self) -> Reaction {
        let Some(receipt) = self.last_receipt.clone() else {
            return Reaction::note("Tidak ada struk untuk dicetak");
        };
        self.last_receipt = None;
        self.printer.busy = true;
        self.view = View::Printing(receipt);
        Reaction {
            outcomes: vec![Outcome::Print],
            ..Reaction::default()
        }
    }

    // -- bantuan -----------------------------------------------------------

    fn read_command(&self) -> PrepaidCommand {
        match self.direction() {
            GateDirection::In => PrepaidCommand::InStart {
                terminal_id: self.config.payment_id.clone(),
                parking_product_id: self.product(),
                is_one_way_reader: self.config.is_one_way_reader,
                card_type_blocked: self.config.card_type_blocked.clone(),
            },
            GateDirection::Out => PrepaidCommand::OutStart {
                terminal_id: self.config.payment_id.clone(),
                parking_product_id: self.product(),
                is_single_gate: self.config.is_single_gate,
            },
        }
    }

    fn stop_command(&self, at: Instant) -> PrepaidCommand {
        PrepaidCommand::StopRead {
            lane: self.effective_lane(at).into(),
        }
    }

    fn set_checking(&mut self, what: Checking, _clock: &Clock) {
        self.view = View::Checking { what };
        self.scanner.busy = Some(what);
        // Siklus pembacaan tidak dibatasi timer lokal. Perubahan hanya
        // berasal dari response reader/server atau status lajur.
        self.approval_due = None;
        self.active_until = None;
        self.next_retry = None;
    }

    /// Bersihkan transaksi tanpa mengubah status lajur.
    fn clear(&mut self, clock: &Clock) -> Reaction {
        let was_active = self.busy();
        self.pending = None;
        self.approval_due = None;
        self.active_until = None;
        self.pending_doc = None;
        self.current_code = None;
        self.scanner.busy = None;
        self.scanner.ticket_scanned = None;
        self.receipt_shown_at = None;
        let _ = (was_active, clock);
        Reaction::default()
    }

    fn record_sim_check_in(
        &mut self,
        card_number: Option<String>,
        product_name: Option<String>,
        is_card: bool,
    ) {
        if self.mode != Mode::Simulator {
            return;
        }
        let code = match (&card_number, is_card) {
            (Some(card), true) => format!("KARTU:{}", normalize_card(card)),
            _ => match &self.current_code {
                Some(code) => code.clone(),
                None => return,
            },
        };
        let _ = self.sim.check_in(NewSession {
            code: &code,
            product_code: &self.product(),
            product_name: product_name
                .as_deref()
                .unwrap_or(self.lane.vehicle.display()),
            card_number: card_number.as_deref(),
            vehicle_number: None,
            now: unix_now(),
            hourly: self.tariff.hourly(self.lane.vehicle),
        });
    }

    fn sim_find(&self, code: &str) -> Option<Bill> {
        if self.mode != Mode::Simulator {
            return None;
        }
        let key = if let Some(number) = code_number(code) {
            format!("TIKET:{number}")
        } else if code.starts_with("KARTU:") {
            code.to_string()
        } else {
            let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() >= 6 {
                format!("KARTU:{digits}")
            } else {
                format!("TIKET:{}", code.trim())
            }
        };
        let session = self.sim.find_open(&key)?;
        Some(Bill::from_session(
            &session,
            self.tariff,
            unix_now(),
            self.lane.vehicle,
        ))
    }

    /// Mode simulasi: tiket dibuat langsung oleh server lokal.
    fn sim_ticket(&mut self, clock: &Clock) -> Reaction {
        self.ticket_seed = self.ticket_seed.wrapping_add(1);
        let code = ticket_code(self.ticket_seed, clock.unix as u64);
        let number = code_number(&code).unwrap_or(self.ticket_seed % 10_000_000_000);
        let session = match self.sim.check_in(NewSession {
            code: &format!("TIKET:{number}"),
            product_code: &self.product(),
            product_name: self.lane.vehicle.display(),
            card_number: None,
            vehicle_number: None,
            now: clock.unix,
            hourly: self.tariff.hourly(self.lane.vehicle),
        }) {
            Ok(session) => session,
            Err(_) => return self.rejected("0002".into(), "Sesi tiket sudah ada".into(), clock),
        };
        let bill = Bill::from_session(&session, self.tariff, clock.unix, self.lane.vehicle);
        self.current_code = Some(format!("TIKET:{number}"));
        let receipt = ReceiptView {
            doc_no: Some(bill.doc_no),
            total: 0,
            duration: None,
            card_number: None,
            product_name: Some(bill.product_name),
            vehicle_number: None,
        };
        self.last_receipt = Some(receipt.clone());
        self.view = View::Paid(receipt);
        self.receipt_shown_at = Some(clock.now + RECEIPT_LINGER);
        self.override_until = Some(clock.now + OPEN_OVERRIDE);
        self.active_until = Some(clock.now + RECEIPT_LINGER);
        let mut reaction = Reaction {
            commands: vec![PrepaidCommand::TicketIssue {
                terminal_id: self.config.payment_id.clone(),
                parking_product_id: self.product(),
                ref_id: None,
            }],
            outcomes: vec![Outcome::OpenGate],
            audio: vec![Cue::TicketPrinted],
            message: Some(format!("Tiket {code} dibuat")),
        };
        if !self.config.print_after {
            reaction.audio.clear();
        }
        reaction
    }

    /// Mode simulasi: hasil diperhitungkan dari status layar saat ini.
    fn sim_step(&mut self, clock: &Clock) -> Option<Reaction> {
        match &self.pending {
            Some(Pending::CardRead { card }) => {
                let card = card.clone();
                self.pending = None;
                Some(self.check_in_approved(card, None, true, clock))
            }
            Some(Pending::Inquiry { bill }) => {
                let bill = bill.clone();
                match bill {
                    None => {
                        self.pending = None;
                        Some(self.rejected(
                            "0001".into(),
                            "Data parkir tidak ditemukan".into(),
                            clock,
                        ))
                    }
                    Some(bill) if bill.total == 0 => {
                        let receipt = ExitReceipt {
                            doc_no: bill.doc_no,
                            grand_total: 0,
                            card_number: bill.card_number.clone(),
                            product_name: Some(bill.product_name.clone()),
                            vehicle_number: bill.vehicle_number.clone(),
                            duration: Some(format_duration(bill.minutes)),
                            ..ExitReceipt::default()
                        };
                        Some(self.exit_approved(receipt, clock))
                    }
                    Some(bill) => {
                        self.pending = None;
                        let view = BillView::from_sim(&bill);
                        self.pending_doc = Some(bill.doc_no);
                        self.view = View::Bill {
                            bill: view.clone(),
                            qris: self.config.qris_enabled.then(|| QrisDisplay {
                                qr_text: format!("PARKIR-SIM-{:06}-{}", bill.doc_no, view.total),
                                total: Some(view.total),
                                doc_no: Some(bill.doc_no),
                                product_name: Some(bill.product_name.clone()),
                                ..QrisDisplay::default()
                            }),
                            expires_at: Some(
                                clock.now + Duration::from_secs(self.config.qris_expiry_seconds),
                            ),
                        };
                        self.active_until =
                            Some(clock.now + Duration::from_secs(self.config.qris_expiry_seconds));
                        Some(Reaction::note("Tagihan tampil; palang tetap tertutup"))
                    }
                }
            }
            Some(Pending::Payment) => {
                let doc = self.pending_doc;
                let session = doc.and_then(|doc| self.sim.find_by_id(doc as i64));
                self.pending = None;
                match session {
                    None => Some(self.rejected(
                        "0001".into(),
                        "Data parkir tidak ditemukan".into(),
                        clock,
                    )),
                    Some(session) => {
                        let bill = Bill::from_session(
                            &session,
                            self.tariff,
                            clock.unix,
                            self.lane.vehicle,
                        );
                        let receipt = ExitReceipt {
                            doc_no: bill.doc_no,
                            grand_total: bill.total,
                            card_number: bill.card_number.clone(),
                            product_name: Some(bill.product_name.clone()),
                            vehicle_number: bill.vehicle_number.clone(),
                            duration: Some(format_duration(bill.minutes)),
                            ..ExitReceipt::default()
                        };
                        Some(self.exit_approved(receipt, clock))
                    }
                }
            }
            Some(Pending::TicketIssue { .. }) => {
                self.pending = None;
                Some(self.check_in_approved(None, None, false, clock))
            }
            None => None,
        }
    }

    // -- tampilan ----------------------------------------------------------

    /// Teks tombol aksi utama.
    pub fn action_label(&self) -> Option<&'static str> {
        match &self.view {
            View::Idle => Some(match self.direction() {
                GateDirection::In => "AMBIL TIKET",
                GateDirection::Out => "PINDAI TIKET",
            }),
            View::Failure { .. } => Some("TEMPEL ULANG KARTU"),
            _ => None,
        }
    }

    /// Isi panel status.
    pub fn copy(&self) -> Copy {
        match &self.view {
            View::Idle => Copy {
                category: if self.direction() == GateDirection::In {
                    "PETUNJUK"
                } else {
                    "TIKET PARKIR"
                },
                title: "TEMPEL KARTU",
                title2: Some(match self.direction() {
                    GateDirection::In => "ATAU TEKAN TOMBOL",
                    GateDirection::Out => "UNTUK MEMBAYAR",
                }),
                hint: "Tunggu palang terbuka sebelum maju.",
                note: None,
                tone: PanelTone::Neutral,
            },
            View::Checking { what } => {
                let (category, title) = waiting_text(self.direction());
                Copy {
                    category,
                    title,
                    title2: None,
                    hint: match what {
                        Checking::Card => "Sedang memverifikasi kartu Anda…",
                        Checking::Ticket => "Sedang mencari sesi tiket Anda…",
                        Checking::Payment => "Menunggu konfirmasi pembayaran Anda…",
                    },
                    note: Some("Jangan maju sebelum palang terbuka."),
                    tone: PanelTone::Warning,
                }
            }
            View::Success { .. } => Copy {
                category: "AKSES BERHASIL",
                title: "SILAKAN MASUK",
                title2: None,
                hint: "Tunggu palang terbuka, lalu maju perlahan.",
                note: Some("Simpan tiket atau kartu Anda hingga keluar."),
                tone: PanelTone::Success,
            },
            View::Failure { code } => {
                let (title, hint, note) = failure_text(code);
                Copy {
                    category: "AKSES GAGAL",
                    title,
                    title2: None,
                    hint,
                    note: Some(note),
                    tone: PanelTone::Danger,
                }
            }
            View::Bill { .. } | View::Paying { .. } => Copy {
                category: "TAGIHAN",
                title: "TEMPEL KARTU",
                title2: Some("ATAU PINDAI QRIS"),
                hint: "Tunggu palang terbuka sebelum maju.",
                note: None,
                tone: PanelTone::Warning,
            },
            View::Paid(_) | View::Printing(_) => Copy {
                category: "PEMBAYARAN BERHASIL",
                title: "PEMBAYARAN BERHASIL",
                title2: None,
                hint: "Tunggu palang terbuka sebelum maju.",
                note: Some("Terima kasih. Hati-hati di jalan."),
                tone: PanelTone::Success,
            },
        }
    }

    pub fn receipt_rows(&self) -> Vec<(&'static str, String)> {
        match &self.view {
            View::Paid(receipt) | View::Printing(receipt) => receipt_rows(receipt),
            _ => Vec::new(),
        }
    }

    pub fn bill_rows(&self) -> Vec<(&'static str, String)> {
        match &self.view {
            View::Bill { bill, .. } | View::Paying { bill, .. } => bill_rows(bill),
            _ => Vec::new(),
        }
    }

    pub fn receipt(&self) -> Option<&ReceiptView> {
        match &self.view {
            View::Paid(receipt) | View::Printing(receipt) => Some(receipt),
            _ => None,
        }
    }
}

impl From<LaneStatus> for LaneSignal {
    fn from(status: LaneStatus) -> Self {
        Self {
            loop_detected: status.loop_detected,
            gate_ready: status.gate_ready,
        }
    }
}

/// Isi panel status.
#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    pub category: &'static str,
    pub title: &'static str,
    pub title2: Option<&'static str>,
    pub hint: &'static str,
    pub note: Option<&'static str>,
    pub tone: PanelTone,
}

pub fn receipt_rows(receipt: &ReceiptView) -> Vec<(&'static str, String)> {
    vec![
        (
            "Durasi parkir",
            receipt.duration.clone().unwrap_or_else(|| "-".into()),
        ),
        ("Nomor kartu", format_card(receipt.card_number.as_deref())),
        (
            "Jenis kendaraan",
            receipt.product_name.clone().unwrap_or_else(|| "-".into()),
        ),
        (
            "Plat nomor",
            receipt.vehicle_number.clone().unwrap_or_else(|| "-".into()),
        ),
    ]
}

pub fn bill_rows(bill: &BillView) -> Vec<(&'static str, String)> {
    vec![
        (
            "Durasi parkir",
            bill.duration.clone().unwrap_or_else(|| "-".into()),
        ),
        ("Nomor kartu", format_card(bill.card_number.as_deref())),
        (
            "Member",
            bill.member_name.clone().unwrap_or_else(|| "-".into()),
        ),
        (
            "Nomor dokumen",
            bill.doc_no
                .map(|doc| format!("{doc:06}"))
                .unwrap_or_else(|| "-".into()),
        ),
    ]
}

/// Kelompokkan nomor kartu 4-4-4 seperti desain.
pub fn format_card(card: Option<&str>) -> String {
    let Some(card) = card else { return "-".into() };
    let digits: String = card.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 8 {
        return card.to_string();
    }
    digits
        .as_bytes()
        .chunks(4)
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn normalize_card(code: &str) -> String {
    let code = code.trim();
    let code = code.split_once('|').map(|(_, rest)| rest).unwrap_or(code);
    code.chars().filter(|c| !c.is_whitespace()).collect()
}

/// "02 jam 15 menit" dari menit.
pub fn format_duration(minutes: i64) -> String {
    let minutes = minutes.max(0);
    let (hours, mins) = (minutes / 60, minutes % 60);
    if hours == 0 {
        format!("{mins:02} menit")
    } else {
        format!("{hours:02} jam {mins:02} menit")
    }
}

/// Rupiah gaya desain: `Rp. 100.000,-`.
pub fn rupiah(amount: i64) -> String {
    let digits = amount.abs().to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    if amount < 0 {
        format!("-Rp. {out},-")
    } else {
        format!("Rp. {out},-")
    }
}
