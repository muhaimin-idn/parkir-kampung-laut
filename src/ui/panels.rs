//! Panel di luar kanvas desain: pratinjau simulasi dan pengaturan terminal.

use eframe::egui::{self, RichText};

use crate::config::ControllerKind;
use crate::controller::core::{format_card, rupiah, unix_now, View};

use super::App;

pub fn activity_modal(app: &mut App, ctx: &egui::Context) {
    egui::Window::new("LOG ACTIVITY")
        .collapsible(false)
        .resizable(true)
        .default_size([900.0, 600.0])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Log Activity");
                if ui.button("Bersihkan").clicked() {
                    app.activity_log.clear();
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &app.activity_log {
                        ui.monospace(line);
                    }
                });
        });
}

/// Isi modal status perangkat (mode operasional).
pub fn devices_modal(app: &mut App, ui: &mut egui::Ui) {
    modal_header(app, ui, "STATUS PERANGKAT", false);
    devices(app, ui);
    ui.separator();
    diagnostics(app, ui);
}

/// Isi modal simulasi (mode simulator).
pub fn simulation_modal(app: &mut App, ui: &mut egui::Ui) {
    modal_header(app, ui, "SIMULASI", false);
    simulator(app, ui);
    ui.separator();
    diagnostics(app, ui);
}

/// Judul modal dengan tombol tutup dan jalan ke pengaturan.
fn modal_header(app: &mut App, ui: &mut egui::Ui, title: &str, settings_open: bool) {
    let palette = app.palette;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .size(13.0)
                .strong()
                .color(palette.accent_bright),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Tutup").clicked() {
                if app.settings.show_settings {
                    app.config_draft = app.controller.config.clone();
                }
                app.settings.show_panel = false;
                app.settings.show_settings = false;
            }
            if !settings_open && ui.button("Pengaturan").clicked() {
                app.config_draft = app.controller.config.clone();
                app.settings.show_panel = false;
                app.settings.show_settings = true;
                app.settings_scroll_top = true;
            }
        });
    });
    ui.separator();
    // Pesan status modal tampil di halaman modal, bukan toast mengambang.
    let notice = app
        .notices
        .current()
        .map(|(text, kind)| (text.to_string(), kind));
    if let Some((text, kind)) = notice {
        let color = match kind {
            super::notice::Kind::Info => palette.text_muted,
            super::notice::Kind::Warning => palette.warning_text,
            super::notice::Kind::Error => palette.danger_text,
        };
        ui.label(RichText::new(text).size(11.0).color(color));
        ui.separator();
    }
}

/// Panel mode operasional: kondisi perangkat dan tombol sambung ulang.
fn devices(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    status_row(ui, "Pengendali palang", app.health.gate_ok);
    status_row(ui, "Pembaca kartu", app.health.reader_ok);
    status_row(ui, "Printer", app.health.printer_ok);
    status_row(ui, "Jaringan", app.health.network_ok);
    let loop_on = app
        .bridge
        .as_ref()
        .map(|bridge| bridge.detected_vehicle.lock().unwrap().is_some())
        .unwrap_or(false);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if loop_on { "●" } else { "○" })
                .size(12.0)
                .color(if loop_on {
                    crate::defs::c("#4CAF50")
                } else {
                    crate::defs::c("#9EB1C4")
                }),
        );
        ui.label(
            RichText::new("Sensor loop")
                .size(11.0)
                .color(ui.visuals().text_color()),
        );
        ui.label(
            RichText::new(if loop_on { "terdeteksi" } else { "kosong" })
                .size(10.0)
                .color(if loop_on {
                    crate::defs::c("#4CAF50")
                } else {
                    crate::defs::c("#9EB1C4")
                }),
        );
    });
    let gate_open = app
        .bridge
        .as_ref()
        .map(|bridge| *bridge.gate_is_open.lock().unwrap())
        .unwrap_or(false);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if gate_open { "▲" } else { "▼" })
                .size(12.0)
                .color(if gate_open {
                    crate::defs::c("#FFC107")
                } else {
                    crate::defs::c("#9EB1C4")
                }),
        );
        ui.label(
            RichText::new("Palang")
                .size(11.0)
                .color(ui.visuals().text_color()),
        );
        ui.label(
            RichText::new(if gate_open { "terbuka" } else { "tertutup" })
                .size(10.0)
                .color(if gate_open {
                    crate::defs::c("#FFC107")
                } else {
                    crate::defs::c("#9EB1C4")
                }),
        );
    });
    if let Some(detail) = &app.health.detail {
        ui.label(RichText::new(detail).size(11.0).color(palette.danger_text));
    }
    ui.separator();
    let config = &app.controller.config;
    let controller = match config.controller {
        ControllerKind::Ureka => {
            format!("Ureka serial · {}", port_label(&config.ureka_serial_port))
        }
        ControllerKind::Lan => format!("LAN · {}", config.controller_ip),
    };
    let reader = match config.reader_kind {
        crate::config::ReaderKind::Pcsc => {
            if config.reader_pcsc_name.is_empty() {
                "PC/SC · ACS".to_string()
            } else {
                format!("PC/SC · {}", config.reader_pcsc_name)
            }
        }
        crate::config::ReaderKind::Serial => {
            if config.reader_port.trim().is_empty() {
                format!("otomatis · {}", config.reader_manufacturer)
            } else {
                format!("{} · {} baud", config.reader_port, config.reader_baud_rate)
            }
        }
    };
    for (label, value) in [
        ("Pengendali", controller),
        ("Pembaca", reader),
    ] {
        ui.label(RichText::new(label).size(10.0).color(palette.text_muted));
        ui.label(RichText::new(value).size(11.0).color(palette.text_dim));
    }
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button("Sambung ulang").clicked() {
            app.restart_runtime();
            app.notices.info("Menyambungkan ulang perangkat");
        }
        if ui.button("Pindai port").clicked() {
            match crate::driver::serial::list_ports() {
                Ok(ports) => {
                    app.serial_ports = ports.into_iter().map(|port| port.path).collect();
                    if app.serial_ports.is_empty() {
                        app.notices.warn("Tidak ada port serial terdeteksi");
                    } else {
                        app.notices
                            .info(format!("Port: {}", app.serial_ports.join(", ")));
                    }
                }
                Err(error) => app.notices.error(error),
            }
        }
    });
    ui.label(
        RichText::new("Sambungan dicoba ulang setiap 3 detik. Port diubah di Pengaturan.")
            .size(10.0)
            .color(palette.text_muted),
    );
}

fn status_row(ui: &mut egui::Ui, label: &str, ok: bool) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if ok { "●" } else { "○" })
                .size(12.0)
                .color(super::status_color(ok)),
        );
        ui.label(
            RichText::new(label)
                .size(11.0)
                .color(ui.visuals().text_color()),
        );
        ui.label(
            RichText::new(if ok { "siap" } else { "terputus" })
                .size(10.0)
                .color(super::status_color(ok)),
        );
    });
}

fn port_label(port: &str) -> String {
    if port.trim().is_empty() {
        "port belum diatur".to_string()
    } else {
        port.to_string()
    }
}

/// Panel mode simulasi: kendali lajur dan transaksi uji.
fn simulator(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let mut presence = app.sim.presence;
    if ui.checkbox(&mut presence, "Kendaraan di sensor").changed() {
        app.sim_presence(presence);
    }
    let mut ready = app.sim.gate_ready;
    if ui.checkbox(&mut ready, "Gerbang siap").changed() {
        app.sim_gate_ready(ready);
    }
    ui.horizontal(|ui| {
        for (index, label) in [(0u8, "Motor"), (1, "Mobil"), (2, "Bus")] {
            if ui
                .selectable_label(app.sim.vehicle == index, label)
                .clicked()
            {
                app.sim_vehicle(index);
            }
        }
    });
    ui.label(
        RichText::new(format!("Produk aktif: {}", app.controller.product()))
            .size(11.0)
            .color(palette.text_dim),
    );
    ui.separator();

    ui.label(
        RichText::new("KARTU")
            .size(11.0)
            .strong()
            .color(palette.text_muted),
    );
    ui.add(
        egui::TextEdit::singleline(&mut app.sim.card_input)
            .hint_text("014088216395")
            .desired_width(f32::INFINITY),
    );
    ui.horizontal(|ui| {
        if ui.button("Tempel kartu").clicked() {
            app.sim_card(false);
        }
        if ui.button("Kartu diblokir").clicked() {
            app.sim_card(true);
        }
    });
    ui.separator();

    ui.label(
        RichText::new("TRANSAKSI KELUAR")
            .size(11.0)
            .strong()
            .color(palette.text_muted),
    );
    ui.horizontal(|ui| {
        if ui.button("Tagihan").clicked() {
            app.sim_bill();
        }
        if ui.button("Setujui").clicked() {
            app.sim_exit(true);
        }
        if ui.button("Tolak").clicked() {
            app.sim_exit(false);
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Batas waktu").clicked() {
            app.apply(crate::controller::core::Event::ApprovalTimedOut);
        }
        if ui.button("Reset").clicked() {
            app.apply(crate::controller::core::Event::Reset);
        }
    });
}

fn diagnostics(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    ui.label(
        RichText::new("DIAGNOSA")
            .size(11.0)
            .strong()
            .color(palette.text_muted),
    );
    let screen = match &app.controller.view {
        View::Idle => "sambutan",
        View::Checking { .. } => "memeriksa",
        View::Success { .. } => "berhasil",
        View::Failure { .. } => "gagal",
        View::Bill { .. } => "tagihan",
        View::Paying { .. } => "pembayaran",
        View::Paid(_) => "selesai",
        View::Printing(_) => "mencetak",
    };
    ui.label(
        RichText::new(format!("Layar: {screen} · Mode: {:?}", app.mode))
            .size(11.0)
            .color(palette.text_dim),
    );
    if let Some(cue) = app.controller.last_cue {
        ui.label(
            RichText::new(format!("Suara: {}", cue.caption()))
                .size(11.0)
                .color(palette.text_dim),
        );
    }
    ui.label(
        RichText::new(format!(
            "Palang {} · Pembaca {} · Printer {}",
            ok(app.health.gate_ok),
            ok(app.health.reader_ok),
            ok(app.health.printer_ok)
        ))
        .size(11.0)
        .color(palette.text_dim),
    );
    if let Some(detail) = &app.health.detail {
        ui.label(RichText::new(detail).size(11.0).color(palette.danger_text));
    }
    ui.label(
        RichText::new(format!(
            "Sesi lokal: {} terbuka dari {} sesi",
            app.controller.simulator().open_count(),
            app.controller.simulator().total_count()
        ))
        .size(11.0)
        .color(palette.text_dim),
    );
    if let Some(receipt) = app.controller.last_receipt.clone() {
        ui.label(
            RichText::new(format!(
                "Struk tersimpan: {} · {} · kartu {}",
                rupiah(receipt.total),
                receipt
                    .doc_no
                    .map(|doc| format!("{doc:06}"))
                    .unwrap_or_else(|| "-".into()),
                format_card(receipt.card_number.as_deref())
            ))
            .size(11.0)
            .color(palette.text_dim),
        );
    }
    if ui.button("Simpan CSV sesi").clicked() {
        save_csv(app);
    }
    ui.label(
        RichText::new(format!("Huruf: {}", crate::ui::fonts::family_name()))
            .size(11.0)
            .color(palette.text_dim),
    );
}

fn ok(value: bool) -> &'static str {
    if value {
        "siap"
    } else {
        "tidak"
    }
}

fn save_csv(app: &mut App) {
    let dir = std::env::temp_dir().join("parkir-kampung-laut");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("sesi-{}.csv", unix_now()));
    let mut text = String::from("id,kode,produk,kendaraan,masuk,tarif\n");
    match app.controller.simulator().all_sessions() {
        Ok(sessions) => {
            for session in sessions {
                text.push_str(&format!(
                    "{},\"{}\",{},{},{},{}\n",
                    session.id,
                    session.code.replace('"', "\"\""),
                    session.product_code,
                    session.product_name,
                    session.check_in_unix,
                    session.tariff
                ));
            }
            if let Err(error) = std::fs::write(&path, text) {
                app.notices.error(format!("CSV gagal ditulis: {error}"));
            } else {
                app.notices
                    .info(format!("CSV tersimpan: {}", path.display()));
            }
        }
        Err(error) => app.notices.error(error),
    }
}

/// Isi modal pengaturan terminal, dipisah menjadi tab agar tidak panjang.
pub fn settings_modal(app: &mut App, ui: &mut egui::Ui) {
    modal_header(app, ui, "PENGATURAN TERMINAL", true);
    ui.horizontal(|ui| {
        for (index, label) in ["Transaksi", "Perangkat", "Printer", "Kebijakan", "Iklan Video"]
            .iter()
            .enumerate()
        {
            let selected = app.settings.settings_tab == index as u8;
            if ui.selectable_label(selected, *label).clicked() {
                app.settings.settings_tab = index as u8;
            }
        }
    });
    ui.separator();
    let palette = app.palette;
    match app.settings.settings_tab {
        1 => settings_devices(app, ui),
        2 => settings_printer(app, ui),
        3 => settings_policy(app, ui, palette),
        4 => settings_ads(app, ui),
        _ => settings_transaction(app, ui),
    }
    ui.separator();
    if ui.button("Simpan konfigurasi").clicked() {
        app.save_config();
    }
}

fn settings_printer(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let draft = &mut app.config_draft;

    ui.checkbox(&mut draft.print_after, "Cetak struk otomatis setelah transaksi");
    ui.separator();
    ui.label(
        RichText::new("PRINTER CUPS")
            .size(11.0)
            .strong()
            .color(palette.text_muted),
    );

    if ui.button("Refresh daftar printer").clicked() {
        match std::process::Command::new("lpstat").arg("-p").output() {
            Ok(output) if output.status.success() => {
                app.printers = String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .filter_map(|line| line.strip_prefix("printer "))
                    .filter_map(|line| line.split_whitespace().next())
                    .map(str::to_string)
                    .collect();
                if app.printers.is_empty() {
                    app.notices.warn("Tidak ada printer CUPS ditemukan");
                } else {
                    app.notices.info(format!("{} printer ditemukan", app.printers.len()));
                }
            }
            Ok(output) => app.notices.error(format!(
                "Gagal membaca printer: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )),
            Err(error) => app.notices.error(format!("lpstat tidak tersedia: {error}")),
        }
    }
    if app.printers.is_empty() {
        ui.label(RichText::new("Daftar printer belum dimuat.").color(palette.warning_text));
    } else {
        egui::ComboBox::from_label("Printer struk")
            .selected_text(if draft.printer_name.is_empty() {
                "Pilih printer"
            } else {
                &draft.printer_name
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut draft.printer_name, String::new(), "Tanpa printer");
                for printer in &app.printers {
                    ui.selectable_value(&mut draft.printer_name, printer.clone(), printer);
                }
            });
    }
    ui.label(if draft.printer_name.is_empty() {
        "Status: menggunakan printer default CUPS"
    } else {
        "Status: printer dipilih"
    });
}

fn settings_ads(app: &mut App, ui: &mut egui::Ui) {
    let config = &mut app.config_draft;
    ui.label("Mode tampilan iklan");
    ui.horizontal(|ui| {
        ui.radio_value(&mut config.ads_mode, "fullscreen".to_string(), "Full screen");
        ui.radio_value(&mut config.ads_mode, "inframe".to_string(), "In-frame");
    });
    let ads_label = if config.ads_mode == "inframe" {
        "Tampilkan iklan di dalam card"
    } else {
        "Tampilkan video full screen saat lajur kosong"
    };
    ui.checkbox(&mut config.ads_enabled, ads_label);
    ui.checkbox(&mut config.ads_sound, "Aktifkan suara iklan");
    ui.checkbox(
        &mut config.ads_when_gate_open,
        "Putar iklan saat palang terbuka atau kendaraan tidak terdeteksi",
    );
    ui.horizontal(|ui| {
        ui.label("Jeda sebelum iklan diputar (detik)");
        let mut seconds = (config.ads_play_timeout_ms / 1_000).min(60);
        if ui
            .add(egui::DragValue::new(&mut seconds).range(0..=60))
            .changed()
        {
            config.ads_play_timeout_ms = seconds * 1_000;
        }
    });
    if ui.button("Tambah file MP4…").clicked() {
        if let Some(files) = tinyfiledialogs::open_file_dialog_multi(
            "Pilih video promosi",
            "",
            Some((&["*.mp4", "*.MP4"], "Video MP4")),
        ) {
            config.ads_playlist.extend(files);
        }
    }
    ui.label("Playlist diputar dari atas ke bawah, lalu diulang.");
    ui.separator();
    ui.label("Logo kanan atas");
    if ui.button("Upload logo…").clicked() {
        if let Some(path) = tinyfiledialogs::open_file_dialog(
            "Pilih logo",
            "",
            Some((&["*.png", "*.jpg", "*.jpeg", "*.webp"], "Gambar")),
        ) {
            config.logo_path = path;
        }
    }
    if !config.logo_path.is_empty() {
        ui.label(std::path::Path::new(&config.logo_path)
            .file_name().and_then(|n| n.to_str()).unwrap_or(&config.logo_path));
    }
    egui::ScrollArea::vertical()
        .max_height(240.0)
        .show(ui, |ui| {
            let count = config.ads_playlist.len();
            for index in 0..count {
                let path = &config.ads_playlist[index];
                let name = std::path::Path::new(path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(path);
                let action = ui
                    .horizontal(|ui| {
                        if ui
                            .add_enabled(index > 0, egui::Button::new("Naik"))
                            .clicked()
                        {
                            return Some(1);
                        }
                        if ui
                            .add_enabled(index + 1 < count, egui::Button::new("Turun"))
                            .clicked()
                        {
                            return Some(2);
                        }
                        if ui.button("Hapus").clicked() {
                            return Some(3);
                        }
                        ui.add(egui::Label::new(format!("{}. {name}", index + 1)).truncate())
                            .on_hover_text(path);
                        None
                    })
                    .inner;
                match action {
                    Some(1) => config.ads_playlist.swap(index, index - 1),
                    Some(2) => config.ads_playlist.swap(index, index + 1),
                    Some(3) => {
                        config.ads_playlist.remove(index);
                    }
                    _ => continue,
                }
                break;
            }
        });
}

fn settings_transaction(app: &mut App, ui: &mut egui::Ui) {
    let draft = &mut app.config_draft;
    field(ui, "Nama lokasi", &mut draft.location_name);
    field(ui, "Nama gerbang", &mut draft.gate_name);
    ui.horizontal(|ui| {
        ui.checkbox(&mut draft.is_gate_out, "Gerbang keluar");
        ui.label("Terminal");
        ui.add(egui::TextEdit::singleline(&mut draft.terminal_id).desired_width(80.0));
    });
    field(ui, "Produk bawaan (sepeda motor)", &mut draft.product_id);
    field(
        ui,
        "Server parkir lokal (opsional)",
        &mut draft.parking_backend_url,
    );
}

fn settings_devices(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let draft = &mut app.config_draft;
    ui.label("Kamera masuk · URL RTSP");
    ui.add(
        egui::TextEdit::singleline(&mut draft.camera_in_rtsp)
            .hint_text("rtsp://alamat-kamera:554/stream")
            .desired_width(f32::INFINITY),
    );
    ui.label("Kamera keluar · URL RTSP");
    ui.add(
        egui::TextEdit::singleline(&mut draft.camera_out_rtsp)
            .hint_text("rtsp://alamat-kamera:554/stream")
            .desired_width(f32::INFINITY),
    );
    ui.separator();
    ui.label(
        RichText::new("PENGENDALI")
            .size(11.0)
            .strong()
            .color(palette.text_muted),
    );
    ui.horizontal(|ui| {
        ui.selectable_value(&mut draft.controller, ControllerKind::Lan, "LAN");
        ui.selectable_value(&mut draft.controller, ControllerKind::Ureka, "Ureka serial");
    });
    field(ui, "Alamat pengendali LAN", &mut draft.controller_ip);
    port_field(
        ui,
        "Port serial Ureka",
        &mut draft.ureka_serial_port,
        &app.serial_ports,
    );
    ui.horizontal(|ui| {
        ui.checkbox(&mut draft.is_multi_loop, "Multi loop");
        ui.checkbox(&mut draft.is_ureka_turnstile_left, "Pintu kiri");
        ui.label("Baud");
        ui.add(egui::DragValue::new(&mut draft.ureka_baud_rate).range(1200..=115_200));
    });
    ui.separator();
    ui.label(
        RichText::new("PEMBACA KARTU")
            .size(11.0)
            .strong()
            .color(palette.text_muted),
    );
    if draft.is_gate_out {
        draft.reader_kind = crate::config::ReaderKind::Serial;
        ui.label("Gate Out hanya menggunakan Serial · QProx");
    } else {
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut draft.reader_kind,
                crate::config::ReaderKind::Pcsc,
                "PC/SC · ACS",
            );
            ui.selectable_value(
                &mut draft.reader_kind,
                crate::config::ReaderKind::Serial,
                "Serial · QProx",
            );
        });
    }
    if matches!(draft.reader_kind, crate::config::ReaderKind::Pcsc) {
        // Dropdown hardware PC/SC yang terpasang.
        if app.pcsc_readers.is_empty() {
            match crate::driver::pcsc::list_readers() {
                Ok(readers) => app.pcsc_readers = readers,
                Err(_) => {}
            }
        }
        ui.horizontal(|ui| {
            ui.label("Pembaca PC/SC");
            egui::ComboBox::from_id_salt("pcsc_reader")
                .selected_text(if draft.reader_pcsc_name.is_empty() {
                    app.pcsc_readers
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "—".into())
                } else {
                    draft.reader_pcsc_name.clone()
                })
                .show_ui(ui, |ui| {
                    for name in &app.pcsc_readers {
                        ui.selectable_value(&mut draft.reader_pcsc_name, name.clone(), name);
                    }
                });
            if ui.button("Pindai").clicked() {
                match crate::driver::pcsc::list_readers() {
                    Ok(readers) => {
                        app.pcsc_readers = readers;
                        if app.pcsc_readers.len() == 1 && draft.reader_pcsc_name.is_empty() {
                            draft.reader_pcsc_name = app.pcsc_readers[0].clone();
                        }
                        if app.pcsc_readers.is_empty() {
                            app.notices.warn("Tidak ada pembaca PC/SC terdeteksi");
                        } else {
                            app.notices.info(format!(
                                "{} pembaca PC/SC ditemukan",
                                app.pcsc_readers.len()
                            ));
                        }
                    }
                    Err(error) => app.notices.error(error),
                }
            }
        });
        if draft.reader_pcsc_name.is_empty() {
            if let Some(first) = app.pcsc_readers.first() {
                draft.reader_pcsc_name = first.clone();
            }
        }
        ui.label(
            RichText::new("UID kartu dibaca lewat layanan PC/SC; port serial tidak dipakai.")
                .size(10.0)
                .color(palette.text_muted),
        );
    } else {
        // Provider device serial.
        ui.horizontal(|ui| {
            ui.label("Provider");
            egui::ComboBox::from_id_salt("serial_provider")
                .selected_text(match draft.reader_manufacturer.as_str() {
                    "aino" => "Aino",
                    "sti" => "STI",
                    _ => "QProx (MKP)",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut draft.reader_manufacturer,
                        "qprox".to_string(),
                        "QProx (MKP)",
                    );
                    ui.selectable_value(&mut draft.reader_manufacturer, "aino".to_string(), "Aino");
                    ui.selectable_value(&mut draft.reader_manufacturer, "sti".to_string(), "STI");
                });
        });
        port_field(
            ui,
            "Port pembaca standar",
            &mut draft.reader_port,
            &app.serial_ports,
        );
        ui.horizontal(|ui| {
            ui.label("Baud pembaca");
            ui.add(egui::DragValue::new(&mut draft.reader_baud_rate).range(1200..=115_200));
            if ui.button("Pindai port serial").clicked() {
                match crate::driver::serial::list_ports() {
                    Ok(ports) => {
                        app.serial_ports = ports.into_iter().map(|port| port.path).collect();
                        if app.serial_ports.is_empty() {
                            app.notices.warn("Tidak ada port serial terdeteksi");
                        } else {
                            app.notices
                                .info(format!("{} port ditemukan", app.serial_ports.len()));
                        }
                    }
                    Err(error) => app.notices.error(error),
                }
            }
        });
        ui.label(
            RichText::new("Kosongkan port pembaca untuk mencari otomatis dari nama pabrikan.")
                .size(10.0)
                .color(palette.text_muted),
        );
    }
    ui.separator();
    ui.label(
        RichText::new("INFO JARINGAN & PERANGKAT")
            .size(11.0)
            .strong()
            .color(palette.text_muted),
    );
    for (label, value) in [
        ("IP jaringan", crate::system::network_ip()),
        ("Hardware ID", crate::system::hardware_id()),
    ] {
        ui.label(RichText::new(label).size(10.0).color(palette.text_muted));
        ui.label(RichText::new(value).size(11.0).color(palette.text_dim));
    }
}

fn settings_policy(app: &mut App, ui: &mut egui::Ui, palette: crate::defs::Palette) {
    let draft = &mut app.config_draft;
    ui.checkbox(&mut draft.print_after, "Cetak otomatis setelah transaksi");
    ui.checkbox(&mut draft.qris_enabled, "Tampilkan QRIS");
    ui.horizontal(|ui| {
        ui.checkbox(&mut draft.is_one_way_reader, "Pembaca satu arah");
        ui.checkbox(&mut draft.is_single_gate, "Gerbang tunggal");
    });
    ui.checkbox(&mut draft.is_parkir_trailer, "Lajur trailer");
    ui.horizontal(|ui| {
        ui.label("Masa berlaku QRIS (detik)");
        ui.add(egui::DragValue::new(&mut draft.qris_expiry_seconds).range(30..=3600));
    });
    ui.horizontal(|ui| {
        ui.label("Jeda ulang setelah gagal (ms)");
        ui.add(egui::DragValue::new(&mut draft.retry_after_error_ms).range(500..=30_000));
    });
    ui.separator();
    ui.label(
        RichText::new("Kunci lain di konfig-gate.json (auth, token) dipertahankan.")
            .size(10.0)
            .color(palette.text_dim),
    );
}

/// Kolom port dengan pilihan dari hasil pemindaian.
fn port_field(ui: &mut egui::Ui, label: &str, value: &mut String, ports: &[String]) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::TextEdit::singleline(value).desired_width(170.0));
        if !ports.is_empty() {
            egui::ComboBox::from_id_salt(label)
                .selected_text(if value.trim().is_empty() {
                    "pilih"
                } else {
                    "ganti"
                })
                .show_ui(ui, |ui| {
                    for port in ports {
                        if ui.selectable_label(value == port, port).clicked() {
                            *value = port.clone();
                        }
                    }
                });
        }
    });
}

fn field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY));
}
