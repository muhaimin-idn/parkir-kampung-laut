use std::{
    io::Cursor,
    process::Command,
    sync::mpsc::{self, Receiver, TryRecvError},
};

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};

#[derive(Default)]
pub(super) struct Snapshot {
    url: String,
    doc: Option<u64>,
    pending: Option<Receiver<Option<ColorImage>>>,
    texture: Option<TextureHandle>,
}

impl Snapshot {
    pub fn frame(
        &mut self,
        ctx: &Context,
        url: Option<&str>,
        doc: Option<u64>,
    ) -> (Option<&TextureHandle>, &'static str) {
        let url = url.unwrap_or_default();
        if self.url != url || self.doc != doc {
            *self = Self {
                url: url.into(),
                doc,
                ..Default::default()
            };
            if url.starts_with("https://") || url.starts_with("http://") {
                let (tx, rx) = mpsc::channel();
                self.pending = Some(rx);
                let source = url.to_owned();
                std::thread::spawn(move || {
                    let _ = tx.send(download(&source));
                });
            }
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Some(image)) => {
                    self.texture =
                        Some(ctx.load_texture("foto-masuk", image, TextureOptions::LINEAR));
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => return (None, "Memuat foto masuk…"),
                _ => self.pending = None,
            }
        }
        let message = if url.is_empty() {
            "Foto masuk belum tersedia"
        } else {
            "Foto tidak dapat dimuat"
        };
        (self.texture.as_ref(), message)
    }
}

fn download(url: &str) -> Option<ColorImage> {
    let response = Command::new("curl")
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--globoff",
            "--proto",
            "=https,http",
            "--max-time",
            "8",
            "--max-filesize",
            "8388608",
            "--",
            url,
        ])
        .output()
        .ok()?;
    if !response.status.success() {
        return None;
    }
    let mut reader =
        image::ImageReader::with_format(Cursor::new(response.stdout), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 << 20);
    reader.limits(limits);
    let photo = reader.decode().ok()?.thumbnail(960, 720).into_rgb8();
    Some(ColorImage::from_rgb(
        [photo.width() as usize, photo.height() as usize],
        &photo,
    ))
}
