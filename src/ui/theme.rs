//! Gaya visual bersama untuk layar kiosk.

use eframe::egui::{self, FontId, Stroke};

use crate::defs::Palette;

/// Ukuran huruf dari desain FigCraft.
pub struct Type;

impl Type {
    pub fn brand() -> FontId {
        FontId::proportional(25.0)
    }

    pub fn overline() -> FontId {
        FontId::proportional(12.0)
    }

    pub fn headline() -> FontId {
        FontId::proportional(43.0)
    }

    pub fn headline_small() -> FontId {
        FontId::proportional(39.0)
    }

    pub fn hint() -> FontId {
        FontId::proportional(18.0)
    }

    pub fn amount() -> FontId {
        FontId::proportional(36.0)
    }

    pub fn label() -> FontId {
        FontId::proportional(18.0)
    }

    pub fn value() -> FontId {
        FontId::proportional(20.0)
    }
}

pub fn setup(ctx: &egui::Context, palette: &Palette) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = palette.page_bg;
    visuals.window_fill = palette.page_bg;
    visuals.extreme_bg_color = palette.page_bg;
    visuals.faint_bg_color = palette.camera_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.divider);
    visuals.widgets.inactive.bg_fill = palette.tile_bg;
    visuals.widgets.hovered.bg_fill = palette.panel_border;
    ctx.set_visuals(visuals);
}
