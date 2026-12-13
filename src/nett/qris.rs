//! Webhook pembayaran QRIS.
//!
//! Penyedia pembayaran belum terlihat pada kode lama, jadi terminal
//! menerima pemberitahuan lunas melalui satu endpoint HTTP lokal:
//!
//! ```text
//! POST /qris/paid
//! {"qrCode": "'<isi QR yang dipindai>'", "amount": 100000, "transactionId": "QR-..."}
//! ```
//!
//! Hasilnya diteruskan ke Layanan Prepaid Parkir (`ConfirmQris`) lalu
//! menunggu `onRespInquiryGetOut`. Webhook ini hanya memberi tahu; ia tidak
//! membuka palang sendiri.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Pemberitahuan pembayaran QRIS yang sudah diterima.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrisPayment {
    pub qr_code: String,
    pub amount: Option<i64>,
    pub transaction_id: Option<String>,
}

impl QrisPayment {
    /// Terima beberapa tahap format penyedia pembayaran (objek `data`)
    /// dan normalisasi nama kolom.
    pub fn from_payload(payload: &Value) -> Option<Self> {
        let data = payload.get("data").unwrap_or(payload);
        let qr_code = pick_str(data, &["qrCode", "qrisCode", "qrText", "qr_string"]).or_else(|| {
            payload.get("qrCode").and_then(Value::as_str).map(str::to_string)
        })?;
        if qr_code.trim().is_empty() {
            return None;
        }
        Some(Self {
            qr_code: qr_code.trim().to_string(),
            amount: pick_int(data, &["amount", "grandTotal", "nominal", "total"]),
            transaction_id: pick_str(data, &["transactionId", "trxId", "referenceId", "rrn"]),
        })
    }
}

fn pick_str(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| match value.get(*key)? {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn pick_int(value: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|key| match value.get(*key)? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_provider_variants() {
        let payload = serde_json::json!({
            "event": "payment.paid",
            "data": { "qr_string": "00020101021226", "total": "3000", "rrn": "RRN-1" }
        });
        let payment = QrisPayment::from_payload(&payload).expect("pembayaran");
        assert_eq!(payment.qr_code, "00020101021226");
        assert_eq!(payment.amount, Some(3000));
        assert_eq!(payment.transaction_id.as_deref(), Some("RRN-1"));
    }

    #[test]
    fn rejects_payload_without_qr() {
        assert!(QrisPayment::from_payload(&serde_json::json!({"amount": 1000})).is_none());
        assert!(QrisPayment::from_payload(&serde_json::json!({"qrCode": "  "})).is_none());
    }
}