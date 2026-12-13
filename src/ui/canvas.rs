//! Gambar kanvas 1440×800 sesuai desain FigCraft.
//!
//! * GATE IN — header, kamera 467×529, panel 867×511, footer.
//! * GATE OUT — header, kamera depan 384, panel 536, kamera jalur 384.
//! * Layar status — "Konfirmasi akses berhasil", "AKSES GAGAL", dan
//!   "MEMERIKSA AKSES" memakai palet warna FigCraft.
//!
//! Semua ukuran di bawah adalah koordinat desain; `Painter` sudah diskalakan
//! oleh pemanggil sehingga helper ini tidak perlu tahu ukuran jendela.

use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};

use crate::controller::core::{format_card, rupiah, unix_now, BillView, ReceiptView, View};
use crate::controller::prepaid::QrisDisplay;
use crate::defs::{c, DESIGN_H, DESIGN_W};
use crate::domain::GateDirection;

use super::assets::TICKET;
use super::theme::Type;
use super::{App, Hit};

/// Isi tetap proporsional; header dan footer mengikuti batas jendela.
pub fn draw(app: &mut App, painter: &Painter, ctx: &egui::Context, screen: Rect) {
    let scale = (screen.width() / DESIGN_W).min(screen.height() / DESIGN_H);
    let origin = screen.center() - Vec2::new(DESIGN_W, DESIGN_H) * (scale * 0.5);
    let scaled = ScaledPainter {
        inner: painter,
        origin,
        scale,
    };
    let top = ScaledPainter {
        origin: Pos2::new(origin.x, screen.top()),
        ..scaled
    };
    let bottom = ScaledPainter {
        origin: Pos2::new(origin.x, screen.bottom() - DESIGN_H * scale),
        ..scaled
    };
    painter.rect_filled(
        Rect::from_min_size(screen.min, Vec2::new(screen.width(), 5.0 * scale)),
        0.0,
        app.palette.accent,
    );
    header(app, &top);
    match app.direction() {
        GateDirection::In => draw_gate_in(app, &scaled, ctx),
        GateDirection::Out => draw_gate_out(app, &scaled, ctx, &bottom),
    }
    footer(app, &bottom);
}

/// Pembungkus `Painter` yang menerima koordinat desain 1440×800.
#[derive(Clone, Copy)]
struct ScaledPainter<'a> {
    inner: &'a Painter,
    origin: Pos2,
    scale: f32,
}

impl<'a> ScaledPainter<'a> {
    fn point(&self, value: Pos2) -> Pos2 {
        Pos2::new(
            self.origin.x + value.x * self.scale,
            self.origin.y + value.y * self.scale,
        )
    }

    fn rect(&self, rect: Rect) -> Rect {
        Rect::from_min_max(self.point(rect.min), self.point(rect.max))
    }

    fn font(&self, size: f32) -> FontId {
        FontId::proportional(size * self.scale)
    }

    fn text(&self, pos: Pos2, anchor: Align2, value: &str, size: f32, color: Color32) {
        self.inner
            .text(self.point(pos), anchor, value, self.font(size), color);
    }

    fn rect_filled(&self, rect: Rect, radius: f32, fill: Color32) {
        self.inner
            .rect_filled(self.rect(rect), radius * self.scale, fill);
    }

    fn circle_stroke(&self, center: Pos2, radius: f32, stroke: Stroke) {
        self.inner.circle_stroke(
            self.point(center),
            radius * self.scale,
            Stroke::new(stroke.width * self.scale, stroke.color),
        );
    }

    fn circle_filled(&self, center: Pos2, radius: f32, fill: Color32) {
        self.inner
            .circle_filled(self.point(center), radius * self.scale, fill);
    }

    fn hline(&self, start: f32, end: f32, y: f32, stroke: Stroke) {
        let left = self.point(Pos2::new(start, y));
        let right = self.point(Pos2::new(end, y));
        self.inner.hline(
            left.x..=right.x,
            left.y,
            Stroke::new(stroke.width * self.scale, stroke.color),
        );
    }

    fn image(&self, texture: egui::TextureId, rect: Rect, tint: Color32) {
        self.inner.image(
            texture,
            self.rect(rect),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            tint,
        );
    }
}

fn text(
    painter: &ScaledPainter<'_>,
    pos: Pos2,
    anchor: Align2,
    value: &str,
    size: f32,
    color: Color32,
) {
    painter.text(pos, anchor, value, size, color);
}

fn centered(
    painter: &ScaledPainter<'_>,
    center_x: f32,
    y: f32,
    value: &str,
    size: f32,
    color: Color32,
) {
    text(
        painter,
        Pos2::new(center_x, y),
        Align2::CENTER_TOP,
        value,
        size,
        color,
    );
}

fn centered_wrapped(
    painter: &ScaledPainter<'_>,
    center_x: f32,
    y: f32,
    value: &str,
    size: f32,
    line_height: f32,
    max_width: f32,
    color: Color32,
) -> usize {
    let mut line = String::new();
    let mut offset = 0.0;
    let mut lines = 0;
    for word in value.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        let width = painter
            .inner
            .layout_no_wrap(candidate.clone(), painter.font(size), color)
            .size()
            .x;
        if !line.is_empty() && width > max_width * painter.scale {
            centered(painter, center_x, y + offset, &line, size, color);
            offset += line_height;
            lines += 1;
            line = word.to_string();
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        centered(painter, center_x, y + offset, &line, size, color);
        lines += 1;
    }
    lines
}

fn bold(
    painter: &ScaledPainter<'_>,
    pos: Pos2,
    anchor: Align2,
    value: &str,
    size: f32,
    color: Color32,
) {
    let font = FontId::new(size * painter.scale, egui::FontFamily::Name("bold".into()));
    painter
        .inner
        .text(painter.point(pos), anchor, value, font, color);
}

fn hit(app: &mut App, painter: &ScaledPainter<'_>, rect: Rect, action: Hit) {
    app.hits.push((painter.rect(rect), action));
}

fn card(painter: &ScaledPainter<'_>, rect: Rect, fill: Color32, radius: f32) {
    painter.rect_filled(rect, radius, fill);
}

// ---------------------------------------------------------------------------
// Header dan footer
// ---------------------------------------------------------------------------

fn header(app: &mut App, painter: &ScaledPainter<'_>) {
    let p = app.palette;
    let logo = Rect::from_min_size(Pos2::new(44.0, 35.0), Vec2::splat(48.0));
    card(painter, logo, p.accent, 13.0);
    bold(
        painter,
        logo.center(),
        Align2::CENTER_CENTER,
        "P",
        30.0,
        c("#0C2422"),
    );
    bold(
        painter,
        Pos2::new(108.0, 34.0),
        Align2::LEFT_TOP,
        &app.controller.config.location_name,
        Type::brand().size,
        p.text,
    );
    text(
        painter,
        Pos2::new(109.0, 69.0),
        Align2::LEFT_TOP,
        app.direction().label(),
        Type::overline().size,
        c("#9EB1C4"),
    );
    let brand = Rect::from_min_size(Pos2::new(1240.0, 30.0), Vec2::new(156.0, 48.0));
    if let Some(texture) = &app.logo_texture {
        painter.image(texture.id(), brand, Color32::WHITE);
    } else {
        bold(painter, brand.center(), Align2::CENTER_CENTER, "MKP", 25.0, p.text);
    }
    painter.hline(44.0, 1396.0, 108.5, Stroke::new(1.0, p.divider));
}

fn footer(app: &mut App, painter: &ScaledPainter<'_>) {
    let p = &app.palette;
    let (date, time) = local_datetime(unix_now());
    painter.hline(44.0, 1396.0, 719.5, Stroke::new(1.0, p.divider));
    text(
        painter,
        Pos2::new(44.0, 774.0),
        Align2::LEFT_CENTER,
        &app.controller.config.gate_name,
        15.0,
        p.text_dim,
    );
    // Pesan status di dalam halaman (footer), bukan toast mengambang.
    if let Some((message, kind)) = app.notices.current() {
        let color = match kind {
            super::notice::Kind::Info => p.text_muted,
            super::notice::Kind::Warning => p.warning_text,
            super::notice::Kind::Error => p.danger_text,
        };
        let message: String = message.chars().take(80).collect();
        text(
            painter,
            Pos2::new(614.0, 774.0),
            Align2::CENTER_CENTER,
            &message,
            15.0,
            color,
        );
    }
    text(
        painter,
        Pos2::new(1185.0, 774.0),
        Align2::RIGHT_CENTER,
        &date,
        15.0,
        p.text_dim,
    );
    bold(
        painter,
        Pos2::new(1363.0, 770.0),
        Align2::RIGHT_CENTER,
        &time,
        36.0,
        p.text,
    );
    text(
        painter,
        Pos2::new(1394.0, 775.0),
        Align2::RIGHT_CENTER,
        "WIB",
        13.0,
        p.text_dim,
    );
}

/// Tanggal dan jam WIB (UTC+7) untuk footer.
pub fn local_datetime(unix: i64) -> (String, String) {
    let local = unix + 7 * 3600;
    let days = local.div_euclid(86_400);
    let seconds = local.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let weekday = [
        "Kamis", "Jumat", "Sabtu", "Minggu", "Senin", "Selasa", "Rabu",
    ][days.rem_euclid(7) as usize];
    let month_name = [
        "Januari",
        "Februari",
        "Maret",
        "April",
        "Mei",
        "Juni",
        "Juli",
        "Agustus",
        "September",
        "Oktober",
        "November",
        "Desember",
    ][(month - 1) as usize];
    let date = format!("{weekday}, {day} {month_name} {year}");
    let time = format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds % 3600) / 60,
        seconds % 60
    );
    (date, time)
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

// ---------------------------------------------------------------------------
// Kamera
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum CameraPanel {
    EntryLive,
    EntryPhoto,
    ExitLive,
}

fn camera_panel(
    app: &mut App,
    painter: &ScaledPainter<'_>,
    ctx: &egui::Context,
    rect: Rect,
    panel: CameraPanel,
) {
    let p = app.palette;
    let title = match panel {
        CameraPanel::EntryLive => "Kamera masuk",
        CameraPanel::EntryPhoto => "Foto saat masuk",
        CameraPanel::ExitLive => "Kamera keluar · Langsung",
    };
    card(painter, rect, p.camera_bg, 22.0);
    if let Some(handle) = app.images.get(ctx, "kamera") {
        painter.image(
            handle.id(),
            Rect::from_min_size(rect.min + Vec2::new(18.0, 19.0), Vec2::splat(22.0)),
            Color32::WHITE,
        );
    }
    bold(
        painter,
        rect.min + Vec2::new(51.0, 30.0),
        Align2::LEFT_CENTER,
        title,
        17.0,
        p.text,
    );
    // Lebar panel kamera sekitar 16:9; sisakan ruang di bawahnya untuk
    // indikator controller dan keterangan.
    let inset = 194.0;
    let area = Rect::from_min_max(
        rect.min + Vec2::new(5.0, 60.0),
        rect.max - Vec2::new(6.0, inset),
    );
    card(painter, area, c("#080808"), 16.0);
    let bill = match &app.controller.view {
        View::Bill { bill, .. } | View::Paying { bill, .. } => Some(bill),
        _ => None,
    };
    let vehicle_label;
    let caption = match panel {
        CameraPanel::EntryLive => "—",
        CameraPanel::EntryPhoto => bill
            .and_then(|bill| bill.vehicle_number.as_deref())
            .unwrap_or("Pelat belum tersedia"),
        CameraPanel::ExitLive => {
            let vehicle = match &app.bridge {
                Some(bridge) => *bridge.detected_vehicle.lock().unwrap(),
                None => Some(app.controller.lane.vehicle),
            };
            vehicle_label = vehicle.map(|kind| kind.display().to_uppercase());
            vehicle_label.as_deref().unwrap_or("—")
        }
    };
    if matches!(panel, CameraPanel::EntryLive | CameraPanel::ExitLive) {
        draw_controller_indicators(app, painter, area);
    }
    let strip = Rect::from_min_max(
        Pos2::new(
            area.left(),
            area.bottom() + if matches!(panel, CameraPanel::EntryLive | CameraPanel::ExitLive) {
                72.0
            } else {
                4.0
            },
        ),
        rect.max - Vec2::splat(6.0),
    );
    card(painter, strip, Color32::BLACK, 16.0);
    bold(
        painter,
        strip.center(),
        Align2::CENTER_CENTER,
        caption,
        if matches!(panel, CameraPanel::EntryLive) {
            36.0
        } else {
            18.0
        },
        p.text,
    );
    let (texture, status) = match panel {
        CameraPanel::EntryPhoto => app.snapshot.frame(
            ctx,
            bill.and_then(|b| b.entry_photo_url.as_deref()),
            bill.and_then(|b| b.doc_no),
        ),
        CameraPanel::EntryLive | CameraPanel::ExitLive => {
            let source = if matches!(panel, CameraPanel::EntryLive) {
                &app.controller.config.camera_in_rtsp
            } else {
                &app.controller.config.camera_out_rtsp
            };
            if let Some(texture) = app.camera.frame(ctx, source) {
                draw_media(painter, area, texture);
                return;
            }
            (None, app.camera.status)
        }
    };
    if let Some(texture) = texture {
        draw_media(painter, area, texture);
    } else {
        text(
            painter,
            area.center(),
            Align2::CENTER_CENTER,
            status,
            17.0,
            p.text_dim,
        );
    }
}

fn draw_controller_indicators(app: &App, painter: &ScaledPainter<'_>, area: Rect) {
    let Some(bridge) = &app.bridge else {
        return;
    };
    let frame = Rect::from_min_max(
        Pos2::new(area.left(), area.bottom() + 8.0),
        Pos2::new(area.right(), area.bottom() + 64.0),
    );
    card(painter, frame, app.palette.panel_bg, 10.0);
    let inputs = *bridge.controller_inputs.lock().unwrap();
    let labels = ["IN1", "IN2", "IN3", "IN4"];
    let cell_width = frame.width() / 4.0;
    for (index, (label, active)) in labels.iter().zip(inputs).enumerate() {
        let center = Pos2::new(
            frame.left() + cell_width * (index as f32 + 0.5),
            frame.center().y,
        );
        painter.circle_filled(
            Pos2::new(center.x, center.y - 9.0),
            8.0,
            if active {
                Color32::from_rgb(40, 200, 80)
            } else {
                Color32::from_rgb(220, 55, 55)
            },
        );
        text(
            painter,
            Pos2::new(center.x, center.y + 13.0),
            Align2::CENTER_CENTER,
            label,
            11.0,
            app.palette.text_dim,
        );
    }
}

fn draw_media(painter: &ScaledPainter<'_>, area: Rect, texture: &egui::TextureHandle) {
    painter.image(
        texture.id(),
        area,
        Color32::WHITE,
    );
}

fn ticket_tile(app: &mut App, painter: &ScaledPainter<'_>, ctx: &egui::Context, tile: Rect) {
    let tile_bg = app.palette.tile_bg;
    card(painter, tile, tile_bg, 22.0);
    if let Some(handle) = app.images.get(ctx, TICKET) {
        let image = handle.size_vec2();
        let inner = Rect::from_center_size(
            tile.center(),
            image * (tile.height() * 0.52 / image.y.max(1.0)),
        );
        painter.image(handle.id(), inner, Color32::WHITE);
    }
}

fn action_button(
    app: &mut App,
    painter: &ScaledPainter<'_>,
    center_x: f32,
    bottom: f32,
    label: &str,
    action: Hit,
) {
    let rect = Rect::from_center_size(Pos2::new(center_x, bottom - 22.0), Vec2::new(230.0, 44.0));
    card(painter, rect, c("#243B42"), 12.0);
    text(
        painter,
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        16.0,
        c("#C1D2D7"),
    );
    hit(app, painter, rect, action);
}

fn help_button(app: &mut App, painter: &ScaledPainter<'_>) {
    let rect = Rect::from_min_size(Pos2::new(1296.0, 675.0), Vec2::new(100.0, 30.0));
    card(painter, rect, app.palette.panel_bg, 8.0);
    text(
        painter,
        rect.center(),
        Align2::CENTER_CENTER,
        "Bantuan",
        12.0,
        app.palette.text_dim,
    );
    hit(app, painter, rect, Hit::Help);
}

// ---------------------------------------------------------------------------
// GATE IN
// ---------------------------------------------------------------------------

fn draw_gate_in(app: &mut App, painter: &ScaledPainter<'_>, ctx: &egui::Context) {
    let camera_rect = Rect::from_min_size(Pos2::new(44.0, 141.0), Vec2::new(467.0, 511.0));
    camera_panel(app, painter, ctx, camera_rect, CameraPanel::EntryLive);
    let panel = Rect::from_min_size(Pos2::new(526.0, 141.0), Vec2::new(867.0, 511.0));
    match &app.controller.view {
        View::Success { .. } | View::Failure { .. } | View::Checking { .. } => {
            draw_in_status(app, painter, ctx, panel);
        }
        _ => match welcome_copy(app) {
            Some(copy) => draw_welcome(app, painter, ctx, panel, copy),
            None => draw_in_instruction(app, painter, ctx, panel),
        },
    }
}

/// Teks sambutan dipakai hanya saat iklan tidak diputar dan lajur belum siap.
fn welcome_copy(app: &App) -> Option<(&'static str, &'static str, &'static str)> {
    let bridge = app.bridge.as_ref()?;
    let gate_open = *bridge.gate_is_open.lock().unwrap();
    let no_vehicle = bridge.detected_vehicle.lock().unwrap().is_none();
    crate::domain::welcome_idle_text(gate_open, no_vehicle)
}

fn draw_welcome(
    app: &mut App,
    painter: &ScaledPainter<'_>,
    _ctx: &egui::Context,
    rect: Rect,
    copy: (&'static str, &'static str, &'static str),
) {
    let p = app.palette;
    card(painter, rect, p.panel_bg, 24.0);
    let center = rect.center().x;
    let badge = Rect::from_center_size(Pos2::new(center, rect.top() + 86.0), Vec2::splat(96.0));
    card(painter, badge, p.success_bg, 48.0);
    text(
        painter,
        badge.center(),
        Align2::CENTER_CENTER,
        "✓",
        40.0,
        p.accent_bright,
    );
    centered(
        painter,
        center,
        rect.top() + 158.0,
        copy.0,
        15.0,
        p.accent_bright,
    );
    bold(
        painter,
        Pos2::new(center, rect.top() + 225.0),
        Align2::CENTER_CENTER,
        copy.1,
        40.0,
        p.text,
    );
    centered_wrapped(
        painter,
        center,
        rect.top() + 292.0,
        copy.2,
        20.0,
        28.0,
        rect.width() - 64.0,
        p.text_muted,
    );
    centered_wrapped(
        painter,
        center,
        rect.top() + 380.0,
        "Tempel kartu setelah kendaraan terdeteksi dan palang tertutup.",
        17.0,
        24.0,
        rect.width() - 64.0,
        p.text_muted,
    );
}

fn draw_in_instruction(
    app: &mut App,
    painter: &ScaledPainter<'_>,
    ctx: &egui::Context,
    rect: Rect,
) {
    let p = app.palette;
    card(painter, rect, p.panel_bg, 24.0);
    let center = rect.center().x;
    let icon_tile = Rect::from_center_size(
        Pos2::new(center, rect.top() + 91.0),
        Vec2::new(136.0, 104.0),
    );
    ticket_tile(app, painter, ctx, icon_tile);
    bold(
        painter,
        Pos2::new(center, 327.0),
        Align2::CENTER_CENTER,
        "PETUNJUK",
        15.0,
        p.accent_bright,
    );
    bold(
        painter,
        Pos2::new(center, 390.0),
        Align2::CENTER_CENTER,
        "TEMPEL KARTU",
        43.0,
        p.text,
    );
    bold(
        painter,
        Pos2::new(center, 451.0),
        Align2::CENTER_CENTER,
        "ATAU TEKAN TOMBOL",
        43.0,
        p.text,
    );
    centered(
        painter,
        center,
        513.0,
        "Tunggu palang terbuka sebelum maju.",
        Type::hint().size,
        p.text_muted,
    );
    hit(app, painter, icon_tile, Hit::Ticket);
}

fn draw_in_status(app: &mut App, painter: &ScaledPainter<'_>, ctx: &egui::Context, rect: Rect) {
    let palette = app.palette;
    let p = &palette;
    let center = rect.center().x;
    let view = app.controller.view.clone();
    match &view {
        View::Success { card: card_number } => {
            card(painter, rect, p.panel_bg, 24.0);
            let badge =
                Rect::from_center_size(Pos2::new(center, rect.top() + 84.0), Vec2::splat(96.0));
            card(painter, badge, p.success_bg, 48.0);
            painter.circle_stroke(
                badge.center(),
                badge.width() / 2.0 - 18.0,
                Stroke::new(3.0, p.success_text),
            );
            text(
                painter,
                badge.center(),
                Align2::CENTER_CENTER,
                "✓",
                40.0,
                p.success_text,
            );
            centered(
                painter,
                center,
                rect.top() + 151.0,
                "AKSES BERHASIL",
                15.0,
                p.accent_bright,
            );
            centered(
                painter,
                center,
                rect.top() + 175.0,
                &format_card(card_number.as_deref()),
                32.0,
                p.text,
            );
            centered(
                painter,
                center,
                rect.top() + 238.0,
                "SILAKAN MASUK",
                44.0,
                p.text,
            );
            if let Some(balance) = app.controller.success_balance {
                centered(
                    painter,
                    center,
                    rect.top() + 278.0,
                    &format!("Saldo: {}", rupiah(balance)),
                    22.0,
                    p.text_muted,
                );
            }
            centered(
                painter,
                center,
                rect.top() + 332.0,
                "Tunggu palang terbuka, lalu maju perlahan.",
                20.0,
                p.text_muted,
            );
            painter.hline(
                rect.left() + 48.0,
                rect.right() - 48.0,
                rect.top() + 374.5,
                Stroke::new(1.0, p.panel_border),
            );
            centered(
                painter,
                center,
                rect.top() + 390.0,
                "Simpan tiket atau kartu Anda hingga keluar.",
                17.0,
                p.text_muted,
            );
        }
        View::Failure { code } => {
            card(painter, rect, c("#291E28"), 24.0);
            let badge =
                Rect::from_center_size(Pos2::new(center, rect.top() + 84.0), Vec2::splat(96.0));
            card(painter, badge, c("#4B2A35"), 48.0);
            text(
                painter,
                badge.center(),
                Align2::CENTER_CENTER,
                "!",
                44.0,
                c("#FFAAA4"),
            );
            let (title, hint, note) = crate::domain::failure_text(code);
            centered(
                painter,
                center,
                rect.top() + 153.0,
                "AKSES GAGAL",
                15.0,
                c("#FFAAA4"),
            );
            centered(
                painter,
                center,
                rect.top() + 202.0,
                title,
                Type::headline_small().size,
                p.text,
            );
            let hint_lines = centered_wrapped(
                painter,
                center,
                rect.top() + 268.0,
                hint,
                20.0,
                26.0,
                rect.width() - 64.0,
                p.text_muted,
            );
            if let Some(message) = &app.controller.last_message {
                centered_wrapped(
                    painter,
                    center,
                    rect.top() + 268.0 + hint_lines as f32 * 26.0 + 12.0,
                    message,
                    16.0,
                    22.0,
                    rect.width() - 64.0,
                    p.text_muted,
                );
            }
            painter.hline(
                rect.left() + 48.0,
                rect.right() - 48.0,
                rect.top() + 438.5,
                Stroke::new(1.0, c("#4B2A35")),
            );
            centered(
                painter,
                center,
                rect.top() + 454.0,
                note,
                17.0,
                p.text_muted,
            );
            action_button(
                app,
                painter,
                center,
                rect.bottom() - 24.0,
                "TEMPEL ULANG KARTU",
                Hit::Retry,
            );
        }
        View::Checking { .. } => {
            card(painter, rect, c("#202A2C"), 24.0);
            let badge =
                Rect::from_center_size(Pos2::new(center, rect.top() + 84.0), Vec2::splat(96.0));
            card(painter, badge, c("#424037"), 48.0);
            text(
                painter,
                badge.center(),
                Align2::CENTER_CENTER,
                "…",
                44.0,
                c("#F4D38B"),
            );
            let copy = app.controller.copy();
            centered(
                painter,
                center,
                rect.top() + 153.0,
                copy.category,
                15.0,
                c("#F4D38B"),
            );
            centered(
                painter,
                center,
                rect.top() + 190.0,
                copy.title,
                44.0,
                p.text,
            );
            centered(
                painter,
                center,
                rect.top() + 266.0,
                copy.hint,
                20.0,
                p.text_muted,
            );
            painter.hline(
                rect.left() + 48.0,
                rect.right() - 48.0,
                rect.top() + 374.5,
                Stroke::new(1.0, c("#424037")),
            );
            centered(
                painter,
                center,
                rect.top() + 390.0,
                copy.note.unwrap_or("Jangan maju sebelum palang terbuka."),
                17.0,
                p.text_muted,
            );
        }
        _ => draw_in_instruction(app, painter, ctx, rect),
    }
}

// ---------------------------------------------------------------------------
// GATE OUT
// ---------------------------------------------------------------------------

fn draw_gate_out(
    app: &mut App,
    painter: &ScaledPainter<'_>,
    ctx: &egui::Context,
    bottom: &ScaledPainter<'_>,
) {
    camera_panel(
        app,
        painter,
        ctx,
        Rect::from_min_size(Pos2::new(44.0, 141.0), Vec2::new(384.0, 511.0)),
        CameraPanel::EntryPhoto,
    );
    let panel = Rect::from_min_size(Pos2::new(452.0, 141.0), Vec2::new(536.0, 511.0));
    let view = app.controller.view.clone();
    match &view {
        View::Paid(receipt) | View::Printing(receipt) => {
            draw_receipt_panel(app, painter, panel, receipt)
        }
        View::Failure { code } => draw_failure_out(app, painter, panel, code),
        View::Checking { .. } => draw_checking_out(app, painter, panel),
        View::Bill { bill, qris, .. } => draw_bill(app, painter, ctx, panel, bill, qris),
        View::Paying { bill, qr_text } => draw_bill(
            app,
            painter,
            ctx,
            panel,
            bill,
            &Some(QrisDisplay {
                qr_text: qr_text.clone(),
                total: Some(bill.total),
                ..QrisDisplay::default()
            }),
        ),
        _ => {
            match welcome_copy(app) {
                Some(copy) => draw_welcome(app, painter, ctx, panel, copy),
                None => draw_out_instruction(app, painter, ctx, panel),
            }
            help_button(app, bottom);
        }
    }
    camera_panel(
        app,
        painter,
        ctx,
        Rect::from_min_size(Pos2::new(1012.0, 141.0), Vec2::new(384.0, 511.0)),
        CameraPanel::ExitLive,
    );
}

fn draw_out_instruction(
    app: &mut App,
    painter: &ScaledPainter<'_>,
    ctx: &egui::Context,
    rect: Rect,
) {
    let p = app.palette;
    card(painter, rect, p.panel_bg, 24.0);
    let center = rect.center().x;
    let icon_tile = Rect::from_center_size(Pos2::new(center, rect.top() + 74.0), Vec2::splat(84.0));
    ticket_tile(app, painter, ctx, icon_tile);
    centered(
        painter,
        center,
        rect.top() + 140.0,
        "TIKET PARKIR",
        15.0,
        p.accent_bright,
    );
    centered(
        painter,
        center,
        rect.top() + 172.0,
        "TEMPEL KARTU",
        Type::headline().size,
        p.text,
    );
    centered(
        painter,
        center,
        rect.top() + 230.0,
        "UNTUK MEMBAYAR",
        Type::headline().size,
        p.text,
    );
    centered(
        painter,
        center,
        rect.top() + 302.0,
        "Tunggu palang terbuka sebelum maju.",
        Type::hint().size,
        p.text_muted,
    );
}

fn draw_bill(
    app: &mut App,
    painter: &ScaledPainter<'_>,
    ctx: &egui::Context,
    rect: Rect,
    bill: &BillView,
    qris: &Option<QrisDisplay>,
) {
    let p = app.palette;
    card(painter, rect, p.panel_bg, 24.0);
    let center = rect.center().x;
    centered(
        painter,
        center,
        rect.top() + 18.0,
        "TAGIHAN PARKIR",
        15.0,
        p.accent_bright,
    );
    centered(
        painter,
        center,
        rect.top() + 40.0,
        &rupiah(bill.total),
        42.0,
        p.accent_bright,
    );

    let qr_rect = Rect::from_min_size(rect.min + Vec2::new(24.0, 116.0), Vec2::splat(206.0));
    match qris {
        Some(qris) if !qris.qr_text.is_empty() => {
            if let Some(handle) = app.images.qr(ctx, &qris.qr_text) {
                painter.image(handle.id(), qr_rect, Color32::WHITE);
            }
            let right = qr_rect.right() + 22.0;
            text(
                painter,
                Pos2::new(right, qr_rect.top() + 6.0),
                Align2::LEFT_TOP,
                "PINDAI QRIS",
                26.0,
                p.text,
            );
            text(
                painter,
                Pos2::new(right, qr_rect.top() + 42.0),
                Align2::LEFT_TOP,
                "Gunakan aplikasi pembayaran apa pun.",
                15.0,
                p.text_muted,
            );
            // Tombol bayar hanya untuk pengujian di mode simulasi.
            if app.mode != crate::controller::core::Mode::Simulator {
                return;
            }
            let button = Rect::from_min_size(
                Pos2::new(right, qr_rect.top() + 112.0),
                Vec2::new(rect.right() - 24.0 - right, 44.0),
            );
            card(painter, button, c("#243B42"), 12.0);
            text(
                painter,
                button.center(),
                Align2::CENTER_CENTER,
                "SUDAH BAYAR",
                13.0,
                c("#C1D2D7"),
            );
            hit(app, painter, button, Hit::QrPaid);
        }
        _ => {
            draw_bill_table(app, painter, rect, bill);
            centered(
                painter,
                center,
                rect.top() + 300.0,
                "TEMPEL KARTU",
                40.0,
                p.text,
            );
            centered(
                painter,
                center,
                rect.top() + 352.0,
                "untuk membayar",
                40.0,
                p.text,
            );
            centered(
                painter,
                center,
                rect.top() + 430.0,
                "Tunggu palang terbuka sebelum maju.",
                16.0,
                p.text_muted,
            );
        }
    }
}

fn draw_bill_table(
    app: &App,
    painter: &ScaledPainter<'_>,
    rect: Rect,
    bill: &BillView,
) {
    let table = Rect::from_min_size(
        rect.min + Vec2::new(24.0, 106.0),
        Vec2::new(rect.width() - 48.0, 148.0),
    );
    card(painter, table, c("#12383D"), 12.0);
    let vehicle = bill
        .product_name
        .clone()
        .unwrap_or_else(|| app.controller.lane.vehicle.display().to_string());
    let rows = [
        ("Jenis kendaraan", vehicle),
        (
            "Durasi parkir",
            bill.duration.clone().unwrap_or_else(|| "-".into()),
        ),
        (
            "Nomor dokumen",
            bill.doc_no
                .map(|doc| format!("{doc:06}"))
                .unwrap_or_else(|| "-".into()),
        ),
        (
            "Member",
            bill.member_name.clone().unwrap_or_else(|| "-".into()),
        ),
    ];
    let row_height = table.height() / rows.len() as f32;
    for (index, (label, value)) in rows.iter().enumerate() {
        let y = table.top() + row_height * (index as f32 + 0.5);
        text(
            painter,
            Pos2::new(table.left() + 14.0, y),
            Align2::LEFT_CENTER,
            label,
            12.0,
            app.palette.text_muted,
        );
        text(
            painter,
            Pos2::new(table.right() - 14.0, y),
            Align2::RIGHT_CENTER,
            value,
            13.0,
            app.palette.text,
        );
        if index + 1 < rows.len() {
            painter.hline(
                table.left() + 12.0,
                table.right() - 12.0,
                table.top() + row_height * (index as f32 + 1.0),
                Stroke::new(1.0, c("#2A565A")),
            );
        }
    }
}

fn draw_receipt_panel(
    app: &mut App,
    painter: &ScaledPainter<'_>,
    rect: Rect,
    receipt: &ReceiptView,
) {
    let p = app.palette;
    card(painter, rect, p.panel_bg, 24.0);
    let badge = Rect::from_min_size(rect.min + Vec2::new(24.0, 39.0), Vec2::splat(48.0));
    card(painter, badge, p.tile_bg, 14.0);
    text(
        painter,
        badge.center(),
        Align2::CENTER_CENTER,
        "✓",
        28.0,
        p.accent_bright,
    );
    text(
        painter,
        rect.min + Vec2::new(88.0, 26.0),
        Align2::LEFT_TOP,
        &rupiah(receipt.total),
        Type::amount().size,
        p.text,
    );
    text(
        painter,
        rect.min + Vec2::new(88.0, 76.0),
        Align2::LEFT_TOP,
        "Pembayaran parkir telah diterima.",
        16.0,
        p.text_muted,
    );
    painter.hline(
        rect.left() + 24.0,
        rect.right() - 24.0,
        rect.top() + 108.5,
        Stroke::new(1.0, c("#294247")),
    );
    for (index, (label, value)) in app.controller.receipt_rows().iter().enumerate() {
        let y = rect.top() + 128.0 + index as f32 * 48.0;
        text(
            painter,
            Pos2::new(rect.left() + 24.0, y),
            Align2::LEFT_TOP,
            label,
            Type::label().size,
            p.text_muted,
        );
        text(
            painter,
            Pos2::new(rect.right() - 24.0, y),
            Align2::RIGHT_TOP,
            value,
            Type::value().size,
            p.text,
        );
    }
    painter.hline(
        rect.left() + 24.0,
        rect.right() - 24.0,
        rect.bottom() - 76.5,
        Stroke::new(1.0, c("#294247")),
    );
    text(
        painter,
        rect.min + Vec2::new(24.0, rect.height() - 64.0),
        Align2::LEFT_TOP,
        "Tunggu palang terbuka sebelum maju.",
        18.0,
        p.accent_bright,
    );
    text(
        painter,
        rect.min + Vec2::new(24.0, rect.height() - 34.0),
        Align2::LEFT_TOP,
        "Terima kasih. Hati-hati di jalan.",
        15.0,
        p.text_muted,
    );
}

fn draw_failure_out(app: &mut App, painter: &ScaledPainter<'_>, rect: Rect, code: &str) {
    let p = app.palette;
    card(painter, rect, c("#2D1D25"), 24.0);
    let center = rect.center().x;
    let badge = Rect::from_min_size(
        Pos2::new(center - 32.0, rect.top() + 28.0),
        Vec2::splat(64.0),
    );
    card(painter, badge, c("#482A32"), 20.0);
    text(
        painter,
        badge.center(),
        Align2::CENTER_CENTER,
        "!",
        40.0,
        c("#FFAEA7"),
    );
    let (title, default_hint, note) = crate::domain::failure_text(code);
    let hint = app.controller.last_message.as_deref().unwrap_or(default_hint);
    centered_wrapped(
        painter,
        center,
        rect.top() + 116.0,
        title,
        30.0,
        36.0,
        rect.width() - 64.0,
        p.text,
    );
    let hint_lines = centered_wrapped(
        painter,
        center,
        rect.top() + 170.0,
        hint,
        18.0,
        24.0,
        rect.width() - 64.0,
        c("#DFC0C4"),
    );
    let button_y = 252.0 + hint_lines.saturating_sub(2) as f32 * 24.0;
    let again = Rect::from_min_size(
        Pos2::new(rect.left() + 48.0, rect.top() + button_y),
        Vec2::new(rect.width() - 96.0, 44.0),
    );
    card(painter, again, c("#482A32"), 12.0);
    text(
        painter,
        again.center(),
        Align2::CENTER_CENTER,
        "TEMPEL ULANG KARTU",
        18.0,
        c("#FFAEA7"),
    );
    hit(app, painter, again, Hit::Retry);
    centered_wrapped(
        painter,
        center,
        rect.top() + button_y + 68.0,
        &format!("Masih terkendala? Hubungi petugas parkir. {note}"),
        15.0,
        21.0,
        rect.width() - 64.0,
        c("#DFC0C4"),
    );
}

fn draw_checking_out(app: &mut App, painter: &ScaledPainter<'_>, rect: Rect) {
    let p = app.palette;
    card(painter, rect, c("#202A2C"), 24.0);
    let center = rect.center().x;
    let badge = Rect::from_min_size(
        Pos2::new(center - 32.0, rect.top() + 36.0),
        Vec2::splat(64.0),
    );
    card(painter, badge, c("#424037"), 20.0);
    text(
        painter,
        badge.center(),
        Align2::CENTER_CENTER,
        "…",
        36.0,
        c("#F4D38B"),
    );
    let copy = app.controller.copy();
    centered(
        painter,
        center,
        rect.top() + 118.0,
        copy.category,
        15.0,
        c("#F4D38B"),
    );
    centered(
        painter,
        center,
        rect.top() + 146.0,
        copy.title,
        39.0,
        p.text,
    );
    centered(
        painter,
        center,
        rect.top() + 206.0,
        copy.hint,
        18.0,
        p.text_muted,
    );
    centered(
        painter,
        center,
        rect.top() + 280.0,
        "Jangan maju sebelum palang terbuka.",
        15.0,
        p.text_muted,
    );
}
