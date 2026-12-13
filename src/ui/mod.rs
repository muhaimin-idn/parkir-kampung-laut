//! Layar kiosk (eframe) yang mengikuti desain FigCraft "Parkir Kampung Laut".
//!
//! Kanvas digambar pada ukuran desain 1440×800 lalu diskalakan ke ukuran
//! jendela, sehingga tata letak layar operasional sama dengan desain saat
//! layar penuh. Panel pratinjau dan pengaturan berada di luar kanvas desain.

mod ads;
mod assets;
mod camera;
pub mod canvas;
mod fonts;
mod notice;
mod panels;
mod snapshot;
mod theme;

use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, PointerButton, Rect, Vec2, TextureHandle, TextureOptions};

use crate::config::{ConfigFile, TerminalConfig};
use crate::controller::core::{
    Clock, Controller, Event, Mode, Outcome, Reaction, ReceiptView, View,
};
use crate::defs::{Palette, IN_PALETTE, OUT_PALETTE};
use crate::domain::GateDirection;
use crate::ledger::Tariff;

use assets::Images;
use notice::Notices;

pub const APP_TITLE: &str = "Terminal Parkir Kampung Laut";

/// Pengaturan tampilan yang tidak memengaruhi transaksi.
#[derive(Clone, Debug)]
pub struct UiSettings {
    pub show_panel: bool,
    pub show_activity: bool,
    pub show_settings: bool,
    /// Tab modal pengaturan: 0 transaksi, 1 perangkat, 2 kebijakan.
    pub settings_tab: u8,
    pub fullscreen: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            show_panel: false,
            show_activity: false,
            show_settings: false,
            settings_tab: 0,
            fullscreen: false,
        }
    }
}

/// Bagian layar yang dapat diklik (koordinat desain).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Ticket,
    QrPaid,
    Retry,
    Help,
    /// Chip status lajur: buka status perangkat atau simulasi.
    Status,
}

/// Kesehatan perangkat untuk panel diagnosa.
#[derive(Clone, Debug, Default)]
pub struct DeviceHealth {
    pub gate_ok: bool,
    pub reader_ok: bool,
    pub printer_ok: bool,
    pub network_ok: bool,
    pub detail: Option<String>,
}

/// Peristiwa yang dikirim pengendali latar ke UI.
#[derive(Clone, Debug)]
pub enum InboxEvent {
    Controller(Event),
    /// Hasil check-in PC/SC dari utas perangkat: hanya mengubah tampilan UI.
    /// Perintah palang/suara sudah dieksekusi runtime, jadi tidak di-react ulang.
    CheckinResult(Event),
    /// Status lajur dari pengendali perangkat. Dipakai UI untuk mengembalikan
    /// halaman ke awal tanpa mengulang perintah/suara yang sudah dijalankan runtime.
    LaneObserved(crate::domain::LaneStatus),
    /// Kartu ditempel saat palang terbuka / kendaraan tidak terdeteksi:
    /// tampilkan halaman gagal tanpa memproses transaksi.
    CardBlocked {
        code: String,
        message: String,
    },
    Health(DeviceHealth),
    Log(String),
    Command(crate::nett::prepaid::PrepaidCommand),
}

/// Jembatan UI ↔ pengendali perangkat.
pub struct Bridge {
    pub(crate) detected_vehicle: Mutex<Option<crate::domain::VehicleKind>>,
    /// Kondisi palang yang benar-benar dilaporkan pengendali (IN2).
    pub(crate) gate_is_open: Mutex<bool>,
    /// Empat input controller, sesuai urutan IN1..IN4.
    pub(crate) controller_inputs: Mutex<[bool; 4]>,
    events: Mutex<Vec<InboxEvent>>,
    /// Antrean terpisah untuk perintah UI → runtime agar `read_events()`
    /// tidak menguras event hasil check-in sebelum sempat dibaca UI.
    commands: Mutex<Vec<crate::nett::prepaid::PrepaidCommand>>,
    outcomes: Mutex<Vec<Outcome>>,
}

impl Default for Bridge {
    fn default() -> Self {
        Self {
            events: Mutex::new(Vec::new()),
            commands: Mutex::new(Vec::new()),
            outcomes: Mutex::new(Vec::new()),
            detected_vehicle: Mutex::default(),
            gate_is_open: Mutex::new(false),
            controller_inputs: Mutex::new([false; 4]),
        }
    }
}

impl Bridge {
    pub fn push_event(&self, event: InboxEvent) {
        self.events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(event);
    }

    pub fn take_events(&self) -> Vec<InboxEvent> {
        std::mem::take(
            &mut *self
                .events
                .lock()
                .unwrap_or_else(|error| error.into_inner()),
        )
    }

    pub fn push_command(&self, command: crate::nett::prepaid::PrepaidCommand) {
        self.commands
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(command);
    }

    pub fn take_commands(&self) -> Vec<crate::nett::prepaid::PrepaidCommand> {
        std::mem::take(
            &mut *self
                .commands
                .lock()
                .unwrap_or_else(|error| error.into_inner()),
        )
    }

    pub fn send_outcome(&self, outcome: Outcome) {
        self.outcomes
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(outcome);
    }

    pub fn take_outcomes(&self) -> Vec<Outcome> {
        std::mem::take(
            &mut *self
                .outcomes
                .lock()
                .unwrap_or_else(|error| error.into_inner()),
        )
    }
}

pub struct App {
    pub controller: Controller,
    pub mode: Mode,
    pub settings: UiSettings,
    pub palette: Palette,
    pub images: Images,
    pub logo_texture: Option<TextureHandle>,
    pub logo_loaded_path: String,
    camera: camera::Camera,
    ads: ads::PlaylistPlayer,
    welcome_audio: Option<Child>,
    snapshot: snapshot::Snapshot,
    pub notices: Notices,
    pub activity_log: Vec<String>,
    pub hits: Vec<(Rect, Hit)>,
    pub bridge: Option<Arc<Bridge>>,
    pub health: DeviceHealth,
    pub config_file: ConfigFile,
    pub config_draft: TerminalConfig,
    pub config_warning: Option<String>,
    pub tariff: Tariff,
    pub sim: SimState,
    /// Port serial yang terakhir dipindai dari panel pengaturan.
    pub serial_ports: Vec<String>,
    /// Pembaca PC/SC yang terakhir dipindai dari panel pengaturan.
    pub pcsc_readers: Vec<String>,
    /// Printer CUPS yang terakhir dipindai dari panel pengaturan.
    pub printers: Vec<String>,
    /// Penanda utas perangkat operasional agar bisa disambungkan ulang.
    pub runtime_stop: Option<Arc<AtomicBool>>,
    pub runtime_state: Option<PathBuf>,
    /// Minta modal pengaturan mulai dari gulungan paling atas.
    pub settings_scroll_top: bool,
    pub started: bool,
    last_poll: Instant,
    /// Kapan kondisi mulai iklan pertama kali terpenuhi (untuk timeout play).
    ads_condition_since: Option<Instant>,
}

/// Kondisi lajur pada panel pratinjau.
#[derive(Clone, Debug, Default)]
pub struct SimState {
    pub card_input: String,
    pub vehicle: u8,
    pub presence: bool,
    pub gate_ready: bool,
}

impl App {
    pub fn new(
        config_file: ConfigFile,
        mode: Mode,
        settings: UiSettings,
        bridge: Option<Arc<Bridge>>,
        tariff: Tariff,
        health: DeviceHealth,
    ) -> Self {
        let config = config_file.config.clone();
        let controller = Controller::new(config.clone(), mode, tariff);
        Self {
            palette: if config.is_gate_out {
                OUT_PALETTE
            } else {
                IN_PALETTE
            },
            controller,
            mode,
            settings,
            images: Images::default(),
            logo_texture: None,
            logo_loaded_path: String::new(),
            camera: camera::Camera::default(),
            ads: Default::default(),
            welcome_audio: None,
            snapshot: Default::default(),
            notices: Notices::default(),
            activity_log: Vec::new(),
            hits: Vec::new(),
            bridge,
            health,
            config_draft: config,
            config_warning: None,
            config_file,
            tariff,
            sim: SimState::default(),
            serial_ports: Vec::new(),
            pcsc_readers: Vec::new(),
            printers: Vec::new(),
            runtime_stop: None,
            runtime_state: None,
            settings_scroll_top: false,
            started: false,
            last_poll: Instant::now(),
            ads_condition_since: None,
        }
    }

    pub fn config_warning(mut self, warning: Option<String>) -> Self {
        self.config_warning = warning;
        self
    }

    pub fn direction(&self) -> GateDirection {
        self.controller.direction()
    }

    pub fn apply(&mut self, event: Event) {
        let reaction = self.controller.handle(event, &Clock::system());
        self.react(reaction);
    }

    pub fn react(&mut self, reaction: Reaction) {
        for command in &reaction.commands {
            if let Some(bridge) = &self.bridge {
                bridge.push_command(command.clone());
            }
        }
        for outcome in &reaction.outcomes {
            self.run_outcome(outcome.clone());
        }
        for cue in &reaction.audio {
            self.controller.last_cue = Some(*cue);
            tracing::info!("panduan suara: {}", cue.caption());
            #[cfg(not(target_arch = "wasm32"))]
            if self.mode == Mode::Operational {
                if cue.is_welcome() {
                    // Suara sambutan operasional diputar dan diulang oleh
                    // runtime agar hanya ada satu pemutar audio.
                    continue;
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                if let Some(mut child) = self.welcome_audio.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                match crate::driver::sound::spawn(*cue) {
                    Ok(child) => self.welcome_audio = Some(child),
                    Err(error) => tracing::warn!("{error}"),
                }
            }
        }
        if let Some(message) = &reaction.message {
            self.notices.info(message.clone());
        }
        if self.controller.want_auto_print() {
            if let Some(receipt) = self.controller.take_last_receipt() {
                self.run_outcome(Outcome::Print);
                if self.bridge.is_none() {
                    self.write_sim_receipt(&receipt);
                }
            }
        }
    }

    fn run_outcome(&mut self, outcome: Outcome) {
        if let Some(bridge) = &self.bridge {
            bridge.send_outcome(outcome);
            return;
        }
        match outcome {
            Outcome::OpenGate => self.notices.info("Palang dibuka (simulasi)"),
            Outcome::CloseGate => self.notices.info("Palang ditutup (simulasi)"),
            Outcome::StopReading => {}
            Outcome::Print => {
                let receipt = self.controller.receipt().cloned();
                self.controller.handle(
                    Event::PrinterFinished {
                        ok: true,
                        error: None,
                    },
                    &Clock::system(),
                );
                if receipt.is_some() {
                    self.notices.info("Struk tercetak (simulasi)");
                }
            }
        }
    }

    fn write_sim_receipt(&mut self, receipt: &ReceiptView) {
        let dir = std::env::temp_dir().join("parkir-kampung-laut");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("struk.txt"));
        let text =
            crate::driver::printer::receipt_text(&self.controller.config, receipt, "simulasi");
        if std::fs::write(&path, text).is_ok() {
            self.notices
                .info(format!("Struk simulasi: {}", path.display()));
        }
    }

    fn tick(&mut self, ctx: &egui::Context) {
        if !self.started {
            self.started = true;
            if let Some(warning) = self.config_warning.take() {
                self.notices.warn(warning);
            }
        }
        if self.last_poll.elapsed() >= Duration::from_millis(100) {
            self.last_poll = Instant::now();
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(child) = self.welcome_audio.as_mut() {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        self.welcome_audio = None;
                        self.controller.welcome_audio_finished(Instant::now());
                    }
                    Ok(None) => {
                        self.controller.welcome_audio_playing();
                    }
                    Err(error) => {
                        tracing::warn!("status suara gagal dibaca: {error}");
                        self.welcome_audio = None;
                        self.controller.welcome_audio_finished(Instant::now());
                    }
                }
            }
            let reaction = self.controller.poll(&Clock::system());
            self.react(reaction);
            if let Some(bridge) = &self.bridge {
                for event in bridge.take_events() {
                    match event {
                        InboxEvent::Controller(event) => {
                            self.activity_log.push(format!("{event:?}"));
                            self.apply(event);
                        }
                        InboxEvent::CheckinResult(Event::CheckinResult {
                            ok,
                            card_number,
                            balance,
                            code,
                            message,
                        }) => {
                            self.controller.apply_checkin_result_with_balance(
                                ok,
                                card_number,
                                balance,
                                code,
                                message,
                            );
                        }
                        InboxEvent::CheckinResult(_) => {}
                        InboxEvent::LaneObserved(status) => {
                            if let Some(message) = self.controller.mirror_lane(status) {
                                self.notices.info(message);
                            }
                        }
                        InboxEvent::CardBlocked { code, message } => {
                            self.controller.apply_card_blocked(code, message);
                        }
                        InboxEvent::Health(health) => self.health = health,
                        InboxEvent::Log(line) => {
                            self.activity_log.push(line.clone());
                            self.notices.info(line);
                        }
                        InboxEvent::Command(_) => {}
                    }
                }
            }
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn on_hit(&mut self, hit: Hit) {
        match hit {
            Hit::Ticket => self.apply(Event::TicketPressed),
            Hit::Retry => {
                let card = if self.sim.card_input.trim().is_empty() {
                    "014088216395".to_string()
                } else {
                    self.sim.card_input.clone()
                };
                self.apply(Event::Reset);
                self.apply(Event::CardScanned(card));
            }
            Hit::QrPaid => {
                let (qr, total) = match &self.controller.view {
                    View::Bill { bill, qris, .. } => (
                        qris.as_ref()
                            .map(|qris| qris.qr_text.clone())
                            .unwrap_or_default(),
                        bill.total,
                    ),
                    View::Paying { bill, qr_text } => (qr_text.clone(), bill.total),
                    _ => return,
                };
                self.apply(Event::QrisPaid {
                    qr_code: qr,
                    amount: Some(total),
                    transaction_id: Some(format!("SIM-{}", crate::controller::core::unix_now())),
                });
            }
            Hit::Help => self.notices.warn("Hubungi petugas parkir di pos gerbang."),
            Hit::Status => {
                self.settings.show_panel = true;
                self.settings.show_settings = false;
            }
        }
    }

    pub fn sim_card(&mut self, blocked: bool) {
        let card = if self.sim.card_input.trim().is_empty() {
            "014088216395".to_string()
        } else {
            self.sim.card_input.clone()
        };
        let code = if blocked { format!("02|{card}") } else { card };
        self.apply(Event::CardScanned(code));
    }

    pub fn sim_presence(&mut self, presence: bool) {
        self.sim.presence = presence;
        self.sim.gate_ready = presence;
        self.apply(Event::LaneObserved(crate::domain::LaneStatus {
            loop_detected: presence,
            gate_ready: presence,
        }));
    }

    pub fn sim_gate_ready(&mut self, ready: bool) {
        self.sim.gate_ready = ready;
        self.apply(Event::LaneObserved(crate::domain::LaneStatus {
            loop_detected: self.sim.presence,
            gate_ready: ready,
        }));
    }

    pub fn sim_vehicle(&mut self, index: u8) {
        self.sim.vehicle = index;
        self.apply(Event::VehicleSelected(match index {
            1 => crate::domain::VehicleKind::Car,
            2 => crate::domain::VehicleKind::Bus,
            _ => crate::domain::VehicleKind::Motorcycle,
        }));
    }

    pub fn sim_bill(&mut self) {
        let total = match self.sim.vehicle {
            1 => 5_000,
            2 => 10_000,
            _ => 2_000,
        };
        let doc = (crate::controller::core::unix_now() as u64) % 1_000_000;
        self.apply(Event::Advertisement {
            qr: format!("PARKIR-SIM-{doc}-{total}"),
            total,
            doc_no: Some(doc),
        });
    }

    pub fn sim_exit(&mut self, approved: bool) {
        if approved {
            let total = match self.sim.vehicle {
                1 => 5_000,
                2 => 10_000,
                _ => 2_000,
            };
            let doc = self
                .controller
                .pending_doc
                .unwrap_or_else(|| crate::controller::core::unix_now() as u64 % 100_000);
            self.apply(Event::ExitApproved(
                crate::controller::prepaid::ExitReceipt {
                    doc_no: doc,
                    grand_total: total,
                    duration: Some("02 jam 15 menit".into()),
                    product_name: Some(
                        match self.sim.vehicle {
                            1 => "Mobil",
                            2 => "Bus",
                            _ => "Sepeda motor",
                        }
                        .to_string(),
                    ),
                    vehicle_number: Some("B 1234 ABC".into()),
                    card_number: Some("0140 8821 6395".into()),
                    ..Default::default()
                },
            ));
        } else {
            self.apply(Event::Rejected {
                code: "804F".into(),
                message: "SALDO TIDAK CUKUP".into(),
            });
        }
    }

    pub fn save_config(&mut self) {
        self.config_draft.camera_in_rtsp = self.config_draft.camera_in_rtsp.trim().to_string();
        self.config_draft.camera_out_rtsp = self.config_draft.camera_out_rtsp.trim().to_string();
        if !camera::valid_source(&self.config_draft.camera_out_rtsp) {
            self.notices
                .error("Masukkan alamat RTSP yang valid untuk kamera keluar");
            return;
        }
        let source = &self.config_draft.camera_in_rtsp;
        if !camera::valid_source(source) {
            self.notices
                .error("Masukkan alamat rtsp:// atau rtsps:// untuk kamera masuk");
            return;
        }
        match self.config_file.save(&self.config_draft) {
            Ok(()) => {
                if self.controller.config.camera_in_rtsp != *source
                    || self.controller.config.camera_out_rtsp != self.config_draft.camera_out_rtsp
                    || self.controller.config.is_gate_out != self.config_draft.is_gate_out
                {
                    self.camera = camera::Camera::default();
                    self.snapshot = Default::default();
                }
                if self.controller.config.ads_playlist != self.config_draft.ads_playlist {
                    self.ads.rewind_playlist();
                }
                if self.controller.config.ads_play_timeout_ms
                    != self.config_draft.ads_play_timeout_ms
                {
                    self.ads_condition_since = None;
                }
                self.controller.config = self.config_draft.clone();
                self.palette = if self.config_draft.is_gate_out {
                    OUT_PALETTE
                } else {
                    IN_PALETTE
                };
                self.restart_runtime();
                self.notices.info("konfig-gate.json tersimpan");
                self.settings.show_settings = false;
            }
            Err(error) => self.notices.error(error),
        }
    }

    /// Sambungkan ulang perangkat setelah port atau alamat berubah.
    fn restart_runtime(&mut self) {
        if self.mode != Mode::Operational {
            return;
        }
        let Some(stop) = self.runtime_stop.take() else {
            return;
        };
        stop.store(false, Ordering::Relaxed);
        // Beri utas lama waktu menutup port serial sebelum port dibuka lagi.
        std::thread::sleep(Duration::from_millis(350));
        let bridge = Arc::new(Bridge::default());
        self.bridge = Some(bridge.clone());
        self.runtime_stop = Some(crate::runtime::spawn(
            &self.config_draft,
            bridge,
            self.runtime_state.clone(),
        ));
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let color = self.palette.page_bg;
        [
            color.r() as f32 / 255.0,
            color.g() as f32 / 255.0,
            color.b() as f32 / 255.0,
            1.0,
        ]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        self.hits.clear();
        theme::setup(ctx, &self.palette);
        self.shortcuts(ctx);
            let modal_open = self.settings.show_settings
                || self.settings.show_panel
                || self.settings.show_activity;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(self.palette.page_bg))
            .show(ctx, |ui| {
                let screen = ui.max_rect();
                let config = self.controller.config.clone();
        if config.logo_path != self.logo_loaded_path {
            self.logo_texture = assets::load_external_image(&config.logo_path).map(|image| {
                ctx.load_texture("terminal-logo", image, TextureOptions::LINEAR)
            });
            self.logo_loaded_path = config.logo_path.clone();
        }
                // Semua status berasal dari pengendali/simulator eksternal
                // lewat protokol masing-masing, lalu disimpan bridge oleh
                // runtime. Tidak ada flag palang/loop buatan lokal.
                let (gate_open, no_vehicle) = self
                    .bridge
                    .as_ref()
                    .map(|bridge| {
                        (
                            *bridge.gate_is_open.lock().unwrap(),
                            bridge.detected_vehicle.lock().unwrap().is_none(),
                        )
                    })
                    .unwrap_or((false, false));
                // Setting baru meng-override transaksi aktif: iklan boleh muncul
                // saat palang terbuka walau kendaraan masih terdeteksi, atau
                // saat tidak ada kendaraan walau layar masih menunjukkan hasil.
                let forced_window = config.ads_when_gate_open && (gate_open || no_vehicle);
                let ads_ready = !modal_open
                    && config.ads_enabled
                    && (forced_window || (self.controller.transaction_idle() && no_vehicle));
                if ads_ready {
                    if self.ads_condition_since.is_none() {
                        self.ads_condition_since = Some(Instant::now());
                    }
                    let waited = Duration::from_millis(config.ads_play_timeout_ms);
                    if self
                        .ads_condition_since
                        .is_some_and(|since| since.elapsed() >= waited)
                    {
                        if config.ads_mode != "inframe"
                            && self.ads.show(ui, &config.ads_playlist, config.ads_sound)
                        {
                            return;
                        }
                    } else {
                        self.ads.pause(ctx);
                    }
                } else {
                    // Kondisi hilang sebelum timeout: batalkan jeda dan video.
                    self.ads_condition_since = None;
                    self.ads.pause(ctx);
                }
                canvas::draw(self, ui.painter(), ctx, screen);
                if config.ads_mode.eq_ignore_ascii_case("inframe")
                    && config.ads_enabled
                    && self.direction() == GateDirection::In
                {
                    let scale = (screen.width() / crate::defs::DESIGN_W)
                        .min(screen.height() / crate::defs::DESIGN_H);
                    let origin = screen.center()
                        - Vec2::new(crate::defs::DESIGN_W, crate::defs::DESIGN_H) * (scale * 0.5);
                    let panel = egui::Rect::from_min_size(
                        egui::pos2(origin.x + 561.0 * scale, origin.y + 151.0 * scale),
                        Vec2::new(794.0 * scale, 358.0 * scale),
                    );
                    let _ = self.ads.show_inframe(
                        ui,
                        &config.ads_playlist,
                        config.ads_sound,
                        panel,
                    );
                }

                let pointer = ui.input(|input| input.pointer.interact_pos());
                let pressed =
                    ui.input(|input| input.pointer.button_pressed(PointerButton::Primary));
                if pressed && !modal_open {
                    if let Some(position) = pointer {
                        let action = self
                            .hits
                            .iter()
                            .rev()
                            .find(|(rect, _)| rect.contains(position))
                            .map(|(_, action)| *action);
                        if let Some(action) = action {
                            self.on_hit(action);
                        }
                    }
                }
            });
        if self.settings.show_settings {
            self.settings_modal(ctx);
        } else if self.settings.show_panel {
            self.device_modal(ctx);
        } else if self.settings.show_activity {
            panels::activity_modal(self, ctx);
        }
    }
}

impl App {
    /// Pintasan teknisi: F2 pengaturan, F3 status/simulasi, Esc tutup.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        let (f2, f3, f11, escape, command_comma) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::F2),
                input.key_pressed(egui::Key::F3),
                input.key_pressed(egui::Key::F11),
                input.key_pressed(egui::Key::Escape),
                input.modifiers.command && input.key_pressed(egui::Key::Comma),
            )
        });
        if f2 || command_comma {
            self.config_draft = self.controller.config.clone();
            self.settings.show_settings = !self.settings.show_settings;
            self.settings.show_panel = false;
            if self.settings.show_settings {
                self.settings_scroll_top = true;
            }
        }
        if f3 {
            self.settings.show_panel = !self.settings.show_panel;
            self.settings.show_settings = false;
            self.settings.show_activity = false;
        }
        if f11 {
            self.settings.show_activity = !self.settings.show_activity;
            self.settings.show_panel = false;
            self.settings.show_settings = false;
        }
        if escape {
            if self.settings.show_settings {
                self.config_draft = self.controller.config.clone();
            }
            self.settings.show_settings = false;
            self.settings.show_panel = false;
            self.settings.show_activity = false;
            self.settings.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
    }

    fn settings_modal(&mut self, ctx: &egui::Context) {
        self.show_modal(ctx, "modal-pengaturan", Vec2::new(520.0, 0.0), |app, ui| {
            panels::settings_modal(app, ui);
        });
    }

    fn device_modal(&mut self, ctx: &egui::Context) {
        self.show_modal(ctx, "modal-status", Vec2::new(420.0, 0.0), |app, ui| {
            if app.mode == Mode::Operational {
                panels::devices_modal(app, ui);
            } else {
                panels::simulation_modal(app, ui);
            }
        });
    }

    /// Tampilkan isi modal di atas kanvas tanpa mengubah tata letak desain.
    fn show_modal(
        &mut self,
        ctx: &egui::Context,
        id: &str,
        size: Vec2,
        content: impl FnOnce(&mut App, &mut egui::Ui),
    ) {
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::new(format!("{id}-latar")))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let rect = Rect::from_min_size(screen.min, screen.size());
                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(160));
                ui.allocate_rect(rect, egui::Sense::click());
            });
        egui::Area::new(egui::Id::new(id))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_size(size)
            .constrain(false)
            .show(ctx, |ui| {
                let frame = modal_frame(self.palette);
                frame.show(ui, |ui| {
                    ui.set_width(size.x);
                    if size.y > 0.0 {
                        ui.set_height(size.y);
                    }
                    content(self, ui);
                });
            });
    }
}

fn modal_frame(palette: Palette) -> egui::Frame {
    egui::Frame::NONE
        .fill(palette.camera_bg)
        .stroke(egui::Stroke::new(1.0, palette.divider))
        .corner_radius(16.0)
        .inner_margin(18.0)
}

/// Jalankan aplikasi desktop.
pub fn run() -> eframe::Result {
    setup_logging();
    let options = Options::parse(std::env::args());
    if options.list_ports {
        print_ports();
        std::process::exit(0);
    }
    if let Some(port) = options.monitor_port.clone() {
        monitor(&port, options.monitor_baud, options.monitor_send.as_deref());
    }
    let (config_file, warning) = ConfigFile::load_or_default(&options.config_path);
    let (config_file, recorder) = prepare_state(config_file, &options);
    let mode = if options.simulator {
        Mode::Simulator
    } else {
        Mode::Operational
    };
    let settings = UiSettings {
        show_panel: false,
        show_activity: false,
        show_settings: options.open_settings,
        settings_tab: 0,
        fullscreen: options.fullscreen,
    };
    let bridge = if mode == Mode::Operational {
        Some(Arc::new(Bridge::default()))
    } else {
        None
    };
    let mut app = App::new(
        config_file,
        mode,
        settings,
        bridge.clone(),
        Tariff::default(),
        DeviceHealth::default(),
    )
    .config_warning(warning);
    if app.settings.show_settings {
        app.config_draft = app.controller.config.clone();
        app.settings_scroll_top = true;
    }
    if let Some(recorder) = recorder {
        app.controller = std::mem::replace(
            &mut app.controller,
            Controller::new(
                TerminalConfig::default(),
                Mode::Simulator,
                Tariff::default(),
            ),
        )
        .with_recorder(recorder);
    }
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 800.0])
            .with_min_inner_size([1100.0, 620.0])
            .with_title(APP_TITLE)
            .with_fullscreen(options.fullscreen),
        ..Default::default()
    };
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(bridge) = bridge.clone() {
        app.runtime_state = recorder_path(&options);
        app.runtime_stop = Some(crate::runtime::spawn(
            &app.config_draft,
            bridge,
            app.runtime_state.clone(),
        ));
    }
    eframe::run_native(
        APP_TITLE,
        native,
        Box::new(move |cc| {
            fonts::install(&cc.egui_ctx);
            app.images = Images::default();
            Ok(Box::new(app))
        }),
    )
}

fn recorder_path(options: &Options) -> Option<PathBuf> {
    match &options.state_path {
        Some(path) => Some(path.join("sesi-parkir.sqlite")),
        None => None,
    }
}

fn prepare_state(
    config_file: ConfigFile,
    options: &Options,
) -> (ConfigFile, Option<crate::ledger::Recorder>) {
    let Some(path) = recorder_path(options) else {
        return (config_file, None);
    };
    match crate::ledger::Recorder::open(Some(&path)) {
        Ok(recorder) => (config_file, Some(recorder)),
        Err(error) => {
            tracing::warn!("{error}");
            (config_file, None)
        }
    }
}

fn setup_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_env("PARKIR_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

/// Opsi baris perintah.
#[derive(Clone, Debug)]
pub struct Options {
    pub config_path: PathBuf,
    pub state_path: Option<PathBuf>,
    pub simulator: bool,
    pub fullscreen: bool,
    /// `--ports`: tampilkan port serial lalu keluar.
    pub list_ports: bool,
    /// `--monitor PORT`: tampilkan data mentah dari port serial.
    pub monitor_port: Option<String>,
    pub monitor_baud: u32,
    /// Perintah yang dikirim sekali saat `--monitor` dibuka.
    pub monitor_send: Option<String>,
    /// `--settings`: buka modal pengaturan saat aplikasi mulai.
    pub open_settings: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            config_path: PathBuf::from("konfig-gate.json"),
            state_path: None,
            simulator: std::env::var("PARKIR_SIMULATOR")
                .map(|value| value == "1")
                .unwrap_or(false),
            fullscreen: true,
            list_ports: false,
            monitor_port: None,
            monitor_baud: 38_400,
            monitor_send: None,
            open_settings: false,
        }
    }
}

impl Options {
    pub fn parse(args: impl Iterator<Item = String>) -> Self {
        let mut options = Self::default();
        let mut args = args.skip(1);
        while let Some(argument) = args.next() {
            match argument.as_str() {
                "--simulator" | "--sim" => options.simulator = true,
                "--operational" | "--live" => options.simulator = false,
                "--fullscreen" | "-f" => options.fullscreen = true,
                "--settings" => options.open_settings = true,
                "--ports" => options.list_ports = true,
                "--monitor" => {
                    if let Some(port) = args.next() {
                        options.monitor_port = Some(port);
                    }
                }
                "--baud" => {
                    if let Some(value) = args.next() {
                        if let Ok(baud) = value.parse() {
                            options.monitor_baud = baud;
                        }
                    }
                }
                "--send" => {
                    options.monitor_send = args.next();
                }
                other if other.starts_with("--monitor=") => {
                    options.monitor_port = Some(other.trim_start_matches("--monitor=").to_string());
                }
                other if other.starts_with("--baud=") => {
                    if let Ok(baud) = other.trim_start_matches("--baud=").parse() {
                        options.monitor_baud = baud;
                    }
                }
                other if other.starts_with("--send=") => {
                    options.monitor_send = Some(other.trim_start_matches("--send=").to_string());
                }
                "--config" => {
                    if let Some(path) = args.next() {
                        options.config_path = path.into();
                    }
                }
                "--state" => {
                    if let Some(path) = args.next() {
                        options.state_path = Some(path.into());
                    }
                }
                other if other.starts_with("--config=") => {
                    options.config_path = other.trim_start_matches("--config=").into();
                }
                other if other.starts_with("--state=") => {
                    options.state_path = Some(other.trim_start_matches("--state=").into());
                }
                "--help" | "-h" => {
                    println!(
                        "{APP_TITLE}\n\nPemakaian: parkir-kampung-laut [--simulator | --operational] [--config PATH] [--state DIR] [--fullscreen] [--settings]\n           parkir-kampung-laut --ports [--baud N]\n           parkir-kampung-laut --monitor PORT [--baud N] [--send PERINTAH]\n\n  --simulator    server parkir lokal; tanpa perangkat\n  --operational  layanan prepaid dan perangkat di lokasi (bawaan)\n  --config       berkas konfigurasi (bawaan: konfig-gate.json)\n  --state        folder data simulasi (opsional SQLite)\n  --fullscreen   mulai dalam layar penuh\n  --settings     buka pengaturan terminal saat mulai\n  --ports        daftar port serial yang tersedia, lalu keluar\n  --monitor      dengarkan data mentah dari PORT serial\n  --baud         baud untuk --monitor (bawaan 38400)\n  --send         kirim satu perintah saat --monitor dibuka (mis. \"*STATUS#\")"
                    );
                    std::process::exit(0);
                }
                _ => {}
            }
        }
        options
    }
}

/// Cetak port serial yang tersedia.
fn print_ports() {
    match crate::driver::serial::list_ports() {
        Ok(ports) if ports.is_empty() => println!("Tidak ada port serial terdeteksi."),
        Ok(ports) => {
            for port in ports {
                let manufacturer = port.manufacturer.unwrap_or_else(|| "-".to_string());
                println!("{}  {}  {}", port.path, port.port_type, manufacturer);
            }
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

/// Dengarkan port serial dan cetak potongan data sebagai hex dan teks.
fn monitor(port: &str, baud: u32, send: Option<&str>) -> ! {
    use std::io::{Read, Write};

    let mut device = match serialport::new(port, baud)
        .timeout(std::time::Duration::from_millis(300))
        .open()
    {
        Ok(device) => device,
        Err(error) => {
            eprintln!("{port} tidak bisa dibuka pada {baud} baud: {error}");
            std::process::exit(1);
        }
    };
    if let Some(command) = send {
        if let Err(error) = device.write_all(command.as_bytes()) {
            eprintln!("perintah tidak bisa dikirim: {error}");
            std::process::exit(1);
        }
        println!("Dikirim: {command}");
    }
    println!("Mendengarkan {port} pada {baud} baud. Tekan Ctrl+C untuk berhenti.");
    let mut buffer = [0u8; 256];
    loop {
        match device.read(&mut buffer) {
            Ok(0) => {}
            Ok(count) => {
                let bytes = &buffer[..count];
                let hex: Vec<String> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
                let text = String::from_utf8_lossy(bytes);
                println!("{} | {}", hex.join(" "), text.escape_debug());
            }
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(error) => {
                eprintln!("port terputus: {error}");
                std::process::exit(1);
            }
        }
    }
}

/// Warna status koneksi untuk panel.
pub fn status_color(ok: bool) -> Color32 {
    if ok {
        crate::defs::c("#66E6CA")
    } else {
        crate::defs::c("#FFAAA4")
    }
}
