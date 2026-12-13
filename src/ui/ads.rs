use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use eframe::egui::{self, Context, TextureHandle, TextureOptions};

use super::camera::Stream;

const FPS: u32 = 24;

#[derive(Default)]
pub(super) struct PlaylistPlayer {
    stream: Option<Stream>,
    audio: Option<Child>,
    texture: Option<TextureHandle>,
    clip: usize,
    frames_shown: u64,
    failures: usize,
    started: Option<Instant>,
    received_frame: bool,
    restore_window: bool,
}

impl PlaylistPlayer {
    fn close_clip(&mut self) {
        self.stream = None;
        if let Some(mut audio) = self.audio.take() {
            let _ = audio.kill();
            let _ = audio.wait();
        }
    }

    pub fn pause(&mut self, ctx: &Context) {
        if self.restore_window {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        self.restore_window = false;
        self.close_clip();
        self.texture = None;
        self.failures = 0;
    }

    pub fn rewind_playlist(&mut self) {
        self.clip = 0;
        self.frames_shown = 0;
    }

    fn advance(&mut self, count: usize) {
        self.clip = (self.clip + 1) % count;
        self.frames_shown = 0;
    }

    pub fn show(&mut self, ui: &egui::Ui, files: &[String], sound: bool) -> bool {
        self.show_at(ui, files, sound, None)
    }

    /// Putar iklan di area tertentu tanpa mengubah window menjadi fullscreen.
    pub fn show_inframe(&mut self, ui: &egui::Ui, files: &[String], sound: bool, area: egui::Rect) -> bool {
        self.show_at(ui, files, sound, Some(area))
    }

    fn show_at(&mut self, ui: &egui::Ui, files: &[String], sound: bool, target: Option<egui::Rect>) -> bool {
        if files.is_empty() || self.failures >= files.len() {
            if self.restore_window {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                self.restore_window = false;
            }
            self.texture = None;
            return false;
        }
        if self.stream.is_none() {
            let path = Path::new(&files[self.clip % files.len()]);
            let Ok(path) = path.canonicalize() else {
                self.failures += 1;
                self.advance(files.len());
                return false;
            };
            if !path.is_file()
                || !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
            {
                self.failures += 1;
                self.advance(files.len());
                return false;
            }
            let mut command = Command::new("ffmpeg");
            let offset = format!("{:.6}", self.frames_shown as f64 / f64::from(FPS));
            command.args(["-ss", &offset]);
            command
                .args(["-re", "-protocol_whitelist", "file", "-f", "mov", "-i"])
                .arg(&path);
            let Ok(stream) = Stream::decode(command, 1280, 720, FPS) else {
                self.failures += 1;
                self.advance(files.len());
                return false;
            };
            self.stream = Some(stream);
            self.started = Some(Instant::now());
            self.received_frame = false;
            if sound {
                self.audio = Command::new("ffplay")
                    .args(["-ss", &offset])
                    .args([
                        "-nodisp",
                        "-autoexit",
                        "-vn",
                        "-protocol_whitelist",
                        "file",
                        "-f",
                        "mov",
                        "-i",
                    ])
                    .arg(path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok();
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(32));
        match self.stream.as_ref().unwrap().frames.try_recv() {
            Ok(image) => {
                self.frames_shown += 1;
                self.received_frame = true;
                self.failures = 0;
                if let Some(texture) = &mut self.texture {
                    texture.set(image, TextureOptions::LINEAR);
                } else {
                    self.texture = Some(ui.ctx().load_texture(
                        "iklan-video",
                        image,
                        TextureOptions::LINEAR,
                    ));
                    if target.is_none()
                        && !ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false))
                    {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                        self.restore_window = true;
                    }
                }
            }
            Err(TryRecvError::Empty)
                if self.received_frame
                    || self.started.unwrap().elapsed() < Duration::from_secs(5) => {}
            Err(_) => {
                self.close_clip();
                if !self.received_frame && self.frames_shown == 0 {
                    self.failures += 1;
                }
                self.advance(files.len());
            }
        }
        let Some(texture) = &self.texture else {
            return false;
        };
        let screen = target.unwrap_or_else(|| ui.max_rect());
        let size = texture.size_vec2();
        let scale = (screen.width() / size.x).min(screen.height() / size.y);
        let area = egui::Rect::from_center_size(screen.center(), size * scale);
        ui.painter().rect_filled(screen, 16.0, egui::Color32::BLACK);
        ui.painter().image(
            texture.id(),
            area,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        true
    }
}

impl Drop for PlaylistPlayer {
    fn drop(&mut self) {
        self.close_clip();
    }
}
