//! Palet dan ukuran dari desain FigCraft "Parkir Kampung Laut".
//!
//! Nilai warna diambil dari dokumen FigCraft (halaman GATE IN dan GATE OUT)
//! supaya layar hasil aplikasi setara dengan desain.

use eframe::egui::Color32;

/// Warna dari heksadesimal `#RRGGBB`. Bisa dipakai pada konstanta palet.
pub const fn c(hex: &str) -> Color32 {
    let bytes = hex.as_bytes();
    let mut value: u32 = 0;
    let mut i = if bytes.len() == 7 && bytes[0] == b'#' {
        1
    } else {
        0
    };
    while i < bytes.len() {
        let digit = match bytes[i] {
            b'0'..=b'9' => bytes[i] - b'0',
            b'a'..=b'f' => bytes[i] - b'a' + 10,
            b'A'..=b'F' => bytes[i] - b'A' + 10,
            _ => 0,
        };
        value = value * 16 + digit as u32;
        i += 1;
    }
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub page_bg: Color32,
    pub header_bg: Color32,
    pub accent: Color32,
    pub accent_bright: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_dim: Color32,
    pub panel_bg: Color32,
    pub panel_border: Color32,
    pub tile_bg: Color32,
    pub camera_bg: Color32,
    pub divider: Color32,
    pub success_bg: Color32,
    pub success_text: Color32,
    pub warning_bg: Color32,
    pub warning_text: Color32,
    pub danger_bg: Color32,
    pub danger_text: Color32,
    pub danger_body: Color32,
    pub gate_ready: Color32,
    pub gate_ready_text: Color32,
    pub gate_ready_bg: Color32,
    pub gate_busy: Color32,
    pub gate_busy_text: Color32,
    pub gate_busy_bg: Color32,
    /// Latar hingga layar kamera bawah; berubah sesuai status.
    pub camera_band: Color32,
}

pub const IN_PALETTE: Palette = Palette {
    page_bg: c("#0C1420"),
    header_bg: c("#0C1420"),
    accent: c("#66E6CA"),
    accent_bright: c("#79EBD2"),
    text: c("#F4F7FB"),
    text_muted: c("#AAC5C6"),
    text_dim: c("#A0B2C4"),
    panel_bg: c("#112428"),
    panel_border: c("#1B3B3B"),
    tile_bg: c("#1B3B3B"),
    camera_bg: c("#131E2A"),
    divider: c("#263545"),
    success_bg: c("#1B3B3B"),
    success_text: c("#79EBD2"),
    warning_bg: c("#424037"),
    warning_text: c("#F4D38B"),
    danger_bg: c("#4B2A35"),
    danger_text: c("#FFAAA4"),
    danger_body: c("#DFC0C4"),
    gate_ready: c("#66E6CA"),
    gate_ready_text: c("#A1F2DF"),
    gate_ready_bg: c("#142D31"),
    gate_busy: c("#F4D38B"),
    gate_busy_text: c("#F4D38B"),
    gate_busy_bg: c("#2B2A22"),
    camera_band: c("#0F1B21"),
};

pub const OUT_PALETTE: Palette = Palette {
    panel_bg: c("#112428"),
    panel_border: c("#1B3B3B"),
    tile_bg: c("#1B3B3B"),
    success_bg: c("#112428"),
    success_text: c("#79EBD2"),
    camera_band: c("#0F1B21"),
    ..IN_PALETTE
};

/// Ukuran kanvas desain (FigCraft: frame 1440×800).
pub const DESIGN_W: f32 = 1440.0;
pub const DESIGN_H: f32 = 800.0;

/// Ukuran tekstur QRIS (px); ditampilkan sekitar 360×360.
pub const QRIS_PX: usize = 900;

/// Warna status panel per keadaan, mengikuti bagian "Konfirmasi akses berhasil".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelTone {
    Neutral,
    Success,
    Warning,
    Danger,
}

impl PanelTone {
    pub fn bg(self, p: &Palette) -> Color32 {
        match self {
            Self::Neutral => p.panel_bg,
            Self::Success => p.success_bg,
            Self::Warning => p.warning_bg,
            Self::Danger => p.danger_bg,
        }
    }

    pub fn accent(self, p: &Palette) -> Color32 {
        match self {
            Self::Neutral => p.accent_bright,
            Self::Success => p.success_text,
            Self::Warning => p.warning_text,
            Self::Danger => p.danger_text,
        }
    }

    pub fn badge_bg(self, p: &Palette) -> Color32 {
        match self {
            Self::Neutral => p.tile_bg,
            Self::Success => p.success_bg,
            Self::Warning => p.warning_bg,
            Self::Danger => p.danger_bg,
        }
    }

    pub fn body(self, p: &Palette) -> Color32 {
        match self {
            Self::Neutral | Self::Success | Self::Warning => p.text_muted,
            Self::Danger => p.danger_body,
        }
    }
}
