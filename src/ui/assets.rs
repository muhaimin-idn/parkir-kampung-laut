//! Aset gambar untuk layar.
//!
//! Ilustrasi kamera, tiket, dan ikon diekspor dari desain FigCraft (halaman
//! GATE IN dan GATE OUT) sebagai SVG. Berkas itu digambar ulang di sini
//! dengan rasterizer SVG kecil (path, rect, circle, stroke, transform dan
//! opacity sederhana) sehingga aplikasi tidak membutuhkan layanan grafis
//! tambahan. QRIS memakai rasterizer `qrcode` lalu diubah ke format sama.

use std::collections::{HashMap, HashSet};

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};

pub fn load_external_image(path: &str) -> Option<ColorImage> {
    let bytes = std::fs::read(path).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, &image))
}

pub const TICKET: &str = "tiket";

/// Skala raster ilustrasi (design 384×308 digambar 2× agar tajam).
pub const SCALE: f32 = 2.0;

/// Cari berkas aset: di samping executable, folder `public/assets`, atau
/// folder aset proyek saat dijalankan dari kode.
pub fn asset_path(name: &str) -> Option<std::path::PathBuf> {
    let file = format!("{name}.svg");
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join(&file));
            candidates.push(dir.join("public/assets").join(&file));
            if let Some(up) = dir.parent().and_then(|parent| parent.parent()) {
                candidates.push(up.join("public/assets").join(&file));
            }
        }
    }
    candidates.push(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("public/assets")
            .join(&file),
    );
    candidates.into_iter().find(|path| path.is_file())
}

pub fn load_image(name: &str) -> Option<ColorImage> {
    let path = asset_path(name)?;
    let bytes = std::fs::read(path).ok()?;
    render_svg(&bytes)
}

// ---------------------------------------------------------------------------
// Rasterizer SVG
// ---------------------------------------------------------------------------

struct Shape {
    points: Vec<(f32, f32)>,
    fill: Option<eframe::egui::Color32>,
    stroke: Option<(eframe::egui::Color32, f32)>,
    closed: bool,
    autoclose: bool,
    opacity: f32,
}

impl Shape {
    fn paint(&self, pixels: &mut [eframe::egui::Color32], width: usize, height: usize) {
        let alpha = self.opacity.clamp(0.0, 1.0);
        if let Some(fill) = self.fill {
            if self.closed && self.points.len() >= 3 && alpha > 0.001 {
                let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for (x, y) in &self.points {
                    x0 = x0.min(*x);
                    y0 = y0.min(*y);
                    x1 = x1.max(*x);
                    y1 = y1.max(*y);
                }
                let x0 = x0.floor().max(0.0) as usize;
                let y0 = y0.floor().max(0.0) as usize;
                let x1 = (x1.ceil().max(0.0) as usize).min(width);
                let y1 = (y1.ceil().max(0.0) as usize).min(height);
                let color = with_alpha(fill, alpha);
                for y in y0..y1 {
                    for x in x0..x1 {
                        if point_in_polygon((x as f32 + 0.5, y as f32 + 0.5), &self.points) {
                            pixels[y * width + x] = color;
                        }
                    }
                }
            }
        }
        if let Some((stroke, weight)) = self.stroke {
            let color = with_alpha(stroke, alpha);
            let half = (weight * SCALE / 2.0).max(0.75);
            for pair in self.points.windows(2) {
                stamp(pixels, width, height, pair[0], pair[1], half, color);
            }
            if self.autoclose && self.points.len() > 2 {
                if let (Some(first), Some(last)) = (self.points.first(), self.points.last()) {
                    stamp(pixels, width, height, *last, *first, half, color);
                }
            }
        }
    }
}

fn with_alpha(color: eframe::egui::Color32, alpha: f32) -> eframe::egui::Color32 {
    if alpha >= 0.999 {
        color
    } else {
        color.gamma_multiply(alpha)
    }
}

fn stamp(
    pixels: &mut [eframe::egui::Color32],
    width: usize,
    height: usize,
    a: (f32, f32),
    b: (f32, f32),
    half: f32,
    color: eframe::egui::Color32,
) {
    let length = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    if !length.is_finite() || length > 50_000.0 {
        return;
    }
    let steps = (length / 0.5).ceil().max(1.0) as usize;
    let radius = half.ceil() as i32;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let cx = (a.0 + (b.0 - a.0) * t).round() as i32;
        let cy = (a.1 + (b.1 - a.1) * t).round() as i32;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if (dx * dx + dy * dy) as f32 <= half * half {
                    let x = cx + dx;
                    let y = cy + dy;
                    if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height {
                        pixels[y as usize * width + x as usize] = color;
                    }
                }
            }
        }
    }
}

fn point_in_polygon(point: (f32, f32), polygon: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = polygon.len() - 1;
    for i in 0..polygon.len() {
        let (xi, yi) = polygon[i];
        let (xj, yj) = polygon[j];
        if (yi > point.1) != (yj > point.1) && point.0 < (xj - xi) * (point.1 - yi) / (yj - yi) + xi
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = start + tag[start..].find('"')?;
    Some(&tag[start..end])
}

fn number(tag: &str, name: &str) -> Option<f32> {
    attr(tag, name)?.trim().parse().ok()
}

fn parse_color(value: &str) -> Option<eframe::egui::Color32> {
    let value = value.trim();
    if value.is_empty() || value == "none" || value.starts_with("url(") {
        return None;
    }
    if let Some(hex) = value.strip_prefix('#') {
        let parse = |text: &str| u8::from_str_radix(text, 16).ok();
        return match hex.len() {
            3 => Some(eframe::egui::Color32::from_rgb(
                parse(&hex[0..1])? * 17,
                parse(&hex[1..2])? * 17,
                parse(&hex[2..3])? * 17,
            )),
            6 => Some(eframe::egui::Color32::from_rgb(
                parse(&hex[0..2])?,
                parse(&hex[2..4])?,
                parse(&hex[4..6])?,
            )),
            _ => None,
        };
    }
    match value {
        "white" => Some(eframe::egui::Color32::WHITE),
        "black" => Some(eframe::egui::Color32::BLACK),
        _ => None,
    }
}

fn viewbox(text: &str) -> Option<(f32, f32)> {
    let end = text.find('>')?;
    let value = attr(&text[..end], "viewBox")?;
    let parts: Vec<f32> = value
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    match parts.as_slice() {
        [_, _, width, height, ..] if *width > 0.0 && *height > 0.0 => Some((*width, *height)),
        _ => None,
    }
}

/// Titik absolut dari path SVG. Kurva memakai titik akhirnya; cukup untuk
/// ilustrasi berbidang datar pada desain ini.
fn parse_path(d: &str) -> Vec<(f32, f32)> {
    let mut points = Vec::new();
    let mut current = (0.0f32, 0.0f32);
    let mut numbers: Vec<f32> = Vec::new();
    let mut operation = ' ';
    let mut buffer = String::new();

    fn flush(
        operation: char,
        numbers: &mut Vec<f32>,
        current: &mut (f32, f32),
        points: &mut Vec<(f32, f32)>,
    ) {
        match operation {
            'M' | 'L' | 'T' => {
                for pair in numbers.chunks(2) {
                    if let [x, y] = pair {
                        *current = (*x, *y);
                        points.push(*current);
                    }
                }
            }
            'H' => {
                for x in numbers.iter() {
                    *current = (*x, current.1);
                    points.push(*current);
                }
            }
            'V' => {
                for y in numbers.iter() {
                    *current = (current.0, *y);
                    points.push(*current);
                }
            }
            'C' | 'S' | 'Q' | 'A' => {
                if numbers.len() >= 2 {
                    *current = (numbers[numbers.len() - 2], numbers[numbers.len() - 1]);
                    points.push(*current);
                }
            }
            _ => {}
        }
        numbers.clear();
    }

    fn take(buffer: &mut String, numbers: &mut Vec<f32>) {
        if let Ok(value) = buffer.parse::<f32>() {
            numbers.push(value);
        }
        buffer.clear();
    }

    for character in d.chars() {
        match character {
            'M' | 'L' | 'H' | 'V' | 'C' | 'S' | 'Q' | 'T' | 'A' | 'Z' | 'z' => {
                take(&mut buffer, &mut numbers);
                if !numbers.is_empty() {
                    flush(operation, &mut numbers, &mut current, &mut points);
                }
                operation = character;
            }
            '-' | '+' => {
                take(&mut buffer, &mut numbers);
                buffer.push(character);
            }
            '.' => buffer.push(character),
            digit if digit.is_ascii_digit() => buffer.push(digit),
            ' ' | ',' | '\t' | '\r' | '\n' => take(&mut buffer, &mut numbers),
            _ => {}
        }
    }
    take(&mut buffer, &mut numbers);
    if !numbers.is_empty() {
        flush(operation, &mut numbers, &mut current, &mut points);
    }
    points
}

fn transform_offset(tag: &str) -> (f32, f32) {
    let Some(value) = attr(tag, "transform") else {
        return (0.0, 0.0);
    };
    let inner = |name: &str| -> Option<Vec<f32>> {
        let body = value.strip_prefix(name)?.strip_suffix(')')?;
        Some(
            body.split(|c: char| c.is_whitespace() || c == ',')
                .filter_map(|v| v.parse().ok())
                .collect(),
        )
    };
    if let Some(numbers) = inner("matrix(") {
        if numbers.len() == 6 {
            return (numbers[4], numbers[5]);
        }
    }
    if let Some(numbers) = inner("translate(") {
        return (
            numbers.first().copied().unwrap_or(0.0),
            numbers.get(1).copied().unwrap_or(0.0),
        );
    }
    (0.0, 0.0)
}

/// Gambar SVG menjadi `ColorImage`.
pub fn render_svg(bytes: &[u8]) -> Option<ColorImage> {
    let text = std::str::from_utf8(bytes).ok()?;
    let (view_width, view_height) = viewbox(text)?;
    let width = (view_width * SCALE).round() as usize;
    let height = (view_height * SCALE).round() as usize;
    if width == 0 || height == 0 || width * height > 16_000_000 {
        return None;
    }
    let mut pixels = vec![eframe::egui::Color32::TRANSPARENT; width * height];
    if let Some(rect) = text.split("<rect").nth(1) {
        let tag = &rect[..rect.find('>').unwrap_or(rect.len())];
        if let Some(fill) = attr(tag, "fill").and_then(parse_color) {
            if number(tag, "width").is_some_and(|value| value >= view_width - 1.0) {
                pixels.fill(fill);
            }
        }
    }

    let mut index = 0;
    let mut opacity = 1.0f32;
    let mut offset = (0.0f32, 0.0f32);
    let mut groups: Vec<(f32, (f32, f32))> = Vec::new();
    while index < text.len() {
        let Some(open) = text[index..].find('<').map(|value| value + index) else {
            break;
        };
        let Some(close) = text[open..].find('>').map(|value| value + open) else {
            break;
        };
        let tag = &text[open + 1..close];
        let closing = tag.starts_with('/');
        let name = tag
            .trim_start_matches('/')
            .trim_end_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        if closing {
            if name == "g" {
                if let Some((saved_opacity, saved_offset)) = groups.pop() {
                    opacity = saved_opacity;
                    offset = saved_offset;
                }
            }
            index = close + 1;
            continue;
        }
        match name {
            "g" => {
                groups.push((opacity, offset));
                let (dx, dy) = transform_offset(tag);
                offset = (offset.0 + dx, offset.1 + dy);
                opacity *= number(tag, "opacity").unwrap_or(1.0);
            }
            "path" => {
                if let Some(d) = attr(tag, "d") {
                    let (dx, dy) = transform_offset(tag);
                    let points = parse_path(d)
                        .into_iter()
                        .map(|(x, y)| ((x + offset.0 + dx) * SCALE, (y + offset.1 + dy) * SCALE))
                        .collect();
                    Shape {
                        points,
                        fill: attr(tag, "fill").and_then(parse_color),
                        stroke: attr(tag, "stroke")
                            .and_then(parse_color)
                            .map(|color| (color, number(tag, "stroke-width").unwrap_or(1.0))),
                        closed: d.contains('Z') || d.contains('z'),
                        autoclose: false,
                        opacity: opacity * number(tag, "opacity").unwrap_or(1.0),
                    }
                    .paint(&mut pixels, width, height);
                }
            }
            "rect" => {
                if let (Some(x), Some(y), Some(rect_width), Some(rect_height)) = (
                    number(tag, "x"),
                    number(tag, "y"),
                    number(tag, "width"),
                    number(tag, "height"),
                ) {
                    if rect_width > 0.0 && rect_height > 0.0 {
                        let (dx, dy) = transform_offset(tag);
                        let (x, y, rect_width, rect_height) = (
                            (x + offset.0 + dx) * SCALE,
                            (y + offset.1 + dy) * SCALE,
                            rect_width * SCALE,
                            rect_height * SCALE,
                        );
                        Shape {
                            points: vec![
                                (x, y),
                                (x + rect_width, y),
                                (x + rect_width, y + rect_height),
                                (x, y + rect_height),
                            ],
                            fill: attr(tag, "fill").and_then(parse_color),
                            stroke: attr(tag, "stroke")
                                .and_then(parse_color)
                                .map(|color| (color, number(tag, "stroke-width").unwrap_or(1.0))),
                            closed: true,
                            autoclose: true,
                            opacity,
                        }
                        .paint(&mut pixels, width, height);
                    }
                }
            }
            "circle" => {
                if let (Some(cx), Some(cy), Some(radius)) =
                    (number(tag, "cx"), number(tag, "cy"), number(tag, "r"))
                {
                    let (dx, dy) = transform_offset(tag);
                    let (cx, cy, radius) = (
                        (cx + offset.0 + dx) * SCALE,
                        (cy + offset.1 + dy) * SCALE,
                        radius * SCALE,
                    );
                    let steps = 64;
                    let points: Vec<(f32, f32)> = (0..steps)
                        .map(|step| {
                            let angle = step as f32 / steps as f32 * std::f32::consts::TAU;
                            (cx + radius * angle.cos(), cy + radius * angle.sin())
                        })
                        .collect();
                    if let Some(fill) = attr(tag, "fill").and_then(parse_color) {
                        Shape {
                            points: points.clone(),
                            fill: Some(fill),
                            stroke: None,
                            closed: true,
                            autoclose: true,
                            opacity,
                        }
                        .paint(&mut pixels, width, height);
                    }
                    if let Some(stroke) = attr(tag, "stroke").and_then(parse_color) {
                        Shape {
                            points,
                            fill: None,
                            stroke: Some((stroke, number(tag, "stroke-width").unwrap_or(1.0))),
                            closed: true,
                            autoclose: true,
                            opacity,
                        }
                        .paint(&mut pixels, width, height);
                    }
                }
            }
            _ => {}
        }
        index = close + 1;
    }
    Some(ColorImage {
        size: [width, height],
        pixels,
        source_size: eframe::egui::Vec2::new(view_width, view_height),
    })
}

/// Gambar modul QR sebagai citra persegi dengan margin.
pub fn render_qr(text: &str, side_px: usize) -> Option<ColorImage> {
    use qrcode::QrCode;
    let code = QrCode::new(text.as_bytes()).ok()?;
    let modules = code.width();
    let margin = (side_px / 20).max(4);
    let module = ((side_px - margin * 2) / modules.max(1)).max(1);
    let size = module * modules + margin * 2;
    let mut pixels = vec![eframe::egui::Color32::WHITE; size * size];
    let dark = eframe::egui::Color32::from_rgb(12, 20, 32);
    for y in 0..modules {
        for x in 0..modules {
            if code[(x, y)] == qrcode::Color::Dark {
                for py in 0..module {
                    for px in 0..module {
                        let ix = margin + x * module + px;
                        let iy = margin + y * module + py;
                        pixels[iy * size + ix] = dark;
                    }
                }
            }
        }
    }
    Some(ColorImage {
        size: [size, size],
        pixels,
        source_size: eframe::egui::Vec2::splat(size as f32),
    })
}

// ---------------------------------------------------------------------------
// Cache tekstur UI
// ---------------------------------------------------------------------------

/// Tekstur aset yang dimuat sekali untuk UI.
#[derive(Default)]
pub struct Images {
    handles: HashMap<String, TextureHandle>,
    missing: HashSet<String>,
    qr: Option<(String, TextureHandle)>,
}

impl Images {
    pub fn get(&mut self, ctx: &Context, name: &str) -> Option<&TextureHandle> {
        if self.handles.contains_key(name) {
            return self.handles.get(name);
        }
        if self.missing.contains(name) {
            return None;
        }
        match load_image(name) {
            Some(image) => {
                let handle =
                    ctx.load_texture(format!("asset:{name}"), image, TextureOptions::LINEAR);
                self.handles.insert(name.to_string(), handle);
                self.handles.get(name)
            }
            None => {
                self.missing.insert(name.to_string());
                None
            }
        }
    }

    /// QRIS untuk teks tertentu; dibuat sekali per perubahan teks.
    pub fn qr(&mut self, ctx: &Context, text: &str) -> Option<&TextureHandle> {
        let needs_new = match &self.qr {
            Some((cached, _)) => cached != text,
            None => true,
        };
        if needs_new {
            let image = render_qr(text, crate::defs::QRIS_PX)?;
            let handle = ctx.load_texture("qris", image, TextureOptions::NEAREST);
            self.qr = Some((text.to_string(), handle));
        }
        self.qr.as_ref().map(|(_, handle)| handle)
    }
}
