//! Pengendali palang Ureka lewat serial.
//!
//! Kode lama mengirim `*STATUS#`, membaca jawaban seperti
//! `*STAT000000000#` (empat input dan lima output), lalu memperbarui status dari peristiwa
//! `*IN1ON#`/`*IN1OFF#` dan seterusnya. Perintah buka adalah `*OPEN1#`
//! (palang kiri) atau `*CLOSE1#` (palang kanan) menurut `isTurnstileLeft`
//! pada konfigurasi lama. Modul ini mengurai pesan tanpa membuka port
//! sehingga dapat diuji, lalu membungkus port serial.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use serialport::SerialPort;

use crate::domain::{classify_ureka, VehicleKind};

/// Kondisi yang dilaporkan Ureka.
///
/// Pada kode lama: `gate = false` berarti gerbang *terbuka*; transaksi baru
/// hanya dilayani saat `gate = true` (palang tertutup). Jadi `gate_ready`
/// adalah kebalikan bit gerbang: `true` = tertutup/siap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UrekaStatus {
    pub loop_detected: bool,
    pub gate_ready: bool,
    pub mobil_loop: bool,
    pub bus_loop: bool,
    /// Status output Ureka, setelah empat bit input pada respons STAT.
    pub outputs: [bool; 5],
}

impl UrekaStatus {
    /// Klasifikasi kendaraan menurut konfigurasi multi-loop.
    pub fn vehicle(self, multi_loop: bool) -> VehicleKind {
        classify_ureka(multi_loop, self.bus_loop, self.mobil_loop)
    }
}

/// Pesan yang dikenali dari pengendali.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrekaMessage {
    /// Jawaban `*STAT<IN1><IN2><IN3><IN4><OUT1>...<OUT5>#`.
    Status(UrekaStatus),
    /// Perubahan masukan `IN1..IN4` ON/OFF (bit mentah).
    Input {
        line: u8,
        on: bool,
    },
    Other,
}

/// Urai satu pesan Ureka (tanpa `#` akhir boleh disertakan).
pub fn parse_message(raw: &str) -> UrekaMessage {
    let text = raw
        .trim()
        .trim_start_matches('*')
        .trim_end_matches('#')
        .trim();
    if let Some(bits) = text.strip_prefix("STAT") {
        let bits: Vec<bool> = bits
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| match c {
                '0' => Some(false),
                '1' => Some(true),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        if bits.len() != 9 {
            return UrekaMessage::Other;
        }
        return UrekaMessage::Status(UrekaStatus {
            loop_detected: bits[0],
            // IN2 = gerbang tertutup (siap); IN2OFF = terbuka.
            gate_ready: bits[1],
            mobil_loop: bits[2],
            bus_loop: bits[3],
            outputs: [bits[4], bits[5], bits[6], bits[7], bits[8]],
        });
    }
    for (prefix, line) in [("IN1", 1u8), ("IN2", 2), ("IN3", 3), ("IN4", 4)] {
        if let Some(rest) = text.strip_prefix(prefix) {
            return match rest {
                "ON" => UrekaMessage::Input { line, on: true },
                "OFF" => UrekaMessage::Input { line, on: false },
                _ => UrekaMessage::Other,
            };
        }
    }
    UrekaMessage::Other
}

/// Gabungkan pesan ke status sebelumnya.
pub fn apply(status: &mut UrekaStatus, message: UrekaMessage) {
    match message {
        UrekaMessage::Status(next) => *status = next,
        UrekaMessage::Input { line: 1, on } => status.loop_detected = on,
        // *IN2ON# = gerbang tertutup (siap); *IN2OFF# = terbuka.
        UrekaMessage::Input { line: 2, on } => status.gate_ready = on,
        UrekaMessage::Input { line: 3, on } => status.mobil_loop = on,
        UrekaMessage::Input { line: 4, on } => status.bus_loop = on,
        _ => {}
    }
}

/// Perintah buka palang untuk pengendali Ureka.
pub fn open_command(turnstile_left: bool) -> &'static str {
    if turnstile_left {
        "*OPEN1#"
    } else {
        "*CLOSE1#"
    }
}

pub(crate) const STATUS_INTERVAL: Duration = Duration::from_secs(60);

/// Port serial Ureka yang sudah dibuka.
pub struct UrekaGate {
    port: Box<dyn SerialPort>,
    pub status: UrekaStatus,
    pub turnstile_left: bool,
    pending: String,
    last_status: Instant,
}

impl UrekaGate {
    pub fn open(path: &str, baud: u32, turnstile_left: bool) -> Result<Self, String> {
        // macOS PTYs tidak mendukung IOSSIOSPEED. Nilai 0 membuat serialport
        // melewati ioctl tersebut; perangkat fisik tetap memakai baud konfigurasi.
        #[cfg(target_os = "macos")]
        let baud = if std::fs::canonicalize(path).is_ok_and(|p| {
            p.to_str()
                .and_then(|s| s.strip_prefix("/dev/ttys"))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        }) {
            0
        } else {
            baud
        };
        let port = serialport::new(path, baud)
            .timeout(Duration::from_millis(200))
            .open()
            .map_err(|error| format!("Ureka {path} tidak bisa dibuka: {error}"))?;
        let mut gate = Self {
            port,
            status: UrekaStatus::default(),
            turnstile_left,
            pending: String::new(),
            last_status: Instant::now(),
        };
        gate.write("*STATUS#")?;
        Ok(gate)
    }

    pub fn write(&mut self, command: &str) -> Result<(), String> {
        tracing::info!(command, "UREKA TX");
        self.port
            .write_all(command.as_bytes())
            .map_err(|error| format!("perintah Ureka gagal: {error}"))
    }

    pub fn open_gate(&mut self) -> Result<(), String> {
        let command = open_command(self.turnstile_left);
        self.write(command)
    }

    /// Baca pesan yang tersedia dan perbarui status.
    pub fn poll(&mut self) -> Result<Vec<UrekaMessage>, String> {
        // Pengendali mengirim perubahan lewat IN1..IN4, tetapi status awal
        // dan pemulihan setelah kabel tersambung kembali bergantung pada
        // permintaan berkala.
        if self.last_status.elapsed() >= STATUS_INTERVAL {
            self.last_status = Instant::now();
            self.write("*STATUS#")?;
        }
        let mut buffer = [0u8; 128];
        let mut messages = Vec::new();
        loop {
            match self.port.read(&mut buffer) {
                Ok(0) => return Err("Port serial Ureka ditutup".into()),
                Ok(count) => {
                    self.pending
                        .push_str(&String::from_utf8_lossy(&buffer[..count]));
                    while let Some(end) = self.pending.find('#') {
                        let message: String = self.pending.drain(..=end).collect();
                        let parsed = parse_message(&message);
                        tracing::info!(message = %message.trim(), parsed = ?parsed, "UREKA RX");
                        apply(&mut self.status, parsed);
                        messages.push(parsed);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => break,
                Err(error) => return Err(format!("Port serial Ureka terputus: {error}")),
            }
        }
        Ok(messages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn terminal_opens_virtual_ureka_and_reads_status_and_inputs() {
        let (mut master, slave) = serialport::TTYPort::pair().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("ttyUreka");
        std::os::unix::fs::symlink(slave.name().unwrap(), &link).unwrap();
        let mut gate = UrekaGate::open(link.to_str().unwrap(), 9600, true).unwrap();
        let mut request = [0; 8];
        master.read_exact(&mut request).unwrap();
        assert_eq!(&request, b"*STATUS#");
        gate.last_status = Instant::now() - Duration::from_secs(59);
        gate.poll().unwrap();
        assert_eq!(master.bytes_to_read().unwrap(), 0);
        gate.last_status = Instant::now() - Duration::from_secs(60);
        gate.poll().unwrap();
        master.read_exact(&mut request).unwrap();
        assert_eq!(&request, b"*STATUS#");
        master.write_all(b"*STAT010000000#*IN1ON#").unwrap();
        assert_eq!(gate.poll().unwrap().len(), 2);
        assert!(gate.status.loop_detected && gate.status.gate_ready);
        gate.open_gate().unwrap();
        let mut open = [0; 7];
        master.read_exact(&mut open).unwrap();
        assert_eq!(&open, b"*OPEN1#");
    }

    #[test]
    fn status_bits_map_to_lane() {
        match parse_message("*STAT100000000#") {
            UrekaMessage::Status(status) => {
                assert!(status.loop_detected, "loop 1 = ada kendaraan");
                assert!(!status.gate_ready, "bit gerbang 0 = palang terbuka");
                assert!(!status.mobil_loop);
                assert!(!status.bus_loop);
            }
            other => panic!("{other:?}"),
        }
        match parse_message("*STAT110000000#") {
            UrekaMessage::Status(status) => {
                assert!(status.loop_detected);
                assert!(status.gate_ready, "bit gerbang 1 = palang tertutup (siap)");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn input_events_update_status() {
        let mut status = UrekaStatus::default();
        for message in ["*IN1ON#", "*IN2ON#", "*IN3ON#", "*IN4OFF#"] {
            apply(&mut status, parse_message(message));
        }
        assert!(status.loop_detected);
        assert!(status.gate_ready, "IN2ON = palang tertutup (siap)");
        assert!(status.mobil_loop);
        assert!(!status.bus_loop);
        apply(&mut status, parse_message("*IN2OFF#"));
        assert!(!status.gate_ready, "IN2OFF = palang terbuka");
    }

    #[test]
    fn multi_loop_classification_uses_ureka_status() {
        let status = UrekaStatus {
            bus_loop: true,
            mobil_loop: true,
            ..Default::default()
        };
        assert_eq!(status.vehicle(true), VehicleKind::Bus);
        assert_eq!(status.vehicle(false), VehicleKind::Unknown);
    }

    #[test]
    fn open_command_follows_turnstile_setting() {
        assert_eq!(open_command(true), "*OPEN1#");
        assert_eq!(open_command(false), "*CLOSE1#");
    }

    #[test]
    fn unknown_messages_do_not_change_status() {
        for invalid in ["*STATUS#", "*STAT#", "*STAT0X00#", "*STAT000#", "*STAT0000#"] {
            assert_eq!(parse_message(invalid), UrekaMessage::Other);
        }
        let mut status = UrekaStatus {
            loop_detected: true,
            gate_ready: true,
            ..Default::default()
        };
        apply(&mut status, parse_message("*XYZ#"));
        assert!(status.loop_detected && status.gate_ready);
        assert_eq!(parse_message("HALO"), UrekaMessage::Other);
    }

    #[test]
    fn status_maps_inputs_and_outputs() {
        match parse_message("*STAT000010000#") {
            UrekaMessage::Status(status) => {
                assert!(!status.loop_detected);
                assert!(!status.gate_ready);
                assert!(status.outputs[0], "bit 5 = output 1");
                assert!(!status.outputs[1]);
            }
            other => panic!("{other:?}"),
        }
    }
}
