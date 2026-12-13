//! Aturan transaksi dari BRD, bebas dari I/O.
//!
//! Modul ini menentukan kapan palang boleh dibuka, pesan kegagalan yang
//! ditampilkan layar, peta status pengendali LAN, dan tiruan pemindaian
//! tiket untuk mode simulasi. Layar kiosk dan pengendali memakai aturan yang
//! sama supaya hasil uji di satu tempat berlaku di tempat lain.

use serde::{Deserialize, Serialize};

/// Arah lajur terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GateDirection {
    In,
    Out,
}

impl GateDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::In => "masuk",
            Self::Out => "keluar",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::In => "GERBANG MASUK",
            Self::Out => "GERBANG KELUAR",
        }
    }
}

/// Jenis kendaraan yang dipilih pengendali dari sensor lajur.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VehicleKind {
    Motorcycle,
    Car,
    Bus,
    Unknown,
}

impl VehicleKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Motorcycle => "SPD MOTOR",
            Self::Car => "MOBIL",
            Self::Bus => "BUS",
            Self::Unknown => "KENDARAAN",
        }
    }

    /// Label rincian pada struk keluar mengikuti desain FigCraft.
    pub fn display(self) -> &'static str {
        match self {
            Self::Motorcycle => "Sepeda motor",
            Self::Car => "Mobil",
            Self::Bus => "Bus",
            Self::Unknown => "Kendaraan",
        }
    }
}

/// Produk parkir per kendaraan. Bus dan mobil memakai kode dari BRD; sepeda
/// motor memakai produk bawaan terminal dari konfigurasi.
pub fn product_for(kendaraan: VehicleKind, default_product: &str) -> String {
    match kendaraan {
        VehicleKind::Bus => "MKP-MBL-008".to_string(),
        VehicleKind::Car => "MKP-MBL-006".to_string(),
        VehicleKind::Motorcycle | VehicleKind::Unknown => default_product.to_string(),
    }
}

/// Status lajur dari pengendali (setara `statusGate`/`lastGate` dan `loop`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneStatus {
    /// Ada kendaraan di sensor loop.
    pub loop_detected: bool,
    /// Gerbang masih siap menerima transaksi baru.
    pub gate_ready: bool,
}

impl LaneStatus {
    /// BR-02: transaksi baru hanya dimulai bila kendaraan ada dan gerbang siap.
    pub fn accepts_transaction(self) -> bool {
        self.loop_detected && self.gate_ready
    }

    /// Alasan transaksi ditolak pada transisi status lajur.
    pub fn transaction_block_reason(self) -> Option<&'static str> {
        match (self.loop_detected, self.gate_ready) {
            (true, true) => None,
            (true, false) => Some("Palang terbuka"),
            (false, true) => Some("Kendaraan tidak terdeteksi"),
            (false, false) => Some("Palang terbuka, kendaraan tidak terdeteksi"),
        }
    }
}

/// Hasil yang harus diterima layar sebelum palang boleh dibuka.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Approval {
    /// Server menyetujui check-in (BR-03/BR-04).
    CheckIn,
    /// Server menyetujui transaksi keluar untuk `docNo` (BR-07).
    Exit { doc_no: u64 },
}

/// Kapan palang boleh dibuka.
///
/// BR-07 mensyaratkan hasil keluar yang berhasil *dan* status gerbang masih
/// siap. Menampilkan saja tidak pernah cukup: hasil keluar baru masuk setelah
/// debit kartu, pembayaran QRIS, atau tagihan nol dikonfirmasi.
pub fn may_open_gate(approval: Option<Approval>, lane: LaneStatus) -> bool {
    approval.is_some() && lane.gate_ready
}

/// Kode kesalahan yang dikenali layar (BRD bagian 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Pembacaan kartu pada pembaca standar saat check-in belum membuka gerbang.
    CardNotRead,
    /// Perintah lajur (trailer) tidak boleh dikirim.
    NotTrailer,
    /// Layanan prepaid belum terhubung.
    ServiceUnavailable,
    /// Permintaan ke prepaid melewati batas waktu.
    PrepaidTimeout,
}

/// Teks layar untuk kode kesalahan. `code` adalah kode dari server atau
/// pembaca (mis. `804F`); teksnya mengikuti desain FigCraft.
pub fn failure_text(code: &str) -> (&'static str, &'static str, &'static str) {
    match code {
        "804F" => (
            "SALDO TIDAK CUKUP",
            "Saldo kartu belum mencukupi tagihan. Silakan top up kartu Anda.",
            "Palang tetap tertutup.",
        ),
        "8054" => (
            "TRANSAKSI BELUM SELESAI",
            "Transaksi kartu sebelumnya belum selesai. Tempelkan kembali kartu.",
            "Palang tetap tertutup.",
        ),
        "0003" | "0004" | "0006" => (
            "DATA TIDAK DITEMUKAN",
            "Data parkir untuk kartu ini tidak ditemukan. Silakan hubungi petugas.",
            "Palang tetap tertutup.",
        ),
        "0001" => (
            "DATA TIDAK DITEMUKAN",
            "Kartu tidak dikenali terminal. Silakan hubungi petugas.",
            "Palang tetap tertutup.",
        ),
        "0002" => (
            "SESI MASIH AKTIF",
            "Kendaraan ini masih tercatat di dalam area parkir.",
            "Palang tetap tertutup.",
        ),
        "0005" => (
            "KENDARAAN TIDAK TERDETEKSI",
            "Pastikan kendaraan berada di area sensor, lalu tekan tombol lagi.",
            "Palang tetap tertutup.",
        ),
        "211" => (
            "KENDARAAN TIDAK TERDETEKSI",
            "Kendaraan tidak terdeteksi atau palang masih terbuka.",
            "Palang tetap tertutup.",
        ),
        "GATE01" => (
            "PALANG MASIH TERBUKA",
            "Palang masih terbuka. Tunggu hingga palang tertutup sebelum menempelkan kartu.",
            "Palang tetap tertutup.",
        ),
        "GATE02" => (
            "KENDARAAN TIDAK TERDETEKSI",
            "Kendaraan belum terdeteksi. Maju perlahan ke area sensor.",
            "Palang tetap tertutup.",
        ),
        "8004" => (
            "KARTU TIDAK TERBACA",
            "Waktu baca kartu habis. Tempelkan ulang kartu Anda.",
            "Palang tetap tertutup.",
        ),
        "804A" => (
            "KARTU KEDALUWARSA",
            "Kartu Anda sudah tidak berlaku. Silakan hubungi petugas.",
            "Palang tetap tertutup.",
        ),
        "804B" | "804D" => (
            "KARTU TIDAK DIDUKUNG",
            "Jenis kartu ini belum didukung terminal.",
            "Palang tetap tertutup.",
        ),
        "8001" => (
            "PEMBAYARAN TIDAK VALID",
            "Permintaan pembayaran tidak valid. Tempelkan ulang kartu Anda.",
            "Palang tetap tertutup.",
        ),
        "80FD" | "80FE" => (
            "GANGGUAN PEMBACA KARTU",
            "Pembaca kartu sedang bermasalah. Silakan coba lagi.",
            "Palang tetap tertutup.",
        ),
        "CHK01" => (
            "GAGAL TERHUBUNG SERVER",
            "Server check-in tidak merespons. Periksa jaringan, lalu tempel ulang kartu.",
            "Palang tetap tertutup.",
        ),
        "9000" => (
            "GERBANG BELUM SIAP",
            "Pembayaran diterima tetapi gerbang belum siap. Tunggu sebentar.",
            "Palang tetap tertutup.",
        ),
        _ => (
            "TRANSAKSI GAGAL",
            "Terjadi kesalahan saat memproses. Tempelkan kembali kartu Anda.",
            "Palang tetap tertutup sampai transaksi berhasil.",
        ),
    }
}

/// Teks halaman sambutan saat iklan tidak diputar dan lajur belum siap
/// (loop kosong dan/atau palang masih terbuka).
pub fn welcome_idle_text(
    gate_open: bool,
    no_vehicle: bool,
) -> Option<(&'static str, &'static str, &'static str)> {
    match (gate_open, no_vehicle) {
        (true, true) => Some((
            "SELAMAT DATANG",
            "SILAKAN TUNGGU",
            "Palang terbuka dan kendaraan belum terdeteksi. Tunggu hingga lajur siap.",
        )),
        (true, false) => Some((
            "SELAMAT DATANG",
            "SILAKAN TUNGGU",
            "Palang masih terbuka. Tunggu tertutup sebelum menempelkan kartu.",
        )),
        (false, true) => Some((
            "SELAMAT DATANG",
            "SILAKAN MAJU",
            "Kendaraan belum terdeteksi. Maju perlahan ke area sensor.",
        )),
        (false, false) => None,
    }
}

/// Teks layar untuk tagihan yang masih menunggu konfirmasi.
pub fn waiting_text(direction: GateDirection) -> (&'static str, &'static str) {
    match direction {
        GateDirection::In => ("MEMERIKSA AKSES", "MOHON TUNGGU"),
        GateDirection::Out => ("MEMERIKSA PEMBAYARAN", "MOHON TUNGGU"),
    }
}

/// Pemetaan tiket buatan terminal (mode simulasi).
///
/// Tiket berawalan `TIKET-` mengikuti format cetak: `TIKET-` lalu 10 angka
/// acak, titik, dan stempel waktu detik. Kode yang dipindai getUser selalu
/// menemukan sesinya selama sesi itu terbuka.
pub fn ticket_code(seed: u64, now_unix: u64) -> String {
    let random = splitmix64(seed | 1) % 10_000_000_000;
    format!("TIKET-{random:010}.{now_unix}").to_ascii_uppercase()
}

/// Angka baris untuk basis data dari kode tiket atau kartu tiruan.
pub fn code_number(code: &str) -> Option<u64> {
    let trimmed = code.trim();
    let upper = trimmed.to_ascii_uppercase();
    if let Some(body) = upper.strip_prefix("TIKET-") {
        let mut parts = body.split('.');
        let (random, stamp) = (parts.next()?, parts.next()?);
        let valid = parts.next().is_none()
            && random.len() == 10
            && random.bytes().all(|byte| byte.is_ascii_digit())
            && stamp.bytes().all(|byte| byte.is_ascii_digit());
        return valid.then(|| random.parse().ok()).flatten();
    }
    trimmed.parse().ok()
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// BR-10: baca masukan pengendali LAN.
///
/// Pemetaan ini disalin dari `monitoring-gate`: `0 → false/false`,
/// `16 → true/false`, `288 → false/true`, nilai lain `true/true`. Nilai
/// `Lock` dibaca tetapi tidak memengaruhi kedua indikator.
pub fn lan_inputs(raw: u32) -> (bool, bool) {
    match raw {
        0 => (false, false),
        16 => (true, false),
        288 => (false, true),
        _ => (true, true),
    }
}

/// Hasil pembacaan pengendali LAN.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LanResult {
    /// Pemantau berhasil membaca pengendali.
    Read { door1: bool, door2: bool },
    /// Permintaan gagal (`status 500` pada kode lama). Dua indikator false,
    /// sama seperti pembacaan `InPut=0`; tidak bisa dibedakan dari yang kosong.
    Unreachable,
}

/// Klasifikasi kendaraan pada lajur Ureka multi-loop: bus mengalahkan mobil,
/// mobil mengalahkan sepeda motor.
pub fn classify_ureka(multi_loop: bool, bus_loop: bool, mobil_loop: bool) -> VehicleKind {
    if !multi_loop {
        return VehicleKind::Unknown;
    }
    match (bus_loop, mobil_loop) {
        (true, _) => VehicleKind::Bus,
        (_, true) => VehicleKind::Car,
        _ => VehicleKind::Motorcycle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_gate_needs_approval_and_ready_gate() {
        let ready = LaneStatus {
            loop_detected: true,
            gate_ready: true,
        };
        assert!(may_open_gate(Some(Approval::CheckIn), ready));
        assert!(!may_open_gate(
            Some(Approval::CheckIn),
            LaneStatus {
                gate_ready: false,
                ..ready
            }
        ));
        assert!(
            !may_open_gate(None, ready),
            "menampilkan tagihan/QRIS saja bukan izin keluar"
        );
        assert!(may_open_gate(Some(Approval::Exit { doc_no: 9 }), ready));
    }

    #[test]
    fn lane_accepts_only_vehicle_with_ready_gate() {
        assert!(LaneStatus {
            loop_detected: true,
            gate_ready: true
        }
        .accepts_transaction());
        assert!(!LaneStatus {
            loop_detected: false,
            gate_ready: true
        }
        .accepts_transaction());
        assert!(!LaneStatus {
            loop_detected: true,
            gate_ready: false
        }
        .accepts_transaction());
    }

    #[test]
    fn failure_codes_map_to_design_copy() {
        assert_eq!(failure_text("804F").0, "SALDO TIDAK CUKUP");
        assert_eq!(failure_text("8004").0, "KARTU TIDAK TERBACA");
        assert_eq!(failure_text("804D").0, "KARTU TIDAK DIDUKUNG");
        assert_eq!(failure_text("0002").0, "SESI MASIH AKTIF");
        assert_eq!(failure_text("CHK01").0, "GAGAL TERHUBUNG SERVER");
        assert!(
            failure_text("TERJADI_APA_SAJA")
                .2
                .contains("sampai transaksi berhasil"),
            "pesan default memakai kalimat palang hingga transaksi berhasil"
        );
    }

    #[test]
    fn welcome_idle_copy_follows_lane_condition() {
        assert!(welcome_idle_text(false, false).is_none());
        assert_eq!(welcome_idle_text(false, true).unwrap().1, "SILAKAN MAJU");
        assert_eq!(welcome_idle_text(true, false).unwrap().1, "SILAKAN TUNGGU");
        assert!(welcome_idle_text(true, true)
            .unwrap()
            .2
            .contains("belum terdeteksi"));
    }

    #[test]
    fn lan_mapping_matches_monitoring_gate() {
        assert_eq!(lan_inputs(0), (false, false));
        assert_eq!(lan_inputs(16), (true, false));
        assert_eq!(lan_inputs(288), (false, true));
        assert_eq!(lan_inputs(7), (true, true));
        assert_eq!(lan_inputs(u32::MAX), (true, true));
    }

    #[test]
    fn ureka_classification_prioritises_bus() {
        assert_eq!(classify_ureka(true, true, true), VehicleKind::Bus);
        assert_eq!(classify_ureka(true, false, true), VehicleKind::Car);
        assert_eq!(classify_ureka(true, false, false), VehicleKind::Motorcycle);
        assert_eq!(classify_ureka(false, false, false), VehicleKind::Unknown);
        assert_eq!(classify_ureka(false, true, true), VehicleKind::Unknown);
    }

    #[test]
    fn products_follow_brd_table() {
        assert_eq!(product_for(VehicleKind::Bus, "MKP-MBL"), "MKP-MBL-008");
        assert_eq!(product_for(VehicleKind::Car, "MKP-MBL"), "MKP-MBL-006");
        assert_eq!(product_for(VehicleKind::Motorcycle, "MKP-MBL"), "MKP-MBL");
        assert_eq!(
            product_for(VehicleKind::Motorcycle, "MKP-SPD-01"),
            "MKP-SPD-01"
        );
    }

    #[test]
    fn ticket_codes_round_trip_and_are_uppercase() {
        let code = ticket_code(0x5EED, 1_764_000_000);
        assert!(code.starts_with("TIKET-"));
        assert_eq!(code.chars().filter(|c| *c == '.').count(), 1);
        let number = code_number(&code).expect("ticket decodes");
        assert_eq!(
            code_number(&code.to_ascii_lowercase()),
            Some(number),
            "lowercase paste"
        );
        assert_eq!(
            code_number(&number.to_string()),
            Some(number),
            "card id as number"
        );
        assert_eq!(code_number("   "), None);
        assert_eq!(code_number("BUKAN TIKET"), None);
    }
}
