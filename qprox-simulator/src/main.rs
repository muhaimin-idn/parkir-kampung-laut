#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod port;

use eframe::egui::{self, Color32};
use port::Connection;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::time::Duration;

const DLE: u8 = 0x10;
const STX: u8 = 0x02;
const ETX: u8 = 0x03;

#[derive(Clone, Copy, PartialEq)]
enum Response {
    Ok,
    PayAck,
    Timeout,
    NoPsam,
    Expired,
    WrongCard,
    Unsupported,
    Completion,
    InsufficientFund,
    Error,
    MemoryError,
    ValidationA0,
    ValidationA1,
    ValidationA2,
}

impl Response {
    fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::PayAck => "8001 · Card tidak mendukung payment",
            Self::Timeout => "8004 · Timeout",
            Self::NoPsam => "8021 · PSAM tidak tersedia",
            Self::Expired => "Expired",
            Self::WrongCard => "804B · Wrong card",
            Self::Unsupported => "Unsupported",
            Self::Completion => "8054 · Transaction belum selesai",
            Self::InsufficientFund => "804F · Saldo tidak cukup",
            Self::Error => "Error",
            Self::MemoryError => "80FE · Memory error",
            Self::ValidationA0 => "90A0 · Validation error",
            Self::ValidationA1 => "90A1 · Validation error",
            Self::ValidationA2 => "90A2 · Validation error",
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Ok => "0000",
            Self::PayAck => "8001",
            Self::Timeout => "8004",
            Self::NoPsam => "8021",
            Self::Expired => "804A",
            Self::WrongCard => "804B",
            Self::Unsupported => "804D",
            Self::Completion => "8054",
            Self::InsufficientFund => "804F",
            Self::Error => "80FD",
            Self::MemoryError => "80FE",
            Self::ValidationA0 => "90A0",
            Self::ValidationA1 => "90A1",
            Self::ValidationA2 => "90A2",
        }
    }
}

#[derive(Clone)]
struct Card {
    bank: String,
    card_type: String,
    uid: String,
    card_number: String,
    balance: String,
}

impl Card {
    fn new(bank: &str, uid: &str, card_number: &str, balance: &str) -> Result<Self, String> {
        let card_type = match bank {
            "BCA" => "01",
            "MANDIRI" => "02",
            "BNI" => "03",
            "BRI" => "04",
            _ => return Err("Bank harus BCA, MANDIRI, BNI, atau BRI".into()),
        };
        let uid = uid.trim().to_uppercase();
        if uid.len() != 14 || !uid.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("UID harus tepat 14 digit hex".into());
        }
        let card_number = card_number.trim().to_string();
        if card_number.len() != 16 || !card_number.chars().all(|c| c.is_ascii_digit()) {
            return Err("Card Number harus tepat 16 digit angka".into());
        }
        let balance = balance.trim();
        if balance.is_empty() || balance.len() > 10 || !balance.chars().all(|c| c.is_ascii_digit())
        {
            return Err("Balance harus angka maksimal 10 digit".into());
        }
        Ok(Self {
            bank: bank.into(),
            card_type: card_type.into(),
            uid,
            card_number,
            balance: format!("{:0>10}", balance),
        })
    }
}

fn unescape(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        out.push(data[i]);
        if data[i] == DLE && i + 1 < data.len() && data[i + 1] == DLE {
            i += 1;
        }
        i += 1;
    }
    out
}

fn frame(body: &[u8]) -> Vec<u8> {
    let mut payload = body.to_vec();
    payload.push(payload.iter().fold(0u8, |acc, byte| acc ^ byte));
    let mut out = vec![DLE, STX];
    for byte in payload {
        out.push(byte);
        if byte == DLE {
            out.push(DLE);
        }
    }
    out.extend([DLE, ETX]);
    out
}

struct Decoder {
    buf: Vec<u8>,
}

struct PendingRequest {
    body: Vec<u8>,
    command: u8,
    amount: u64,
}
impl Decoder {
    fn push(&mut self, byte: u8) -> Option<Vec<u8>> {
        if self.buf.is_empty() {
            if byte == DLE {
                self.buf.push(byte);
            }
            return None;
        }
        self.buf.push(byte);
        if self.buf.len() >= 4 && byte == ETX && self.buf[self.buf.len() - 2] == DLE {
            let body = unescape(&self.buf[2..self.buf.len() - 2]);
            self.buf.clear();
            return Some(body);
        }
        if self.buf.len() > 1024 {
            self.buf.clear();
        }
        None
    }
}

struct Panel {
    link: Option<Connection>,
    decoder: Decoder,
    log: VecDeque<String>,
    error: String,
    inventory: Vec<Card>,
    selected: usize,
    bank: usize,
    uid: String,
    card_number: String,
    balance: String,
    add_card_open: bool,
    timeout_ms: u64,
    pending_since: Option<std::time::Instant>,
    response: Response,
    pending: Option<PendingRequest>,
    status: String,
}

impl Panel {
    fn new() -> Self {
        let mut panel = Self {
            link: None,
            decoder: Decoder { buf: Vec::new() },
            log: VecDeque::new(),
            error: String::new(),
            inventory: vec![
                Card::new("BNI", "0000002FD0D590", "7546130000056003", "1977458").unwrap(),
            ],
            selected: 0,
            bank: 0,
            uid: String::new(),
            card_number: String::new(),
            balance: String::new(),
            add_card_open: false,
            timeout_ms: 15_000,
            pending_since: None,
            response: Response::Ok,
            pending: None,
            status: "Menunggu request dari terminal".into(),
        };
        panel.connect();
        panel
    }
    fn connect(&mut self) {
        match Connection::open() {
            Ok(link) => {
                self.error.clear();
                self.link = Some(link);
            }
            Err(error) => self.error = error,
        }
    }
    fn note(&mut self, text: String) {
        if self.log.len() >= 200 {
            self.log.pop_front();
        }
        self.log.push_back(text);
    }
    fn send(&mut self, bytes: Vec<u8>) {
        if let Some(link) = self.link.as_mut() {
            if let Err(error) = link.port.write_all(&bytes) {
                self.error = error.to_string();
                return;
            }
            self.note(format!("TX  {}", hex(&bytes)));
        }
    }
    fn response(
        &self,
        request: &[u8],
        command: u8,
        card: &Card,
        forced_status: Option<String>,
    ) -> Vec<u8> {
        let mut body = if request.len() >= 9 {
            request[..9].to_vec()
        } else {
            vec![0x08, 0, 2, 0, 0, 0, 0, 0, 0]
        };
        let status = forced_status.unwrap_or_else(|| self.response.code().to_string());
        let status_only = status.len() >= 4 && status != "0000" && !status.starts_with("804F");
        let data = if command == 0x47 {
            b"00FF".to_vec()
        } else if status.starts_with("804F") {
            if status.len() == 4 {
                format!("{status}{}", card.balance).into_bytes()
            } else {
                status.into_bytes()
            }
        } else if status_only {
            status.into_bytes()
        } else {
            match command {
            0x75 => format!("{}{}{}", status, card.card_type, card.uid).into_bytes(),
            0x42 => format!(
                "{}{}{}{}{}",
                status, card.card_type, card.balance, card.card_number, card.uid
            )
            .into_bytes(),
            0x43 | 0x45 => format!(
                "{}{}{}{}{}{}{}{}{}",
                status,
                card.card_type,
                "00000000",
                "000000000000000",
                card.card_number,
                "20261130120000",
                "0000000000",
                card.balance,
                card.balance
            )
            .into_bytes(),
            0x76 | 0x52 | 0x57 => status.into_bytes(),
            _ => b"90A0".to_vec(),
            }
        };
        body[2] = 2;
        body[8] = (1 + data.len()) as u8;
        body.push(command);
        body.extend(data);
        frame(&body)
    }
    fn poll(&mut self) {
        if self.pending.is_some()
            && self
                .pending_since
                .is_some_and(|since| since.elapsed() >= Duration::from_millis(self.timeout_ms))
        {
            if let Some(request) = self.pending.take() {
                let card = self
                    .inventory
                    .get(self.selected)
                    .or_else(|| self.inventory.first())
                    .cloned();
                if let Some(card) = card {
                    let response =
                        self.response(&request.body, request.command, &card, Some("8004".into()));
                    self.send(response);
                }
                self.pending_since = None;
                self.status = format!(
                    "Timeout {} ms · response 8004 dikirim · menunggu request berikutnya",
                    self.timeout_ms
                );
            }
        }
        let mut buf = [0; 512];
        let count = {
            let Some(link) = self.link.as_mut() else {
                return;
            };
            let Ok(count) = link.port.read(&mut buf) else {
                return;
            };
            count
        };
        for byte in &buf[..count] {
            if let Some(body) = self.decoder.push(*byte) {
                self.note(format!("RX  {}", hex(&frame(&body))));
                let command = body.get(9).copied().unwrap_or_default();
                let amount = if command == 0x43 {
                    String::from_utf8_lossy(body.get(10..20).unwrap_or_default())
                        .parse()
                        .unwrap_or(0)
                } else {
                    0
                };
                if command == 0x47 {
                    let card = self
                        .inventory
                        .get(self.selected)
                        .or_else(|| self.inventory.first())
                        .cloned();
                    if let Some(card) = card {
                        self.send(self.response(&body, command, &card, Some("00FF".into())));
                    }
                    self.pending = None;
                    self.pending_since = None;
                    self.status = "CMD 47 diterima · response 00FF dikirim".into();
                    continue;
                }
                self.pending = Some(PendingRequest {
                    body,
                    command,
                    amount,
                });
                self.pending_since = Some(std::time::Instant::now());
                self.status =
                    format!("Request CMD {command:02X} diterima · menunggu kartu ditempel");
            }
        }
    }
    fn tap_card(&mut self) {
        let Some(request) = self.pending.take() else {
            self.status = "Tidak ada request dari terminal".into();
            return;
        };
        self.pending_since = None;
        let Some(index) = self
            .inventory
            .get(self.selected)
            .map(|_| self.selected)
            .or_else(|| (!self.inventory.is_empty()).then_some(0))
        else {
            self.status = "Inventori kartu kosong".into();
            return;
        };
        let mut card = self.inventory[index].clone();
        let mut forced_status = None;
        if request.command == 0x43
            && matches!(self.response, Response::Ok | Response::InsufficientFund)
        {
            let current = card.balance.parse::<u64>().unwrap_or(0);
            if self.response == Response::Ok && request.amount <= current {
                card.balance = format!("{:010}", current - request.amount);
                self.inventory[index] = card.clone();
            } else {
                forced_status = Some(format!("804F{}", card.balance));
            }
        }
        let response = self.response(&request.body, request.command, &card, forced_status);
        self.send(response);
        self.status = "Response sudah dikirim · menunggu request berikutnya".into();
    }
    fn add_card(&mut self) {
        let banks = ["BCA", "MANDIRI", "BNI", "BRI"];
        match Card::new(
            banks[self.bank],
            &self.uid,
            &self.card_number,
            &self.balance,
        ) {
            Ok(card) => {
                self.inventory.push(card);
                self.selected = self.inventory.len() - 1;
                self.uid.clear();
                self.card_number.clear();
                self.balance.clear();
                self.error.clear();
            }
            Err(error) => self.error = error,
        }
    }
}

impl eframe::App for Panel {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        ctx.request_repaint_after(Duration::from_millis(30));
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("QPROX / OPROX Simulator");
            ui.label("Serial  ·  38400 baud  ·  8N1");
            if let Some(link) = &self.link {
                ui.colored_label(Color32::GREEN, format!("● Aktif  {}", link.label));
            } else if ui.button("Sambungkan").clicked() {
                self.connect();
            }
            if !self.error.is_empty() {
                ui.colored_label(Color32::RED, &self.error);
            }
            ui.separator();
            ui.heading("Response Manual");
            ui.horizontal_wrapped(|ui| {
                for (label, response) in [
                    ("OK", Response::Ok),
                    ("8001", Response::PayAck),
                    ("8004", Response::Timeout),
                    ("8021", Response::NoPsam),
                    ("Expired", Response::Expired),
                    ("804B", Response::WrongCard),
                    ("Unsupported", Response::Unsupported),
                    ("8054", Response::Completion),
                    ("804F", Response::InsufficientFund),
                    ("Error", Response::Error),
                    ("80FE", Response::MemoryError),
                    ("90A0", Response::ValidationA0),
                    ("90A1", Response::ValidationA1),
                    ("90A2", Response::ValidationA2),
                ] {
                    ui.selectable_value(&mut self.response, response, label);
                }
            });
            ui.label(format!("Response aktif: {}", self.response.label()));
            ui.horizontal(|ui| {
                ui.label("Timeout (ms)");
                ui.add(
                    egui::DragValue::new(&mut self.timeout_ms)
                        .range(100..=120_000)
                        .speed(100),
                );
                ui.label(format!("({:.1} detik)", self.timeout_ms as f64 / 1000.0));
            });
            ui.label(&self.status);
            let tap_enabled = self.pending.is_some() && !self.inventory.is_empty();
            if ui
                .add_enabled(tap_enabled, egui::Button::new("TEMPEL KARTU"))
                .clicked()
            {
                self.tap_card();
            }
            ui.separator();
            ui.heading("Inventori Kartu");
            if ui.button("+ Tambah Kartu").clicked() {
                self.add_card_open = true;
            }
            let mut remove = None;
            for (index, card) in self.inventory.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(self.selected == index, &card.bank)
                        .clicked()
                    {
                        self.selected = index;
                    }
                    ui.monospace(format!(
                        "Type {} · UID {} · Card {} · Balance {}",
                        card.card_type, card.uid, card.card_number, card.balance
                    ));
                    if ui.button("Hapus").clicked() {
                        remove = Some(index);
                    }
                });
            }
            if let Some(index) = remove {
                self.inventory.remove(index);
                self.selected = self.selected.min(self.inventory.len().saturating_sub(1));
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("RX / TX");
                if ui.button("Clear Log").clicked() {
                    self.log.clear();
                }
            });
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &self.log {
                        ui.monospace(line);
                    }
                });
        });
        if self.add_card_open {
            let mut open = self.add_card_open;
            let mut close = false;
            egui::Window::new("Tambah Kartu")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label("Data kartu baru");
                    ui.horizontal(|ui| {
                        ui.label("Bank");
                        egui::ComboBox::from_id_salt("popup_bank")
                            .selected_text(["BCA", "MANDIRI", "BNI", "BRI"][self.bank])
                            .show_ui(ui, |ui| {
                                for (index, bank) in
                                    ["BCA", "MANDIRI", "BNI", "BRI"].iter().enumerate()
                                {
                                    ui.selectable_value(&mut self.bank, index, *bank);
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Card Type");
                        ui.monospace(format!("{:02}", self.bank + 1));
                    });
                    ui.horizontal(|ui| {
                        ui.label("UID (14 hex)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.uid)
                                .char_limit(14)
                                .hint_text("contoh: 0000002FD0D590"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Card Number (16 digit)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.card_number)
                                .char_limit(16)
                                .hint_text("16 digit angka"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Balance (max 10)");
                        ui.text_edit_singleline(&mut self.balance);
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Batal").clicked() {
                            close = true;
                        }
                        if ui.button("Simpan").clicked() {
                            let before = self.inventory.len();
                            self.add_card();
                            if self.inventory.len() > before {
                                close = true;
                            }
                        }
                    });
                });
            self.add_card_open = open && !close;
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn main() -> eframe::Result {
    eframe::run_native(
        "QPROX Simulator",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([900., 700.]),
            ..Default::default()
        },
        Box::new(|_| Ok(Box::new(Panel::new()))),
    )
}

#[cfg(test)]
mod tests {
    use super::Card;

    #[test]
    fn card_normalizes_bank_type_and_balance() {
        let card = Card::new("BNI", "0000002fd0d590", "7546130000056003", "1977458").unwrap();
        assert_eq!(card.card_type, "03");
        assert_eq!(card.uid, "0000002FD0D590");
        assert_eq!(card.balance, "0001977458");
    }

    #[test]
    fn card_rejects_invalid_lengths() {
        assert!(Card::new("BCA", "123", "123", "1").is_err());
        assert!(Card::new("BCA", "0000002FD0D590", "123", "1").is_err());
        assert!(Card::new("BCA", "0000002FD0D590", "1234567890123456", "12345678901").is_err());
    }
}
