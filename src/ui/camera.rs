use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};

const WIDTH: usize = 640;
const HEIGHT: usize = 480;

pub(super) fn valid_source(source: &str) -> bool {
    source.is_empty()
        || ["rtsp://", "rtsps://"].iter().any(|prefix| {
            source.strip_prefix(prefix).is_some_and(|rest| {
                !rest.is_empty() && !rest.starts_with('/') && !rest.chars().any(char::is_whitespace)
            })
        })
}

pub(super) struct Stream {
    child: Child,
    pub(super) frames: Receiver<ColorImage>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Stream {
    fn open(source: &str) -> std::io::Result<Self> {
        let mut command = Command::new("ffmpeg");
        command.args([
            "-rtsp_transport",
            "tcp",
            "-timeout",
            "5000000",
            "-i",
            source,
        ]);
        Self::decode_stretched(command, WIDTH, HEIGHT, 10)
    }

    pub(super) fn decode(
        command: Command,
        width: usize,
        height: usize,
        fps: u32,
    ) -> std::io::Result<Self> {
        let filter = format!("fps={fps},scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2");
        Self::decode_with_filter(command, width, height, &filter)
    }

    /// Decode dengan ukuran tepat; rasio gambar direntangkan memenuhi frame.
    pub(super) fn decode_stretched(
        command: Command,
        width: usize,
        height: usize,
        fps: u32,
    ) -> std::io::Result<Self> {
        let filter = format!("fps={fps},scale={width}:{height}");
        Self::decode_with_filter(command, width, height, &filter)
    }

    fn decode_with_filter(
        mut command: Command,
        width: usize,
        height: usize,
        filter: &str,
    ) -> std::io::Result<Self> {
        let mut child = command
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-map",
                "0:v:0",
                "-an",
                "-vf",
                filter,
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut output = child.stdout.take().expect("stdout piped");
        let (sender, frames) = sync_channel(1);
        std::thread::spawn(move || {
            let mut bytes = vec![0; width * height * 3];
            while output.read_exact(&mut bytes).is_ok() {
                let image = ColorImage::from_rgb([width, height], &bytes);
                if sender.send(image).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, frames })
    }
}

#[derive(Default)]
pub(super) struct Camera {
    stream: Option<Stream>,
    texture: Option<TextureHandle>,
    retry: Option<Instant>,
    pub(super) status: &'static str,
}

impl Camera {
    pub(super) fn frame(&mut self, ctx: &Context, source: &str) -> Option<&TextureHandle> {
        if source.is_empty() {
            self.status = "Sumber RTSP belum diatur";
            return None;
        }
        if !valid_source(source) {
            self.status = "Alamat RTSP tidak valid";
            return None;
        }
        if self.stream.is_none() {
            if self.retry.is_some_and(|due| Instant::now() < due) {
                return None;
            }
            match Stream::open(source) {
                Ok(stream) => {
                    self.stream = Some(stream);
                    self.status = "Menghubungkan kamera…";
                }
                Err(_) => {
                    self.status = "FFmpeg tidak dapat dijalankan";
                    self.retry = Some(Instant::now() + Duration::from_secs(5));
                    return None;
                }
            }
        }
        match self.stream.as_ref()?.frames.try_recv() {
            Ok(image) => match &mut self.texture {
                Some(texture) => texture.set(image, TextureOptions::LINEAR),
                None => {
                    self.texture =
                        Some(ctx.load_texture("kamera-masuk", image, TextureOptions::LINEAR))
                }
            },
            Err(TryRecvError::Disconnected) => {
                self.stream = None;
                self.texture = None;
                self.status = "Kamera terputus · mencoba kembali";
                self.retry = Some(Instant::now() + Duration::from_secs(5));
            }
            Err(TryRecvError::Empty) => {}
        }
        self.texture.as_ref()
    }
}
