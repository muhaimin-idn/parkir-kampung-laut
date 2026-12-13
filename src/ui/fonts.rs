//! Huruf layar.
//!
//! Desain FigCraft memakai Inter. Bila Inter terpasang di sistem, huruf itu
//! dipakai; kalau tidak, layar memakai huruf bawaan egui supaya tetap bisa
//! dioperasikan tanpa unduhan tambahan.

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

const CANDIDATES: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Inter.ttf",
    "/Library/Fonts/Inter.ttf",
    "/Library/Fonts/InterVariable.ttf",
    "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
    "/usr/share/fonts/truetype/inter/Inter.ttf",
    "C:\\Windows\\Fonts\\segoeui.ttf",
];

pub fn family_name() -> &'static str {
    if CANDIDATES[..4]
        .iter()
        .any(|path| std::path::Path::new(path).is_file())
    {
        "Inter"
    } else {
        "bawaan sistem"
    }
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Some(bytes) = CANDIDATES.iter().find_map(|path| std::fs::read(path).ok()) {
        fonts.font_data.insert(
            "ui-font".to_string(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, "ui-font".to_string());
        }
    }
    let mut bold = fonts.families[&FontFamily::Proportional].clone();
    let candidates = [
        "/Library/Fonts/Inter-Bold.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "C:\\Windows\\Fonts\\segoeuib.ttf",
    ];
    if let Some(bytes) = candidates.iter().find_map(|path| std::fs::read(path).ok()) {
        fonts
            .font_data
            .insert("bold".into(), FontData::from_owned(bytes).into());
        bold.insert(0, "bold".into());
    }
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(fonts);
}
