//! Pengiriman check-in kartu PC/SC ke server parkir.
//!
//! Payload mengikuti kontrak `sendCheckinToServer` lama. Transport HTTP
//! minimal memakai `TcpStream` agar tidak menambah dependensi; cukup untuk
//! server lokal/mock dan uji integrasi.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Data kartu hasil baca PC/SC yang dikirim ke server.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckinRequest {
    #[serde(rename = "checkInDatetime")]
    pub check_in_datetime: String,
    #[serde(rename = "productCode")]
    pub product_code: String,
    #[serde(rename = "deviceId")]
    pub device_id: String,
    #[serde(rename = "ipTerminal")]
    pub ip_terminal: String,
    #[serde(rename = "typeCard")]
    pub type_card: String,
    #[serde(rename = "beginningBalance")]
    pub beginning_balance: i64,
    #[serde(rename = "cardNumber")]
    pub card_number: String,
    #[serde(rename = "uidCard")]
    pub uid_card: String,
}

/// Balasan server check-in.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CheckinResponse {
    pub status: i64,
    pub message: String,
    pub data: Option<serde_json::Value>,
}

/// Waktu transaksi format `YYYY-MM-DD HH:MM:SS` (UTC+7).
pub fn now_trx() -> String {
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let local = unix + 7 * 3600;
    let days = local.div_euclid(86_400);
    let seconds = local.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds / 3600;
    let minute = (seconds % 3600) / 60;
    let second = seconds % 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32)
}

/// Kirim check-in ke server parkir (HTTP POST JSON).
pub fn send_checkin_to_server(
    url: &str,
    request: &CheckinRequest,
) -> Result<CheckinResponse, String> {
    let body =
        serde_json::to_string(request).map_err(|e| format!("serialisasi check-in gagal: {e}"))?;
    let (host, port, path) = parse_url(url)?;
    let mut stream = TcpStream::connect((host.as_str(), port))
        .map_err(|e| format!("gagal menyambung server check-in {host}:{port}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let request_text = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream
        .write_all(request_text.as_bytes())
        .map_err(|e| format!("gagal mengirim check-in: {e}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|e| format!("gagal membaca respons check-in: {e}"))?;
    parse_response(&response)
}

fn parse_url(url: &str) -> Result<(String, u16, String), String> {
    let trimmed = url.trim();
    let without_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed);
    let (host_port, path) = match without_scheme.find('/') {
        Some(idx) => (&without_scheme[..idx], &without_scheme[idx..]),
        None => (without_scheme, "/"),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (
            h.to_string(),
            p.parse::<u16>()
                .map_err(|_| "port tidak valid".to_string())?,
        ),
        None => (host_port.to_string(), 80),
    };
    if host.is_empty() {
        return Err("host check-in kosong".into());
    }
    Ok((host, port, path.to_string()))
}

fn parse_response(raw: &str) -> Result<CheckinResponse, String> {
    let mut parts = raw.splitn(2, "\r\n\r\n");
    let headers = parts.next().unwrap_or("");
    let body = parts.next().unwrap_or("");
    let status_line = headers.lines().next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    let parsed: CheckinResponse =
        serde_json::from_str(body.trim()).unwrap_or_else(|_| CheckinResponse {
            status: status_code,
            message: body.trim().to_string(),
            data: None,
        });
    if parsed.status == 0 {
        Ok(CheckinResponse {
            status: status_code,
            message: parsed.message,
            data: parsed.data,
        })
    } else {
        Ok(parsed)
    }
}
