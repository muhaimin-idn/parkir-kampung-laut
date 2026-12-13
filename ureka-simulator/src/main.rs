#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod port;

use eframe::egui::{self, Color32, RichText};
use port::Connection;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::time::Duration;

const INPUTS: [&str; 4] = [
    "Kendaraan di loop",
    "Gerbang siap",
    "Loop mobil",
    "Loop bus",
];

#[derive(Default)]
struct Decoder(Vec<u8>);

impl Decoder {
    fn push(&mut self, byte: u8) -> Option<String> {
        if byte == b'*' {
            self.0.clear();
            self.0.push(byte);
        } else if !self.0.is_empty() {
            self.0.push(byte);
            if byte == b'#' {
                return String::from_utf8(std::mem::take(&mut self.0)).ok();
            }
            if self.0.len() >= 64 {
                self.0.clear();
            }
        }
        None
    }
}

/// Terapkan perintah palang ke simulasi: OUT1 berubah dan IN2 mengikuti
/// kondisi palang (OFF saat terbuka, ON saat tertutup/siap).
fn apply_output_command(command: &str, inputs: &mut [bool; 4]) -> Option<bool> {
    match command {
        "*OPEN1#" => {
            inputs[1] = false;
            Some(true)
        }
        "*CLOSE1#" => {
            inputs[1] = true;
            Some(false)
        }
        _ => None,
    }
}

struct Panel {
    link: Option<Connection>,
    com: String,
    inputs: [bool; 4],
    output: Option<bool>,
    decoder: Decoder,
    log: VecDeque<String>,
    error: String,
}

impl Panel {
    fn new() -> Self {
        let mut panel = Self {
            link: None,
            com: String::new(),
            inputs: [false, true, false, false],
            output: None,
            decoder: Decoder::default(),
            log: VecDeque::new(),
            error: String::new(),
        };
        if cfg!(unix) {
            panel.connect();
        }
        panel
    }

    fn connect(&mut self) {
        self.decoder = Decoder::default();
        self.output = None;
        match Connection::open(&self.com) {
            Ok(link) => {
                self.error.clear();
                self.link = Some(link);
            }
            Err(error) => self.error = error,
        }
    }

    fn note(&mut self, text: String) {
        if self.log.len() == 100 {
            self.log.pop_front();
        }
        self.log.push_back(text);
    }

    fn send(&mut self, message: String) -> io::Result<()> {
        if let Some(link) = self.link.as_mut() {
            link.port.write_all(message.as_bytes())?;
            self.note(format!("TX  {message}"));
        }
        Ok(())
    }

    fn poll(&mut self) -> io::Result<()> {
        let Some(link) = self.link.as_mut() else {
            return Ok(());
        };
        let mut buf = [0; 512];
        let count = match link.port.read(&mut buf) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return Ok(())
            }
            other => other?,
        };
        for &byte in &buf[..count] {
            if let Some(cmd) = self.decoder.push(byte) {
                self.note(format!("RX  {cmd}"));
                match cmd.as_str() {
                    "*STATUS#" => {
                        let input_bits: String = self
                            .inputs
                            .iter()
                            .map(|&on| if on { '1' } else { '0' })
                            .collect();
                        // Empat input diikuti lima output, sesuai format Ureka
                        // sebenarnya: IN1..IN4, OUT1..OUT5.
                        let output_bits = format!(
                            "{}0000",
                            if self.output.unwrap_or(false) { '1' } else { '0' }
                        );
                        self.send(format!("*STAT{input_bits}{output_bits}#"))?;
                    }
                    // Palang terbuka: IN2 ikut OFF dan checkboxnya hilang.
                    "*OPEN1#" => {
                        self.output = apply_output_command(cmd.as_str(), &mut self.inputs);
                        let _ = self.send("*IN2OFF#".to_string());
                    }
                    // Palang tertutup/siap: IN2 ON dan checkboxnya muncul lagi.
                    "*CLOSE1#" => {
                        self.output = apply_output_command(cmd.as_str(), &mut self.inputs);
                        let _ = self.send("*IN2ON#".to_string());
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn disconnect_error(&mut self, error: io::Error) {
        self.link = None;
        self.error = error.to_string();
    }
}

impl eframe::App for Panel {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Err(e) = self.poll() {
            self.disconnect_error(e);
        }
        ctx.request_repaint_after(Duration::from_millis(30));
        egui::CentralPanel::default().show(ctx, |ui| {
            let green = Color32::from_rgb(96, 231, 190);
            ui.heading("UREKA  /  Simulator Pengendali");
            ui.separator();
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.strong("SERIAL   ·   9600 baud   ·   8N1");
                if let Some(link) = &self.link {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(green, "● Aktif");
                        ui.monospace(&link.label);
                        if ui.button("Salin port").clicked() { ctx.copy_text(link.label.clone()); }
                    });
                    if ui.button("Putuskan").clicked() { self.link = None; }
                } else {
                    #[cfg(windows)] {
                        ui.label("Port simulator pada pasangan COM virtual:");
                        ui.text_edit_singleline(&mut self.com);
                    }
                    if ui.button("Sambungkan").clicked() { self.connect(); }
                }
                if !self.error.is_empty() { ui.colored_label(Color32::LIGHT_RED, &self.error); }
                ui.label(if cfg!(windows) { "Terminal parkir memakai port COM pasangannya." }
                    else { "Salin path ini ke Pengaturan → Perangkat → Port serial Ureka di terminal parkir." });
            });
            ui.add_space(8.0);
            ui.strong("MASUKAN SENSOR");
            for (i, label) in INPUTS.iter().enumerate() {
                let on = self.inputs[i];
                ui.horizontal(|ui| {
                    ui.colored_label(if on { green } else { Color32::GRAY }, if on { "● ON " } else { "○ OFF" });
                    ui.monospace(format!("IN{}", i + 1));
                    if ui.checkbox(&mut self.inputs[i], *label).changed() {
                        let state = if self.inputs[i] { "ON" } else { "OFF" };
                        if let Err(e) = self.send(format!("*IN{}{state}#", i + 1)) { self.disconnect_error(e); }
                    }
                });
            }
            ui.separator();
            ui.label(RichText::new(match self.output {
                Some(true) => "OUT1   ●   OPEN1", Some(false) => "OUT1   ●   CLOSE1",
                None => "OUT1   ○   Belum ada perintah",
            }).monospace().color(green));
            ui.separator();
            ui.horizontal(|ui| { ui.strong("MONITOR RX / TX"); if ui.small_button("Bersihkan").clicked() { self.log.clear(); } });
            egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                for line in &self.log { ui.monospace(line); }
            });
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([680., 560.])
            .with_min_inner_size([480., 440.]),
        ..Default::default()
    };
    eframe::run_native(
        "Ureka Simulator",
        options,
        Box::new(|_| Ok(Box::new(Panel::new()))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_clears_input_two_checklist() {
        let mut inputs = [false, true, false, false];
        assert_eq!(apply_output_command("*OPEN1#", &mut inputs), Some(true));
        assert!(!inputs[1], "IN2 harus OFF saat palang terbuka");
    }

    #[test]
    fn close_restores_input_two_checklist() {
        let mut inputs = [false, false, false, false];
        assert_eq!(apply_output_command("*CLOSE1#", &mut inputs), Some(false));
        assert!(inputs[1], "IN2 harus ON saat palang tertutup/siap");
    }
}
