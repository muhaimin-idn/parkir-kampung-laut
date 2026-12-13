//! Pemantauan pengendali palang lewat jaringan (BR-10) dan perintah buka.
//!
//! Pengendali LAN memakai berkas event `GEvent.xml` dan `/cdor.cgi`, sama
//! seperti `monitoring-gate` pada sistem lama. Pengendali Ureka tidak lewat
//! sini; ia punya port serial sendiri di [`crate::driver`].

use serde_json::Value;

use crate::domain::lan_inputs;

/// Klien pengendali palang LAN.
///
/// Pemetaan `door1`/`door2` berasal dari `InPut` (BR-10). Pemetaan kolom ke
/// status lajur bisa ditukar bila instalasi memasang kabel sensor sebaliknya.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoorMapping {
    /// `true`: `door1` adalah sensor kendaraan, `door2` kesiapan gerbang.
    pub door1_is_loop: bool,
}

impl Default for DoorMapping {
    fn default() -> Self {
        Self {
            door1_is_loop: true,
        }
    }
}

impl DoorMapping {
    pub fn lane(self, door1: bool, door2: bool) -> crate::domain::LaneStatus {
        if self.door1_is_loop {
            crate::domain::LaneStatus {
                loop_detected: door1,
                gate_ready: door2,
            }
        } else {
            crate::domain::LaneStatus {
                loop_detected: door2,
                gate_ready: door1,
            }
        }
    }
}

/// Ubah isi `GEvent.xml` menjadi `(door1, door2)`.
///
/// Kode lama memecah respons pada `<response>` setelah mengganti `</response>`
/// dengan `<response>`, membuang komentar `<!--#GLEvent-->`, lalu mengambil
/// bagian yang memuat `id`. Hasilnya JSON event. Fungsi ini juga menerima
/// jumlah masukan desimal langsung dan nilai heksadesimal (`0x120`) supaya
/// instalasi yang hanya menulis angka tidak perlu berubah.
pub fn parse_lan_event(text: &str) -> Option<(bool, bool)> {
    let trimmed = text.trim();
    let decimal = trimmed.parse::<u32>();
    if let Ok(u) = decimal {
        return Some(lan_inputs(u));
    }
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        if let Ok(u) = u32::from_str_radix(hex.trim(), 16) {
            return Some(lan_inputs(u));
        }
    }
    let prepared = trimmed
        .replace("</response>", "<response>")
        .replace("<!--#GLEvent-->", "");
    for chunk in prepared.split("<response>") {
        if let Ok(value) = serde_json::from_str::<Value>(chunk.trim()) {
            if let Some(raw) = input_number(&value) {
                return Some(lan_inputs(raw));
            }
        }
    }
    input_number(&serde_json::from_str::<Value>(trimmed).ok()?).map(lan_inputs)
}

fn input_number(value: &Value) -> Option<u32> {
    let raw = value
        .get("InPut")
        .or_else(|| value.get("Input"))
        .or_else(|| value.get("input"))?;
    match raw {
        Value::Number(n) => n.as_u64().map(|n| n as u32),
        Value::String(s) => {
            let s = s.trim();
            if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                u32::from_str_radix(hex, 16).ok()
            } else {
                s.parse::<u32>().ok()
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<response>
<!--#GLEvent-->
{"GLEvent":{"id":"0"},"InPut":"288","Lock":"0"}
</response>"#;

    #[test]
    fn parses_xml_like_monitoring_gate() {
        assert_eq!(parse_lan_event(SAMPLE), Some((false, true)));
        let sample16 = SAMPLE.replace("\"288\"", "\"16\"");
        assert_eq!(parse_lan_event(&sample16), Some((true, false)));
    }

    #[test]
    fn accepts_plain_numbers_and_hex() {
        assert_eq!(parse_lan_event("0"), Some((false, false)));
        assert_eq!(parse_lan_event("16"), Some((true, false)));
        assert_eq!(parse_lan_event("0x120"), Some((false, true)));
    }

    #[test]
    fn unparseable_response_is_none() {
        assert_eq!(parse_lan_event("<html><body>error</body></html>"), None);
        assert_eq!(parse_lan_event("{\"lock\":0}"), None);
    }
}
