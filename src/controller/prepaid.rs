//! Penerjemah event Layanan Prepaid Parkir.
//!
//! Dipisah dari [`super`] supaya dapat diuji tanpa jaringan dan tanpa UI.
//! Aturan penting dari BRD: menampilkan tagihan (`onDisplaySend`) atau QRIS
//! (`onDisplayQR`) bukan izin keluar; hanya `onRespInquiryGetOut` dengan
//! status `200` yang menjadi persetujuan.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Pesan yang diterima dari Layanan Prepaid Parkir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrepaidEvent {
    /// `onRespInquiryGetIn` dengan status 200 (BR-03/BR-04).
    CheckInApproved(CheckInReceipt),
    /// `onDisplaySend` (BR-05): rincian tagihan untuk layar.
    BillDisplayed(BillDisplay),
    /// `onDisplayQR` (BR-06): QRIS yang harus ditampilkan.
    QrisDisplayed(QrisDisplay),
    /// `onRespInquiryGetOut` dengan status 200 (BR-07).
    ExitApproved(ExitReceipt),
    /// Penolakan atau gangguan.
    Rejected(Rejection),
    /// Peristiwa yang dicatat tetapi bukan bagian alur buka palang.
    Noted(&'static str),
}

/// Hasil check-in yang disetujui.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckInReceipt {
    pub card_number: Option<String>,
    pub uuid_card: Option<String>,
    pub current_balance: Option<i64>,
    pub is_card: bool,
    pub product_name: Option<String>,
}

/// Rincian tagihan (`onDisplaySend`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BillDisplay {
    pub entry_photo_url: Option<String>,
    pub product_name: Option<String>,
    pub doc_no: Option<u64>,
    pub total: Option<i64>,
    pub check_in: Option<String>,
    pub check_out: Option<String>,
    pub duration: Option<String>,
    pub vehicle_number: Option<String>,
    pub member_name: Option<String>,
}

/// QRIS (`onDisplayQR`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QrisDisplay {
    pub qr_text: String,
    pub total: Option<i64>,
    pub doc_no: Option<u64>,
    pub product_name: Option<String>,
    pub check_in: Option<String>,
    pub check_out: Option<String>,
    pub experience: QrisExperience,
}

/// Sumber QRIS yang ditampilkan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QrisExperience {
    /// QRIS datang dari layanan prepaid lewat `onDisplayQR`.
    #[default]
    Merchant,
}

/// Hasil keluar yang berhasil (`onRespInquiryGetOut`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitReceipt {
    pub doc_no: u64,
    pub grand_total: i64,
    pub card_number: Option<String>,
    pub uuid_card: Option<String>,
    pub current_balance: Option<i64>,
    pub product_name: Option<String>,
    pub vehicle_number: Option<String>,
    pub member_name: Option<String>,
    pub member_type: Option<String>,
    pub check_in: Option<String>,
    pub check_out: Option<String>,
    pub duration: Option<String>,
}

/// Penolakan atau gangguan dari prepaid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejection {
    pub code: String,
    pub message: String,
    pub scope: RejectScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectScope {
    CheckIn,
    Exit,
    Payment,
}

impl Rejection {
    /// Kode untuk memilih panduan suara; status numerik HTTP tidak dipakai
    /// karena tidak menjelaskan penyebab.
    pub fn sound_code(&self) -> &str {
        match self.code.as_str() {
            "" | "500" | "201" => "TERJADI_KESALAHAN_TEKNIS",
            "211" => "KENDARAAN_TIDAK_TERDETEKSI",
            code => code,
        }
    }
}

/// Ubah event dari prepaid menjadi pesan terminal.
pub fn translate(event: &str, data: &Value) -> Option<PrepaidEvent> {
    let status = status_of(data);
    match event {
        "onRespInquiryGetIn" => {
            if status == Some(200) {
                let inner = data.get("data").cloned().unwrap_or(Value::Null);
                let result = inner.get("result").cloned().unwrap_or(Value::Null);
                Some(PrepaidEvent::CheckInApproved(CheckInReceipt {
                    card_number: str_at(&inner, "cardNumber")
                        .or_else(|| str_at(&result, "cardNumber")),
                    uuid_card: str_at(&inner, "uidCard").or_else(|| str_at(&result, "uuidCard")),
                    current_balance: int_at(data, "currentBalance"),
                    is_card: data.get("isCard").and_then(Value::as_bool).unwrap_or(true),
                    product_name: str_at(&result, "productName"),
                }))
            } else {
                Some(PrepaidEvent::Rejected(rejection(
                    RejectScope::CheckIn,
                    data,
                )))
            }
        }
        "onDisplaySend" => {
            let data_obj = data.get("data").cloned().unwrap_or(Value::Null);
            let result = data_obj.get("result").cloned().unwrap_or(data_obj);
            Some(PrepaidEvent::BillDisplayed(BillDisplay {
                entry_photo_url: str_at(&result, "entryPhotoUrl"),
                product_name: str_at(&result, "productName"),
                doc_no: int_at(&result, "docNo")
                    .or_else(|| int_at(data, "docNo"))
                    .map(|v| v as u64),
                total: int_at(&result, "nominal")
                    .or_else(|| int_at(&result, "grandTotal"))
                    .or_else(|| int_at(&result, "total")),
                check_in: str_at(&result, "checkInDatetime"),
                check_out: str_at(&result, "checkOutDatetime"),
                duration: duration_text(&result),
                member_name: str_at(&result, "memberName"),
                vehicle_number: str_at(&result, "vehicleNumberIn"),
            }))
        }
        "onDisplayQR" | "onDisplayQr" => {
            let result = data.get("data").cloned().unwrap_or(Value::Null);
            let qr_text = str_at(&result, "qrCode")
                .or_else(|| str_at(&result, "qrText"))
                .unwrap_or_default();
            if qr_text.is_empty() {
                return Some(PrepaidEvent::Rejected(rejection(
                    RejectScope::Payment,
                    data,
                )));
            }
            Some(PrepaidEvent::QrisDisplayed(QrisDisplay {
                qr_text,
                total: int_at(&result, "grandTotal").or_else(|| int_at(&result, "nominal")),
                doc_no: int_at(&result, "docNo").map(|v| v as u64),
                product_name: str_at(&result, "productName"),
                check_in: str_at(&result, "checkInDatetime"),
                check_out: str_at(&result, "checkOutDatetime"),
                experience: QrisExperience::Merchant,
            }))
        }
        "onRespInquiryGetOut" => {
            if status == Some(200) {
                let inner = data.get("data").cloned().unwrap_or(Value::Null);
                let result = inner.get("result").cloned().unwrap_or(inner);
                Some(PrepaidEvent::ExitApproved(exit_from(&result)))
            } else {
                Some(PrepaidEvent::Rejected(rejection(RejectScope::Exit, data)))
            }
        }
        "onErrorPayment" => Some(PrepaidEvent::Rejected(rejection(
            RejectScope::Payment,
            data,
        ))),
        "onRespProcessGateOut" => Some(PrepaidEvent::Noted(
            "proses keluar diterima; bukan izin buka palang",
        )),
        _ => None,
    }
}

fn exit_from(result: &Value) -> ExitReceipt {
    ExitReceipt {
        doc_no: int_at(result, "docNo").unwrap_or(0) as u64,
        grand_total: int_at(result, "grandTotal").unwrap_or(0),
        card_number: str_at(result, "cardNumber"),
        uuid_card: str_at(result, "uuidCard"),
        current_balance: int_at(result, "currentBalance"),
        product_name: str_at(result, "productName"),
        vehicle_number: str_at(result, "vehicleNumberIn"),
        member_name: str_at(result, "memberName"),
        member_type: str_at(result, "memberType"),
        check_in: str_at(result, "checkInDatetime"),
        check_out: str_at(result, "checkOutDatetime"),
        duration: str_at(result, "duration"),
    }
}

fn duration_text(value: &Value) -> Option<String> {
    let duration = value.get("duration")?.as_object()?;
    let number = |name: &str| {
        duration
            .get(name)
            .and_then(Value::as_i64)
            .or_else(|| duration.get(name).and_then(Value::as_str)?.parse().ok())
            .unwrap_or(0)
    };
    Some(format!(
        "{} hari {} jam {} menit {} detik",
        number("Days"),
        number("Hours"),
        number("Minutes"),
        number("Second")
    ))
}

fn rejection(scope: RejectScope, data: &Value) -> Rejection {
    let inner = data.get("data").cloned().unwrap_or(Value::Null);
    let result = inner.get("result").cloned().unwrap_or(Value::Null);
    let code = code_str(data.get("status"))
        .or_else(|| code_str(inner.get("statusCode")))
        .or_else(|| code_str(result.get("statusCode")))
        .or_else(|| code_str(data.get("statusCode")))
        .unwrap_or_default();
    let message = str_at(data, "error")
        .or_else(|| str_at(data, "message"))
        .or_else(|| str_at(&inner, "message"))
        .or_else(|| str_at(&inner, "error"))
        .or_else(|| str_at(&result, "message"))
        .unwrap_or_else(|| "TRANSAKSI GAGAL".into());
    Rejection {
        code,
        message,
        scope,
    }
}

/// Status hasil prepaid, toleran untuk angka atau string.
pub fn status_of(data: &Value) -> Option<i64> {
    match data.get("status")? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn code_str(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn str_at(value: &Value, key: &str) -> Option<String> {
    match value.get(key)? {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn int_at(value: &Value, key: &str) -> Option<i64> {
    match value.get(key)? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_photo_reaches_bill_view() {
        let url = "https://parkir.example/foto/42.jpg";
        let response = serde_json::json!({"data":{"result":{"docNo":42,"entryPhotoUrl":url}}});
        let Some(PrepaidEvent::BillDisplayed(bill)) = translate("onDisplaySend", &response) else {
            panic!("expected inquiry bill");
        };
        let view = crate::controller::core::BillView::from_prepaid(&bill);
        assert_eq!(view.doc_no, Some(42));
        assert_eq!(view.entry_photo_url.as_deref(), Some(url));
    }
    use serde_json::json;

    #[test]
    fn checkin_success_is_approval_data() {
        let data = json!({
            "status": 200,
            "data": { "result": { "productName": "Mobil" }, "cardNumber": "0140 8821 6395", "uidCard": "123" },
            "currentBalance": "50000",
            "isCard": true
        });
        match translate("onRespInquiryGetIn", &data) {
            Some(PrepaidEvent::CheckInApproved(r)) => {
                assert_eq!(r.card_number.as_deref(), Some("0140 8821 6395"));
                assert_eq!(r.current_balance, Some(50_000));
                assert!(r.is_card);
            }
            other => panic!("hasil tak terduga: {other:?}"),
        }
    }

    #[test]
    fn qris_display_is_not_an_exit_approval() {
        let data = json!({
            "status": 200,
            "data": { "qrCode": "000201010212", "grandTotal": 100000, "docNo": 7 }
        });
        match translate("onDisplayQR", &data) {
            Some(PrepaidEvent::QrisDisplayed(qris)) => {
                assert_eq!(qris.total, Some(100_000));
                assert_eq!(qris.doc_no, Some(7));
                assert_eq!(qris.experience, QrisExperience::Merchant);
            }
            other => panic!("QRIS harus menjadi tampilan, bukan izin: {other:?}"),
        }
    }

    #[test]
    fn exit_success_carries_doc_and_amount() {
        let data = json!({
            "status": 200,
            "data": { "result": {
                "docNo": 31, "grandTotal": 3000, "duration": "02 jam 15 menit",
                "productName": "Mobil", "vehicleNumberIn": "B 1234 ABC", "cardNumber": "0140 8821 6395"
            }}
        });
        match translate("onRespInquiryGetOut", &data) {
            Some(PrepaidEvent::ExitApproved(r)) => {
                assert_eq!(r.doc_no, 31);
                assert_eq!(r.grand_total, 3000);
                assert_eq!(r.duration.as_deref(), Some("02 jam 15 menit"));
            }
            other => panic!("hasil tak terduga: {other:?}"),
        }
    }

    #[test]
    fn rejections_keep_the_code_for_sound() {
        let data = json!({ "status": "804F", "data": { "statusCode": "804F", "message": "SALDO TIDAK CUKUP" } });
        match translate("onErrorPayment", &data) {
            Some(PrepaidEvent::Rejected(r)) => {
                assert_eq!(r.code, "804F");
                assert_eq!(r.sound_code(), "804F");
                assert_eq!(r.message, "SALDO TIDAK CUKUP");
                assert_eq!(r.scope, RejectScope::Payment);
            }
            other => panic!("hasil tak terduga: {other:?}"),
        }
    }

    #[test]
    fn reader_timeout_becomes_a_retry_guidance() {
        let data = json!({ "data": { "statusCode": "8004", "message": "READER TIMEOUT" } });
        match translate("onErrorPayment", &data) {
            Some(PrepaidEvent::Rejected(r)) => assert_eq!(r.sound_code(), "8004", "kode {r:?}"),
            other => panic!("hasil tak terduga: {other:?}"),
        }
    }

    #[test]
    fn process_gate_out_is_only_noted() {
        assert!(matches!(
            translate("onRespProcessGateOut", &json!({"status": 200})),
            Some(PrepaidEvent::Noted(_))
        ));
    }

    #[test]
    fn unknown_event_is_ignored() {
        assert!(translate("onSomethingElse", &json!({})).is_none());
    }
}
