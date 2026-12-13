//! Daftar port serial dan pembaca kartu standar.
//!
//! Dua jenis pembaca didukung:
//!
//! * **PC/SC (mis. ACS)** — UID kartu dibaca lewat layanan PC/SC, tanpa port
//!   serial. Lihat [`crate::driver::pcsc`].
//! * **Serial (mis. QProx)** — kode kartu diterima sebagai baris CR/LF pada
//!   port serial 38.400 baud, persis seperti kode lama.
//!
//! Keduanya mengembalikan baris kode yang sama ke controller (sesuai arah
//! lajur: nomor kartu di pintu masuk, nomor tiket/QR di pintu keluar).

use std::fs::File;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::fd::{FromRawFd, RawFd};
use std::time::Duration;

use serialport::{SerialPort, SerialPortType};

use crate::config::{ReaderKind, TerminalConfig};
use crate::driver::pcsc::{PcscCard, PcscReader};

/// Keterangan satu port serial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortInfo {
    pub path: String,
    pub port_type: String,
    pub manufacturer: Option<String>,
}

/// Daftar port serial yang tersedia.
pub fn list_ports() -> Result<Vec<PortInfo>, String> {
    serialport::available_ports()
        .map(|ports| {
            ports
                .into_iter()
                .map(|port| {
                    let (port_type, manufacturer) = match port.port_type {
                        SerialPortType::UsbPort(usb) => (
                            "usb".to_string(),
                            usb.manufacturer.or_else(|| usb.product.clone()),
                        ),
                        SerialPortType::BluetoothPort => ("bluetooth".to_string(), None),
                        SerialPortType::PciPort => ("pci".to_string(), None),
                        SerialPortType::Unknown => ("unknown".to_string(), None),
                    };
                    PortInfo {
                        path: port.port_name,
                        port_type,
                        manufacturer,
                    }
                })
                .collect()
        })
        .map_err(|error| format!("port serial tidak bisa dibaca: {error}"))
}

/// Pilih port pembaca serial: port eksplisit, lalu pabrikan, lalu
/// satu-satunya port USB serial.
pub fn choose_port(ports: &[PortInfo], explicit: &str, manufacturer: &str) -> Option<String> {
    if !explicit.trim().is_empty() {
        return ports
            .iter()
            .find(|port| port.path == explicit.trim())
            .map(|port| port.path.clone())
            .or_else(|| Some(explicit.trim().to_string()));
    }
    let needle = manufacturer.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }
    if let Some(port) = ports.iter().find(|port| {
        port.manufacturer
            .as_deref()
            .is_some_and(|name| name.to_ascii_lowercase().contains(&needle))
    }) {
        return Some(port.path.clone());
    }
    let usb: Vec<&PortInfo> = ports
        .iter()
        .filter(|port| port.port_type == "usb")
        .collect();
    if usb.len() == 1 {
        Some(usb[0].path.clone())
    } else {
        None
    }
}

/// Batas satu baris kode (tiket/kartu) dari aliran byte.
pub const MAX_LINE: usize = 512;

const DLE: u8 = 0x10;
const STX: u8 = 0x02;
const ETX: u8 = 0x03;

/// Pembaca binary MKP/QProx (OPROX frame).
///
/// Pembaca ini tetap diekspos sebagai baris kartu ke controller lama agar
/// alur Gate In tidak berubah: detail kartu diringkas menjadi satu kode.
pub struct QproxReader {
    port: QproxPort,
    device_path: String,
    frame: Vec<u8>,
    requested: bool,
    completed: bool,
    requested_at: Option<std::time::Instant>,
    timed_out: bool,
    last_uid: String,
    last_request: Option<(u8, Vec<u8>)>,
    logs: Vec<String>,
}

enum QproxPort {
    Serial(Box<dyn SerialPort>),
    Virtual(File),
}

impl Read for QproxPort {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Serial(port) => port.read(buffer),
            Self::Virtual(file) => file.read(buffer),
        }
    }
}

impl Write for QproxPort {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Serial(port) => port.write(buffer),
            Self::Virtual(file) => file.write(buffer),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Serial(port) => port.flush(),
            Self::Virtual(file) => file.flush(),
        }
    }
}

impl std::fmt::Debug for QproxReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QproxReader")
            .field("path", &self.path())
            .finish()
    }
}

impl QproxReader {
    pub fn open(explicit: &str, manufacturer: &str, baud: u32) -> Result<Self, String> {
        let ports = list_ports()?;
        let path = choose_port(&ports, explicit, manufacturer).ok_or_else(|| {
            if explicit.trim().is_empty() {
                format!("pembaca serial dengan pabrikan '{manufacturer}' tidak ditemukan")
            } else {
                format!("port pembaca '{explicit}' tidak ditemukan")
            }
        })?;
        let open_path = if path.ends_with(".qprox-simulator/ttyQProx") {
            std::fs::canonicalize(&path)
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_else(|_| path.clone())
        } else {
            path.clone()
        };
        let port = if path.ends_with(".qprox-simulator/ttyQProx") {
            #[cfg(unix)]
            {
                let raw_path = std::ffi::CString::new(open_path.as_bytes())
                    .map_err(|_| format!("path QPROX tidak valid: {open_path}"))?;
                let fd: RawFd = unsafe {
                    libc::open(
                        raw_path.as_ptr(),
                        libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
                    )
                };
                if fd < 0 {
                    return Err(format!(
                        "pembaca {path} tidak bisa dibuka ({open_path}): {}",
                        std::io::Error::last_os_error()
                    ));
                }
                QproxPort::Virtual(unsafe { File::from_raw_fd(fd) })
            }
            #[cfg(not(unix))]
            {
                return Err("PTY QPROX hanya didukung pada Unix".into());
            }
        } else {
            QproxPort::Serial(
                serialport::new(&open_path, baud)
                    .timeout(Duration::from_millis(30))
                    .exclusive(false)
                    .open()
                    .map_err(|error| {
                        format!(
                            "pembaca {path} tidak bisa dibuka ({open_path}, {:?}): {error}",
                            error.kind()
                        )
                    })?,
            )
        };
        let reader = Self {
            port,
            device_path: path.clone(),
            frame: Vec::new(),
            requested: false,
            completed: false,
            requested_at: None,
            timed_out: false,
            last_uid: String::new(),
            last_request: None,
            logs: Vec::new(),
        };
        Ok(reader)
    }

    pub fn path(&self) -> String {
        self.device_path.clone()
    }

    fn request_uid(&mut self) {
        self.request_command(0x42);
    }

    fn request_command(&mut self, command: u8) {
        self.request_command_with_payload(command, &[]);
    }

    fn request_command_with_payload(&mut self, command: u8, parameters: &[u8]) {
        self.last_request = Some((command, parameters.to_vec()));
        let body = [0x08, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x75];
        let mut body = body;
        body[9] = command;
        let mut payload = body.to_vec();
        payload.extend_from_slice(parameters);
        payload.push(payload.iter().fold(0u8, |sum, byte| sum ^ byte));
        let mut frame = vec![DLE, STX];
        for byte in payload {
            frame.push(byte);
            if byte == DLE {
                frame.push(DLE);
            }
        }
        frame.extend([DLE, ETX]);
        let _ = self.port.write_all(&frame);
        self.logs.push(format!("TX CMD {command:02X}"));
        self.requested = true;
        self.requested_at = Some(std::time::Instant::now());
        self.timed_out = false;
    }

    fn push(&mut self, byte: u8) -> Option<Vec<u8>> {
        if self.frame.is_empty() {
            if byte == DLE {
                self.frame.push(byte);
            }
            return None;
        }
        self.frame.push(byte);
        if self.frame.len() >= 4 && byte == ETX && self.frame[self.frame.len() - 2] == DLE {
            let stuffed = &self.frame[2..self.frame.len() - 2];
            let mut body = Vec::with_capacity(stuffed.len());
            let mut index = 0;
            while index < stuffed.len() {
                body.push(stuffed[index]);
                if stuffed[index] == DLE && index + 1 < stuffed.len() && stuffed[index + 1] == DLE {
                    index += 1;
                }
                index += 1;
            }
            self.frame.clear();
            if body.len() < 2 {
                return None;
            }
            let lrc = body.pop().unwrap();
            if body.iter().fold(0u8, |sum, byte| sum ^ byte) != lrc {
                return None;
            }
            return Some(body);
        }
        if self.frame.len() > 1024 {
            self.frame.clear();
        }
        None
    }

    pub fn poll_lines(&mut self) -> Vec<String> {
        let mut bytes = [0u8; 256];
        let mut result = Vec::new();
        match self.port.read(&mut bytes) {
            Ok(count) => {
                for byte in &bytes[..count] {
                    if let Some(body) = self.push(*byte) {
                        self.requested = false;
                        self.requested_at = None;
                        let response_code = body
                            .get(10..14)
                            .map(String::from_utf8_lossy)
                            .map(|code| code.to_string());
                        let retry_response = matches!(
                            response_code.as_deref(),
                            Some("90A0") | Some("90A1") | Some("90A2")
                        ) || (response_code.as_deref() == Some("8004")
                            && self
                                .last_request
                                .as_ref()
                                .is_some_and(|(command, _)| *command == 0x43));
                        if retry_response {
                            if let Some((command, parameters)) = self.last_request.clone() {
                                tracing::warn!(
                                    command,
                                    response_code = %response_code.as_deref().unwrap_or(""),
                                    "QPROX response sementara; mengulangi perintah"
                                );
                                self.request_command_with_payload(command, &parameters);
                                continue;
                            }
                        }
                        // Response: header, command, status ASCII, card type,
                        // UID. Kode gabungan dipahami server lama sebagai
                        // identitas kartu serial.
                        if body.len() >= 42 && body.get(9) == Some(&0x42) {
                            let data = &body[10..];
                            if data.len() >= 46 && &data[..4] == b"0000" {
                                let card_type = String::from_utf8_lossy(&data[4..6]);
                                let balance = String::from_utf8_lossy(&data[6..16]);
                                let card_number = String::from_utf8_lossy(&data[16..32]);
                                let uid = String::from_utf8_lossy(&data[32..46]);
                                self.last_uid = uid.to_string();
                                tracing::info!(
                                    card_type = %card_type,
                                    uid = %uid,
                                    "QPROX RX CMD 42 (Check Balance)"
                                );
                                self.logs.push(format!(
                                    "RX CMD42 status=0000 cardType={card_type} uid={uid}"
                                ));
                                result.push(format!("{card_type}|{uid}|{card_number}|{balance}"));
                                self.completed = true;
                                // CMD 42 berhenti di sini. CMD 43 baru boleh dikirim
                                // setelah inquiry server mengembalikan nominal.
                            }
                        } else if body.len() >= 10 && body.get(9) == Some(&0x43) {
                            // Respons CMD 43 dipisahkan dari inquiry agar runtime dapat
                            // memetakan payload deduct ke /trx/confirm.
                            let data = &body[10..];
                            tracing::info!(bytes = data.len(), "QPROX RX CMD 43 (Deduct Data)");
                            self.logs.push(format!("RX CMD43 bytes={}", data.len()));
                            let deduct = String::from_utf8_lossy(data).trim_matches(char::from(0)).to_string();
                            // dataPokok CMD DEDUCT:
                            // status(0..4), card type(4..6), TID(6..14),
                            // MID(14..29), card number(29..45), datetime(45..59),
                            // total(59..69), saldo lama(69..79), saldo baru(79..89).
                            if deduct.len() >= 89 && &deduct[0..4] == "0000" {
                                let field = |a: usize, b: usize| deduct[a..b].to_string();
                                let log_data = &deduct[4..];
                                let crc = crc32_ieee(log_data.as_bytes());
                                let log_trans = format!("{log_data}{crc:08X}");
                                result.push(format!(
                                    "CMD43|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                                    field(4, 6), field(6, 14), field(14, 29),
                                    field(29, 45), field(45, 59), field(59, 69),
                                    field(69, 79), field(79, 89), self.last_uid,
                                    log_trans
                                ));
                            } else {
                                result.push(format!("CMD43_ERROR|{}", hex_bytes(data)));
                            }
                        } else if body.len() >= 14 && body.get(9) == Some(&0x47) {
                            let data = String::from_utf8_lossy(&body[10..]);
                            tracing::info!(
                                response_code = %data.trim_matches(char::from(0)),
                                "QPROX RX CMD 47 (Stop Read Card)"
                            );
                            self.logs.push(format!("RX CMD47 status={}", data.trim_matches(char::from(0))));
                        }
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => {}
        }
        result
    }

    pub fn forget_pending(&mut self) {
        self.frame.clear();
        if (self.requested || self.completed) && !self.timed_out {
            self.request_command(0x47);
            tracing::info!("QPROX TX CMD 47 (Stop Read Card)");
        }
        self.requested = false;
        self.requested_at = None;
        // CMD 47 sudah mengakhiri siklus baca; jangan kirim CMD 47 lagi
        // pada polling berikutnya saat gate/loop masih belum siap.
        self.completed = false;
    }

    /// Ulangi CMD42 tanpa mengirim CMD47. Dipakai bila inquiry server gagal.
    pub fn retry_balance_read(&mut self) {
        if !self.timed_out {
            self.requested = false;
            self.requested_at = None;
            self.completed = false;
            self.request_uid();
            tracing::info!("QPROX TX CMD 42 (Retry Inquiry)");
        }
    }

    /// Hentikan siklus baca setelah confirmation berhasil.
    pub fn stop_read_card(&mut self) {
        if !self.requested {
            self.request_command(0x47);
            tracing::info!("QPROX TX CMD 47 (Stop Read Card after Confirm)");
        }
        self.requested = false;
        self.requested_at = None;
        self.completed = false;
    }

    pub fn reset_cycle(&mut self) {
        self.forget_pending();
        self.completed = false;
    }

    pub fn start_balance_read(&mut self) {
        if !self.requested && !self.completed && !self.timed_out {
            self.request_uid();
            tracing::info!("QPROX TX CMD 42 (Check Balance)");
        }
    }

    /// Mulai tahap deduct setelah inquiry/nominal selesai ditampilkan.
    pub fn start_deduct(&mut self) {
        self.start_deduct_with_amount(0);
    }

    pub fn start_deduct_with_amount(&mut self, amount: i64) {
        if self.requested {
            return;
        }
        // CMD43 baru memulai siklus retry baru; jangan mewarisi guard dari
        // transaksi sebelumnya.
        let amount = amount.max(0).min(9_999_999_999);
        let datetime = crate::nett::checkin::now_trx()
            .replace(' ', "")
            .replace('-', "")
            .replace(':', "");
        let parameters = format!("{amount:010}{datetime}");
        self.request_command_with_payload(0x43, parameters.as_bytes());
        tracing::info!(amount, %datetime, "QPROX TX CMD 43 (Deduct)");
    }

    pub fn nudge(&mut self) {
        self.requested = false;
    }

    pub fn inquiry_timed_out(&self) -> bool {
        self.timed_out
    }

    pub fn take_logs(&mut self) -> Vec<String> {
        std::mem::take(&mut self.logs)
    }
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join("")
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Pisahkan baris CR/LF dari buffer byte.
#[derive(Default)]
pub struct LineReader {
    buffer: Vec<u8>,
    /// Baris saat ini melewati batas dan diabaikan sampai akhir baris.
    discard: bool,
}

impl LineReader {
    /// Tambahkan byte dan kembalikan baris lengkap yang ditemukan.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        for byte in bytes {
            match byte {
                b'\r' | b'\n' | 0x03 => {
                    let line = self.take();
                    if self.discard {
                        self.discard = false;
                    } else if !line.is_empty() {
                        lines.push(line);
                    }
                }
                _ => {
                    if self.buffer.len() < MAX_LINE {
                        self.buffer.push(*byte);
                    } else {
                        // Baris terlalu panjang: buang sampai akhir baris.
                        self.discard = true;
                        self.buffer.clear();
                    }
                }
            }
        }
        lines
    }

    fn take(&mut self) -> String {
        let bytes = std::mem::take(&mut self.buffer);
        String::from_utf8_lossy(&bytes).trim().to_string()
    }

    pub fn clear(&mut self) {
        self.buffer.clear();
    }
}

/// Pembaca serial yang sudah dibuka.
pub struct SerialReader {
    port: Box<dyn SerialPort>,
    lines: LineReader,
}

impl std::fmt::Debug for SerialReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SerialReader")
            .field("path", &self.path())
            .finish()
    }
}

impl SerialReader {
    pub fn open(explicit: &str, manufacturer: &str, baud: u32) -> Result<Self, String> {
        let ports = list_ports()?;
        let path = choose_port(&ports, explicit, manufacturer).ok_or_else(|| {
            if explicit.trim().is_empty() {
                format!("pembaca serial dengan pabrikan '{manufacturer}' tidak ditemukan")
            } else {
                format!("port pembaca '{explicit}' tidak ditemukan")
            }
        })?;
        let port = serialport::new(&path, baud)
            .timeout(Duration::from_millis(200))
            .open()
            .map_err(|error| format!("pembaca {path} tidak bisa dibuka: {error}"))?;
        Ok(Self {
            port,
            lines: LineReader::default(),
        })
    }

    pub fn path(&self) -> String {
        self.port.name().unwrap_or_default()
    }

    /// Baca baris yang tersedia (batas waktu 200 ms per port).
    pub fn poll_lines(&mut self) -> Vec<String> {
        let mut buffer = [0u8; 256];
        let mut out = Vec::new();
        loop {
            match self.port.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    out.extend(self.lines.push(&buffer[..count]));
                    if count < buffer.len() {
                        break;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => break,
                Err(_) => break,
            }
        }
        out
    }

    pub fn forget_pending(&mut self) {
        self.lines.clear();
    }

    /// Kirim nol untuk mengaktifkan ulang pembaca (bila didukung).
    pub fn nudge(&mut self) {
        let _ = self.port.write_all(&[0x00]);
    }
}

/// Pembaca kartu sesuai jenis di pengaturan.
#[derive(Debug)]
pub enum CardReader {
    Serial(SerialReader),
    Qprox(QproxReader),
    Pcsc(PcscReader),
}

impl CardReader {
    /// Buka pembaca sesuai `config.reader_kind`. Pembaca serial QProx
    /// memakai port yang diisi (kosong berarti dicari otomatis).
    pub fn open(config: &TerminalConfig) -> Result<Self, String> {
        match config.reader_kind {
            ReaderKind::Pcsc => PcscReader::open(Some(&config.reader_pcsc_name)).map(Self::Pcsc),
            ReaderKind::Serial
                if config.reader_manufacturer.eq_ignore_ascii_case("qprox")
                    || config.reader_manufacturer.eq_ignore_ascii_case("mkp") =>
            {
                QproxReader::open(
                    &config.reader_port,
                    &config.reader_manufacturer,
                    config.reader_baud_rate,
                )
                .map(Self::Qprox)
            }
            ReaderKind::Serial => SerialReader::open(
                &config.reader_port,
                &config.reader_manufacturer,
                config.reader_baud_rate,
            )
            .map(Self::Serial),
        }
    }

    pub fn kind(&self) -> ReaderKind {
        match self {
            Self::Serial(_) => ReaderKind::Serial,
            Self::Qprox(_) => ReaderKind::Serial,
            Self::Pcsc(_) => ReaderKind::Pcsc,
        }
    }

    /// Tolak pembaca hasil sambungan lama setelah jenisnya diubah.
    pub fn matches(&self, kind: ReaderKind) -> bool {
        self.kind() == kind
    }

    pub fn path(&self) -> String {
        match self {
            Self::Serial(reader) => reader.path(),
            Self::Qprox(reader) => reader.path(),
            Self::Pcsc(reader) => reader.path(),
        }
    }

    pub fn poll_lines(&mut self) -> Vec<String> {
        match self {
            Self::Serial(reader) => reader.poll_lines(),
            Self::Qprox(reader) => reader.poll_lines(),
            Self::Pcsc(reader) => reader.poll_lines(),
        }
    }

    pub fn last_pcsc_card(&self) -> Option<PcscCard> {
        match self {
            Self::Pcsc(reader) => reader.last_card(),
            Self::Serial(_) => None,
            Self::Qprox(_) => None,
        }
    }

    pub fn forget_pending(&mut self) {
        match self {
            Self::Serial(reader) => reader.forget_pending(),
            Self::Qprox(reader) => reader.forget_pending(),
            Self::Pcsc(reader) => reader.forget_pending(),
        }
    }

    pub fn start_balance_read(&mut self) {
        if let Self::Qprox(reader) = self {
            reader.start_balance_read();
        }
    }

    pub fn start_deduct(&mut self) {
        match self {
            Self::Qprox(reader) => reader.start_deduct(),
            _ => {}
        }
    }

    pub fn start_deduct_with_amount(&mut self, amount: i64) {
        if let Self::Qprox(reader) = self {
            reader.start_deduct_with_amount(amount);
        }
    }

    pub fn reset_qprox_cycle(&mut self) {
        if let Self::Qprox(reader) = self {
            reader.reset_cycle();
        }
    }

    pub fn qprox_inquiry_timed_out(&self) -> bool {
        matches!(self, Self::Qprox(reader) if reader.inquiry_timed_out())
    }

    pub fn retry_qprox_inquiry(&mut self) {
        if let Self::Qprox(reader) = self {
            reader.retry_balance_read();
        }
    }

    pub fn stop_qprox_read_card(&mut self) {
        if let Self::Qprox(reader) = self {
            reader.stop_read_card();
        }
    }

    pub fn take_qprox_logs(&mut self) -> Vec<String> {
        match self {
            Self::Qprox(reader) => reader.take_logs(),
            _ => Vec::new(),
        }
    }

    pub fn nudge(&mut self) {
        match self {
            Self::Serial(reader) => reader.nudge(),
            Self::Qprox(reader) => reader.nudge(),
            Self::Pcsc(reader) => reader.nudge(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_lines_and_ignores_partial_until_newline() {
        let mut reader = LineReader::default();
        assert!(reader.push(b"0140 8821").is_empty());
        let lines = reader.push(b" 6395\r\nTIKET-1");
        assert_eq!(lines, vec!["0140 8821 6395".to_string()]);
        let lines = reader.push(b"234\n");
        assert_eq!(lines, vec!["TIKET-1234".to_string()]);
    }

    #[test]
    fn overlong_line_is_dropped_without_panicking() {
        let mut reader = LineReader::default();
        let huge = vec![b'A'; MAX_LINE + 20];
        assert!(reader.push(&huge).is_empty());
        let lines = reader.push(b"\r");
        assert!(lines.is_empty());
    }

    #[test]
    fn choose_prefers_explicit_then_manufacturer() {
        let ports = vec![
            PortInfo {
                path: "/dev/cu.usbserial-A".into(),
                port_type: "usb".into(),
                manufacturer: Some("QinHeng".into()),
            },
            PortInfo {
                path: "/dev/cu.usbmodem-B".into(),
                port_type: "usb".into(),
                manufacturer: Some("ACS".into()),
            },
        ];
        assert_eq!(
            choose_port(&ports, "/dev/cu.usbmodem-B", "acs").as_deref(),
            Some("/dev/cu.usbmodem-B")
        );
        assert_eq!(
            choose_port(&ports, "", "acs").as_deref(),
            Some("/dev/cu.usbmodem-B")
        );
        assert_eq!(choose_port(&ports, "", "acr").as_deref(), None);
        assert_eq!(choose_port(&ports, "", "").as_deref(), None);
    }

    #[test]
    fn single_usb_port_is_used_as_fallback() {
        let ports = vec![PortInfo {
            path: "/dev/tty.usbserial-1420".into(),
            port_type: "usb".into(),
            manufacturer: None,
        }];
        assert_eq!(
            choose_port(&ports, "", "qprox").as_deref(),
            Some("/dev/tty.usbserial-1420")
        );
    }

    #[test]
    fn reader_kind_parses_legacy_names() {
        assert_eq!(ReaderKind::parse("pcsc"), ReaderKind::Pcsc);
        assert_eq!(ReaderKind::parse("ACS"), ReaderKind::Pcsc);
        assert_eq!(ReaderKind::parse("serial"), ReaderKind::Serial);
        assert_eq!(ReaderKind::parse("qprox"), ReaderKind::Serial);
        assert_eq!(ReaderKind::parse(""), ReaderKind::Pcsc);
        assert_eq!(ReaderKind::Serial.label(), "Serial · QProx");
    }
}
