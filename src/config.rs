//! Konfigurasi terminal (`konfig-gate.json`).
//!
//! Nama kolom sengaja mengikuti kunci pada `konfig-gate.json` yang dipakai
//! kode lama supaya satu berkas yang sudah ada bisa dipakai apa adanya.
//! Kunci di luar daftar tetap disimpan, sehingga mengubah terminal tidak
//! menghapus pengaturan lain di berkas yang sama.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::domain::GateDirection;

/// Jenis pengendali palang.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControllerKind {
    /// Ureka, lewat port serial (`*OPEN1#`, `STATUS`, event `INxON`).
    Ureka,
    /// Pengendali LAN dengan `GEvent.xml` dan `/cdor.cgi`.
    #[default]
    Lan,
}

/// Jenis pembaca kartu standar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReaderKind {
    /// Pembaca PC/SC (mis. ACS ACR122/ACR125), dibaca lewat layanan PC/SC.
    #[default]
    Pcsc,
    /// Pembaca serial (mis. QProx), dibaca sebagai baris kode kartu.
    Serial,
}

impl ReaderKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Pcsc => "pcsc",
            Self::Serial => "serial",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pcsc => "PC/SC · ACS",
            Self::Serial => "Serial · QProx",
        }
    }

    /// Baca kunci konfigurasi; nama pabrikan lama tetap diterima.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "serial" | "qprox" | "q-prox" | "qprox-w26" => Self::Serial,
            "pcsc" | "pc/sc" | "acs" | "nfc" | "acr" => Self::Pcsc,
            _ => Self::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalConfig {
    // —— Identitas layar ——
    pub location_name: String,
    pub gate_name: String,
    pub is_gate_out: bool,
    pub terminal_id: String,
    pub payment_id: String,
    /// Produk parkir bawaan (sepeda motor) di `konfig-gate.json`.
    pub product_id: String,
    pub server_local_ip: String,

    // —— Layanan prepaid (Socket.IO) ——
    /// Server parkir lokal untuk mode simulasi/backoffice opsional.
    pub parking_backend_url: String,
    pub checkin_url: String,
    pub prepaid_timeout_ms: u64,

    // —— Pengendali palang ——
    pub controller: ControllerKind,
    /// `controllerIP`, mis. `http://192.168.1.50`.
    pub controller_ip: String,
    pub lan_poll_ms: u64,
    pub ureka_serial_port: String,
    pub ureka_baud_rate: u32,
    pub is_multi_loop: bool,
    pub is_ureka_turnstile_left: bool,

    // —— Pembaca kartu standar / QR ——
    pub reader_port: String,
    pub camera_in_rtsp: String,
    pub camera_out_rtsp: String,
    pub ads_enabled: bool,
    pub ads_sound: bool,
    /// Putar iklan juga saat palang terbuka atau tidak ada kendaraan terdeteksi.
    pub ads_when_gate_open: bool,
    /// Jeda sebelum iklan mulai diputar setelah kondisi terpenuhi (ms).
    pub ads_play_timeout_ms: u64,
    pub ads_playlist: Vec<String>,
    /// Mode tampilan iklan: "fullscreen" atau "inframe".
    pub ads_mode: String,
    /// Berkas logo yang dirender di kanan atas header.
    pub logo_path: String,
    /// Jenis pembaca: PC/SC (mis. ACS) atau serial (mis. QProx).
    pub reader_kind: ReaderKind,
    /// Nama pabrikan pembaca serial (mis. `qprox`) untuk pencarian port.
    pub reader_manufacturer: String,
    pub reader_pcsc_name: String,
    pub reader_baud_rate: u32,

    // —— Kebijakan transaksi ——
    pub is_parkir_trailer: bool,
    pub is_one_way_reader: bool,
    pub is_single_gate: bool,
    pub card_type_blocked: Vec<String>,
    pub print_after: bool,
    /// Nama printer CUPS yang digunakan untuk mencetak struk.
    pub printer_name: String,
    pub qris_enabled: bool,
    pub qris_expiry_seconds: u64,
    /// Alamat webhook pemberitahuan pembayaran QRIS dari penyedia pembayaran.
    pub qris_webhook_bind: String,
    /// Jeda mengulang permintaan baca kartu setelah gangguan (BRD bagian 5).
    pub retry_after_error_ms: u64,
    pub open_gate_seconds: u64,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            location_name: "RESTO KAMPUNG LAUT".to_string(),
            gate_name: "PINTU MASUK 01".to_string(),
            is_gate_out: false,
            terminal_id: "00001".to_string(),
            payment_id: "00001".to_string(),
            product_id: "MKP-MBL".to_string(),
            server_local_ip: "http://127.0.0.1".to_string(),
            parking_backend_url: String::new(),
            checkin_url: "http://127.0.0.1:18090/checkin".to_string(),
            prepaid_timeout_ms: 12_000,
            controller: ControllerKind::Lan,
            controller_ip: "http://192.168.1.50".to_string(),
            lan_poll_ms: 600,
            ureka_serial_port: String::new(),
            ureka_baud_rate: 9600,
            is_multi_loop: false,
            is_ureka_turnstile_left: true,
            reader_port: String::new(),
            camera_in_rtsp: String::new(),
            camera_out_rtsp: String::new(),
            ads_enabled: false,
            ads_sound: false,
            ads_when_gate_open: false,
            ads_play_timeout_ms: 3_000,
            ads_playlist: Vec::new(),
            ads_mode: "fullscreen".to_string(),
            logo_path: String::new(),
            reader_kind: ReaderKind::default(),
            reader_manufacturer: "qprox".to_string(),
            reader_pcsc_name: String::new(),
            reader_baud_rate: 38_400,
            is_parkir_trailer: false,
            is_one_way_reader: false,
            is_single_gate: false,
            card_type_blocked: Vec::new(),
            print_after: true,
            printer_name: String::new(),
            qris_enabled: true,
            qris_expiry_seconds: 300,
            qris_webhook_bind: "127.0.0.1:18081".to_string(),
            retry_after_error_ms: 4_000,
            open_gate_seconds: 5,
        }
    }
}

impl TerminalConfig {
    pub fn direction(&self) -> GateDirection {
        if self.is_gate_out {
            GateDirection::Out
        } else {
            GateDirection::In
        }
    }
}

/// Isi `konfig-gate.json` apa adanya, termasuk kunci yang belum dikenali.
#[derive(Clone, Debug, Default)]
pub struct RawConfig {
    root: Map<String, Value>,
}

impl RawConfig {
    pub fn parse(text: &str) -> Result<Self, String> {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(root)) => Ok(Self { root }),
            Ok(_) => Err("konfig-gate.json harus berisi objek JSON".to_string()),
            Err(e) => Err(format!("konfig-gate.json tidak bisa dibaca: {e}")),
        }
    }

    pub fn root(&self) -> &Map<String, Value> {
        &self.root
    }

    fn string(&self, key: &str) -> Option<&str> {
        self.root.get(key).and_then(Value::as_str)
    }

    fn flag(&self, key: &str) -> Option<bool> {
        match self.root.get(key)? {
            Value::Bool(v) => Some(*v),
            Value::Number(n) => n.as_i64().map(|v| v != 0),
            Value::String(s) => Some(matches!(s.trim(), "1" | "true" | "TRUE" | "True")),
            _ => None,
        }
    }

    fn number(&self, key: &str) -> Option<u64> {
        match self.root.get(key)? {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    /// Terapkan kunci yang dikenal ke `cfg`; kunci lain dibiarkan apa adanya.
    pub fn apply_to(&self, cfg: &mut TerminalConfig) {
        if let Some(v) = self.string("ouName") {
            cfg.location_name = v.to_string();
        }
        if let Some(v) = self.string("gateName") {
            cfg.gate_name = v.to_string();
        }
        if let Some(v) = self.flag("isGateOut") {
            cfg.is_gate_out = v;
        }
        if let Some(v) = self.string("terminalID") {
            cfg.terminal_id = v.to_string();
        }
        if let Some(v) = self.string("paymentID") {
            cfg.payment_id = v.to_string();
        }
        if let Some(v) = self.string("productID") {
            cfg.product_id = v.to_string();
        }
        if let Some(v) = self.string("serverLocalIp") {
            cfg.server_local_ip = v.to_string();
        }
        if let Some(v) = self.string("parkingBackendUrl") {
            cfg.parking_backend_url = v.to_string();
        }
        if let Some(v) = self.string("checkinUrl") {
            cfg.checkin_url = v.to_string();
        }
        if let Some(v) = self.number("prepaidTimeoutMs") {
            cfg.prepaid_timeout_ms = v;
        }
        if let Some(controller) = self.string("controller") {
            cfg.controller = match controller.trim().to_ascii_lowercase().as_str() {
                "ureka" => ControllerKind::Ureka,
                _ => ControllerKind::Lan,
            };
        }
        if let Some(v) = self.flag("isUrekaController") {
            cfg.controller = if v {
                ControllerKind::Ureka
            } else {
                ControllerKind::Lan
            };
        }
        if let Some(v) = self.string("controllerIP") {
            cfg.controller_ip = v.to_string();
        }
        if let Some(v) = self.number("lanPollMs") {
            cfg.lan_poll_ms = v;
        }
        if let Some(v) = self.string("urekaSerialPort") {
            cfg.ureka_serial_port = v.to_string();
        }
        if let Some(v) = self.number("urekaBaudRate") {
            cfg.ureka_baud_rate = v as u32;
        }
        if let Some(v) = self.flag("isMultiLoop") {
            cfg.is_multi_loop = v;
        }
        if let Some(v) = self.flag("isTurnstileLeft") {
            cfg.is_ureka_turnstile_left = v;
        }
        if let Some(v) = self.string("readerPort") {
            cfg.reader_port = v.to_string();
        }
        if let Some(v) = self.string("cameraInRtsp") {
            cfg.camera_in_rtsp = v.trim().to_string();
        }
        if let Some(v) = self.string("cameraOutRtsp") {
            cfg.camera_out_rtsp = v.trim().to_string();
        }
        if let Some(value) = self.flag("adsEnabled") {
            cfg.ads_enabled = value;
        }
        if let Some(value) = self.flag("adsSound") {
            cfg.ads_sound = value;
        }
        if let Some(value) = self.flag("adsWhenGateOpen") {
            cfg.ads_when_gate_open = value;
        }
        if let Some(v) = self.number("adsPlayTimeoutMs") {
            cfg.ads_play_timeout_ms = v;
        }
        if let Some(Value::Array(files)) = self.root.get("adsPlaylist") {
            cfg.ads_playlist = files
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
        }
        if let Some(v) = self.string("adsMode") {
            cfg.ads_mode = v.to_string();
        }
        if let Some(v) = self.string("logoPath") {
            cfg.logo_path = v.to_string();
        }
        if let Some(v) = self.string("readerKind") {
            cfg.reader_kind = ReaderKind::parse(v);
        } else if let Some(v) = self.string("scannerManufacture") {
            cfg.reader_kind = ReaderKind::parse(v);
        }
        if cfg.is_gate_out {
            cfg.reader_kind = ReaderKind::Serial;
        }
        if let Some(v) = self.string("readerManufacturer") {
            cfg.reader_manufacturer = v.to_string();
        }
        if let Some(v) = self.string("readerPcscName") {
            cfg.reader_pcsc_name = v.to_string();
        }
        if let Some(v) = self.number("readerBaudRate") {
            cfg.reader_baud_rate = v as u32;
        }
        if let Some(v) = self.flag("isParkirTrailer") {
            cfg.is_parkir_trailer = v;
        }
        if let Some(v) = self.flag("isOneWayReader") {
            cfg.is_one_way_reader = v;
        }
        if let Some(v) = self.flag("isSinggleGate") {
            cfg.is_single_gate = v;
        }
        if let Some(Value::Array(items)) = self.root.get("cardTypeBlocked") {
            let types = items.iter().filter_map(Value::as_str).map(str::to_string);
            cfg.card_type_blocked = types.collect();
        } else if let Some(v) = self.string("cardTypeBlocked") {
            cfg.card_type_blocked = v
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
        }
        if let Some(v) = self.flag("isPrintAfter") {
            cfg.print_after = v;
        }
        if let Some(v) = self.string("printerName") {
            cfg.printer_name = v.to_string();
        }
        if let Some(v) = self.flag("qrisEnabled") {
            cfg.qris_enabled = v;
        }
        if let Some(v) = self.number("qrisExpirySeconds") {
            cfg.qris_expiry_seconds = v;
        }
        if let Some(v) = self.string("qrisWebhookBind") {
            cfg.qris_webhook_bind = v.to_string();
        }
        if let Some(v) = self.number("retryAfterErrorMs") {
            cfg.retry_after_error_ms = v;
        }
        if let Some(v) = self.number("openGateSeconds") {
            cfg.open_gate_seconds = v;
        }
    }
}

/// Berkas konfigurasi beserta kunci yang harus dipertahankan.
#[derive(Clone, Debug)]
pub struct ConfigFile {
    pub path: PathBuf,
    pub raw: RawConfig,
    pub config: TerminalConfig,
}

impl ConfigFile {
    /// Muat berkas; bila belum ada, kembali ke default tanpa menulis apa pun.
    pub fn load_or_default(path: impl Into<PathBuf>) -> (Self, Option<String>) {
        let path = path.into();
        match std::fs::read_to_string(&path) {
            Ok(text) => match RawConfig::parse(&text) {
                Ok(raw) => {
                    let mut config = TerminalConfig::default();
                    raw.apply_to(&mut config);
                    (Self { path, raw, config }, None)
                }
                Err(e) => (
                    Self {
                        path,
                        raw: RawConfig::default(),
                        config: TerminalConfig::default(),
                    },
                    Some(e),
                ),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (
                Self {
                    path,
                    raw: RawConfig::default(),
                    config: TerminalConfig::default(),
                },
                Some("konfig-gate.json belum ada; memakai pengaturan bawaan".to_string()),
            ),
            Err(e) => (
                Self {
                    path,
                    raw: RawConfig::default(),
                    config: TerminalConfig::default(),
                },
                Some(format!("konfig-gate.json tidak bisa dibuka: {e}")),
            ),
        }
    }

    /// Simpan konfigurasi terminal sambil mempertahankan kunci lain.
    ///
    /// Nilai yang dilindungi (kata sandi, token, alamat server) tidak
    /// ditimpa oleh nilai kosong dari UI.
    pub fn save(&self, config: &TerminalConfig) -> Result<(), String> {
        let mut root = self.raw.root.clone();
        let mut set = |key: &str, value: Value| {
            root.insert(key.to_string(), value);
        };
        set("ouName", Value::from(config.location_name.clone()));
        set("gateName", Value::from(config.gate_name.clone()));
        set("isGateOut", Value::from(config.is_gate_out));
        set("terminalID", Value::from(config.terminal_id.clone()));
        set("paymentID", Value::from(config.payment_id.clone()));
        set("productID", Value::from(config.product_id.clone()));
        set("serverLocalIp", Value::from(config.server_local_ip.clone()));
        if !config.parking_backend_url.trim().is_empty() {
            set(
                "parkingBackendUrl",
                Value::from(config.parking_backend_url.clone()),
            );
            set("checkinUrl", Value::from(config.checkin_url.clone()));
        }
        set("prepaidTimeoutMs", Value::from(config.prepaid_timeout_ms));
        set(
            "controller",
            Value::from(match config.controller {
                ControllerKind::Ureka => "ureka",
                ControllerKind::Lan => "lan",
            }),
        );
        if !config.controller_ip.trim().is_empty() {
            set("controllerIP", Value::from(config.controller_ip.clone()));
        }
        set("lanPollMs", Value::from(config.lan_poll_ms));
        set(
            "urekaSerialPort",
            Value::from(config.ureka_serial_port.clone()),
        );
        set("urekaBaudRate", Value::from(config.ureka_baud_rate));
        set("isMultiLoop", Value::from(config.is_multi_loop));
        set(
            "isTurnstileLeft",
            Value::from(config.is_ureka_turnstile_left),
        );
        set("readerPort", Value::from(config.reader_port.clone()));
        set("cameraInRtsp", Value::from(config.camera_in_rtsp.clone()));
        set("cameraOutRtsp", Value::from(config.camera_out_rtsp.clone()));
        set("adsEnabled", Value::from(config.ads_enabled));
        set("adsSound", Value::from(config.ads_sound));
        set("adsWhenGateOpen", Value::from(config.ads_when_gate_open));
        set("adsPlayTimeoutMs", Value::from(config.ads_play_timeout_ms));
        set("adsPlaylist", Value::from(config.ads_playlist.clone()));
        set("adsMode", Value::from(config.ads_mode.clone()));
        set("logoPath", Value::from(config.logo_path.clone()));
        set("readerKind", Value::from(config.reader_kind.key()));
        set(
            "readerManufacturer",
            Value::from(config.reader_manufacturer.clone()),
        );
        set(
            "readerPcscName",
            Value::from(config.reader_pcsc_name.clone()),
        );
        set("readerBaudRate", Value::from(config.reader_baud_rate));
        set("isParkirTrailer", Value::from(config.is_parkir_trailer));
        set("isOneWayReader", Value::from(config.is_one_way_reader));
        set("isSinggleGate", Value::from(config.is_single_gate));
        set(
            "cardTypeBlocked",
            Value::Array(
                config
                    .card_type_blocked
                    .iter()
                    .cloned()
                    .map(Value::from)
                    .collect(),
            ),
        );
        set("isPrintAfter", Value::from(config.print_after));
        set("printerName", Value::from(config.printer_name.clone()));
        set("qrisEnabled", Value::from(config.qris_enabled));
        set("qrisExpirySeconds", Value::from(config.qris_expiry_seconds));
        set(
            "retryAfterErrorMs",
            Value::from(config.retry_after_error_ms),
        );
        set("openGateSeconds", Value::from(config.open_gate_seconds));

        let text = serde_json::to_string_pretty(&Value::Object(root))
            .map_err(|e| format!("konfigurasi tidak bisa disusun: {e}"))?;
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("folder konfigurasi tidak bisa dibuat: {e}"))?;
            }
        }
        let temp = temp_path(&self.path);
        std::fs::write(&temp, text.as_bytes())
            .map_err(|e| format!("konfigurasi tidak bisa ditulis: {e}"))?;
        std::fs::rename(&temp, &self.path)
            .map_err(|e| format!("konfigurasi tidak bisa dipasang: {e}"))?;
        Ok(())
    }
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        serde_json::json!({
            "ouName": "RESTO KAMPUNG LAUT",
            "gateName": "PINTU KELUAR 01",
            "isGateOut": true,
            "terminalID": "00002",
            "productID": "MKP-MBL",
            "serverLocalIp": "http://192.168.1.10",
            "auth": "Basic rahasia",
            "controllerManufacture": "CH340",
            "isUrekaController": true,
            "isMultiLoop": 1,
            "cardTypeBlocked": ["02", "03"],
        })
        .to_string()
    }

    #[test]
    fn applies_known_keys_and_keeps_unknown_ones() {
        let raw = RawConfig::parse(&sample()).expect("valid");
        let mut cfg = TerminalConfig::default();
        raw.apply_to(&mut cfg);
        assert!(cfg.is_gate_out);
        assert_eq!(cfg.terminal_id, "00002");
        assert_eq!(cfg.controller, ControllerKind::Ureka);
        assert!(cfg.is_multi_loop);
        assert_eq!(cfg.card_type_blocked, vec!["02", "03"]);
        assert_eq!(cfg.location_name, "RESTO KAMPUNG LAUT");
        assert!(
            raw.root().contains_key("auth"),
            "kunci lain tetap dipertahankan"
        );
    }

    #[test]
    fn save_round_trip_keeps_secrets_and_other_keys() {
        let dir = std::env::temp_dir().join(format!("parkir-config-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("konfig-gate.json");
        std::fs::write(&path, sample()).unwrap();

        let (file, warning) = ConfigFile::load_or_default(&path);
        assert!(
            warning.is_none(),
            "berkas yang ada tidak boleh memunculkan peringatan"
        );
        let mut cfg = file.config.clone();
        cfg.payment_id = "P-77".into();
        cfg.ads_enabled = true;
        cfg.ads_sound = true;
        cfg.ads_when_gate_open = true;
        cfg.ads_play_timeout_ms = 1_500;
        cfg.ads_playlist = vec!["menu spesial.mp4".into(), "lokasi.mp4".into()];
        file.save(&cfg).unwrap();
        let restored = ConfigFile::load_or_default(&path).0.config;
        assert!(restored.ads_enabled && restored.ads_sound && restored.ads_when_gate_open);
        assert_eq!(restored.ads_play_timeout_ms, 1_500);
        assert_eq!(restored.ads_playlist, cfg.ads_playlist);

        let text = std::fs::read_to_string(&path).unwrap();
        let saved: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(saved["auth"], "Basic rahasia");
        assert_eq!(saved["controllerManufacture"], "CH340");
        assert_eq!(saved["paymentID"], "P-77");
        assert_eq!(saved["cardTypeBlocked"][0], "02");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_file_falls_back_to_defaults_with_warning() {
        let path = std::env::temp_dir()
            .join("parkir-config-tidak-ada")
            .join("konfig-gate.json");
        let (file, warning) = ConfigFile::load_or_default(&path);
        assert_eq!(file.config.gate_name, "PINTU MASUK 01");
        assert!(warning.is_some_and(|w| w.contains("belum ada")));
    }
}
