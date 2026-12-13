//! Konfirmasi transaksi deduct ke server parkir.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ConfirmRequest {
    #[serde(skip_serializing)]
    pub transaction_type: String,
    pub id: String,
    #[serde(rename = "deviceId")]
    pub device_id: String,
    #[serde(rename = "ipTerminal")]
    pub ip_terminal: String,
    #[serde(rename = "logTrans")]
    pub log_trans: String,
    #[serde(rename = "cardType")]
    pub card_type: String,
    #[serde(rename = "readerTID")]
    pub reader_tid: String,
    #[serde(rename = "readerMID")]
    pub reader_mid: String,
    #[serde(rename = "cardNumber")]
    pub card_number: String,
    pub datetime: String,
    #[serde(rename = "grandTotal")]
    pub grand_total: i64,
    #[serde(rename = "lastBalance")]
    pub last_balance: i64,
    #[serde(rename = "currentBalance")]
    pub current_balance: i64,
    #[serde(rename = "uuidCard")]
    pub uuid_card: String,
    #[serde(rename = "productCode")]
    pub product_code: String,
    #[serde(rename = "checkOutDatetime")]
    pub check_out_datetime: String,
    #[serde(rename = "productName")]
    pub product_name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ConfirmResponse {
    pub status: i64,
    #[serde(default)] pub message: String,
    #[serde(default)] pub data: Option<Value>,
}

/// Inquiry tarif gate-out ke service parkir utama.
pub fn send_inquiry(base_url: &str, payload: &Value) -> Result<Value, String> {
    let body = serde_json::to_string(payload)
        .map_err(|e| format!("serialisasi inquiry gagal: {e}"))?;
    let (host, port, base_path) = parse_url(base_url)?;
    let path = format!(
        "{}/parking/local/trx/inquiry-card",
        base_path.trim_end_matches('/')
    );
    let server = format!("{host}:{port}");
    tracing::info!(
        server = %server,
        endpoint = %path,
        payload = %body,
        "GATEOUT INQUIRY REQUEST"
    );
    let mut stream = TcpStream::connect((host.as_str(), port))
        .map_err(|e| format!("gagal menyambung server inquiry {host}:{port}: {e}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(10))).ok();
    let text = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(text.as_bytes())
        .map_err(|e| format!("gagal mengirim inquiry: {e}"))?;
    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| format!("gagal membaca inquiry: {e}"))?;
    tracing::info!(
        server = %server,
        endpoint = %path,
        response = %raw,
        "GATEOUT INQUIRY RESPONSE"
    );
    let (headers, content) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let http_status = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|status| status.parse::<i64>().ok())
        .unwrap_or(0);
    let mut response: Value = serde_json::from_str(content.trim())
        .map_err(|e| format!("respons inquiry bukan JSON (HTTP {http_status}): {e}"))?;
    if response.get("status").is_none() {
        if let Some(object) = response.as_object_mut() {
            object.insert("status".into(), Value::from(http_status));
        }
    }
    Ok(response)
}

/// POST `{serverParkir}/trx/confirm`, dengan timeout 10 detik.
pub fn send_confirm(base_url: &str, request: &ConfirmRequest) -> Result<ConfirmResponse, String> {
    let body = serde_json::to_string(request).map_err(|e| format!("serialisasi confirm gagal: {e}"))?;
    let (host, port, _base_path) = parse_url(base_url)?;
    let path = "/parking/local/trx/confirm".to_string();
    let server = format!("{host}:{port}");
    tracing::info!(
        server = %server,
        endpoint = %path,
        payload = %body,
        "GATEOUT CONFIRM REQUEST"
    );
    let mut stream = TcpStream::connect((host.as_str(), port)).map_err(|e| format!("gagal menyambung server parkir: {e}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(10))).ok();
    let text = format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: Basic bWtwbW9iaWxlOk1LUG1vYmlsZTEyMzQ1NkA=\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    stream.write_all(text.as_bytes()).map_err(|e| format!("gagal mengirim confirm: {e}"))?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).map_err(|e| format!("gagal membaca confirm: {e}"))?;
    tracing::info!(
        server = %server,
        endpoint = %path,
        response = %raw,
        "GATEOUT CONFIRM RESPONSE"
    );
    let (headers, content) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let http_status = headers.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse().ok()).unwrap_or(0);
    let raw_response: Value = serde_json::from_str(content.trim())
        .map_err(|e| format!("respons confirm bukan JSON: {e}"))?;
    let success = raw_response
        .get("success")
        .and_then(Value::as_bool);
    let status_code = raw_response
        .get("statusCode")
        .and_then(Value::as_str)
        .or_else(|| raw_response.get("status").and_then(Value::as_str));
    let status = if success == Some(true) || status_code == Some("0000") {
        200
    } else {
        raw_response
            .get("status")
            .and_then(Value::as_i64)
            .unwrap_or(http_status)
    };
    let response = ConfirmResponse {
        status,
        message: raw_response
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        data: raw_response
            .get("data")
            .cloned()
            .or_else(|| raw_response.get("result").cloned()),
    };
    Ok(response)
}

fn parse_url(url: &str) -> Result<(String, u16, String), String> {
    let raw = url.trim().strip_prefix("http://").or_else(|| url.trim().strip_prefix("https://")).unwrap_or(url.trim());
    let (hp, path) = raw.find('/').map(|i| (&raw[..i], &raw[i..])).unwrap_or((raw, "/"));
    let (host, port) = hp.rsplit_once(':').map(|(h, p)| (h.to_string(), p.parse().map_err(|_| "port tidak valid".to_string()))).unwrap_or((hp.to_string(), Ok(80)));
    if host.is_empty() { return Err("host server parkir kosong".into()); }
    Ok((host, port?, path.into()))
}
