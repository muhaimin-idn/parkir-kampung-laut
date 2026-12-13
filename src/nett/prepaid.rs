//! Klien ke Layanan Prepaid Parkir lewat Socket.IO.
//!
//! Terminal berperan sebagai *pengendali*: ia mengirim perintah (`onInquiryGetInCard`,
//! `onInquiryGetOutCard`, `onPushButton`, `onInquiryGetOut`, `stopReadCard`, …) lalu
//! menerima hasil prepaid (`onRespInquiryGetIn`, `onDisplaySend`, `onDisplayQR`,
//! `onRespInquiryGetOut`, `onErrorPayment`). Nama peristiwa mengikuti layanan
//! prepaid yang sudah berjalan. Penerjemah hasil ada di
//! [`crate::controller::prepaid`] agar bisa diuji tanpa jaringan.

use serde_json::{json, Value};

/// Perintah yang dikirim terminal ke layanan prepaid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrepaidCommand {
    /// BR-02/BR-03: mulai membaca kartu masuk.
    InStart {
        terminal_id: String,
        parking_product_id: String,
        is_one_way_reader: bool,
        card_type_blocked: Vec<String>,
    },
    /// BR-05: cari sesi keluar lewat kartu.
    OutStart {
        terminal_id: String,
        parking_product_id: String,
        is_single_gate: bool,
    },
    /// BR-04: check-in tanpa kartu (tombol tiket / sensor tanpa sentuh).
    TicketIssue {
        terminal_id: String,
        parking_product_id: String,
        ref_id: Option<String>,
    },
    /// BR-05: cari sesi keluar lewat kode tiket yang dipindai.
    TicketInquiry {
        terminal_id: String,
        parking_product_id: String,
        qr_code: String,
    },
    /// BR-06: QRIS yang sudah lunas, diteruskan ke prepaid.
    ConfirmQris {
        terminal_id: String,
        parking_product_id: String,
        qr_code: String,
        transaction_id: Option<String>,
        amount: Option<i64>,
    },
    /// BR-09: hentikan pembacaan kartu.
    StopRead { lane: LaneSignal },
    /// Pembaca satu arah yang tetap aktif: perbarui status lajur.
    LaneChanged { lane: LaneSignal },
    /// Produk aktif berubah (bus/mobil/motor).
    ProductChanged { parking_product_id: String },
    /// Muat ulang aplikasi prepaid setelah konfigurasi berubah.
    RestartApp {
        terminal_id: String,
        app_uid: String,
    },
}

/// Status lajur yang dikirim ke prepaid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneSignal {
    pub loop_detected: bool,
    pub gate_ready: bool,
}

impl PrepaidCommand {
    pub fn event(&self) -> &'static str {
        match self {
            Self::InStart { .. } => "onInquiryGetInCard",
            Self::OutStart { .. } => "onInquiryGetOutCard",
            Self::TicketIssue { .. } => "onPushButton",
            Self::TicketInquiry { .. } => "onInquiryGetOut",
            Self::ConfirmQris { .. } => "onConfirmQris",
            Self::StopRead { .. } => "stopReadCard",
            Self::LaneChanged { .. } => "onLaneChanged",
            Self::ProductChanged { .. } => "onChangeProductID",
            Self::RestartApp { .. } => "onRestartApp",
        }
    }

    pub fn payload(&self) -> Value {
        match self {
            Self::InStart {
                terminal_id,
                parking_product_id,
                is_one_way_reader,
                card_type_blocked,
            } => json!({
                "terminalID": terminal_id,
                "deviceID": terminal_id,
                "paymentID": terminal_id,
                "parkingProductID": parking_product_id,
                "isOneWayReader": is_one_way_reader,
                "cardTypeBlocked": card_type_blocked,
            }),
            Self::OutStart {
                terminal_id,
                parking_product_id,
                is_single_gate,
            } => json!({
                "terminalID": terminal_id,
                "deviceID": terminal_id,
                "paymentID": terminal_id,
                "parkingProductID": parking_product_id,
                "isSinggleGate": is_single_gate,
            }),
            Self::TicketIssue {
                terminal_id,
                parking_product_id,
                ref_id,
            } => json!({
                "terminalID": terminal_id,
                "deviceID": terminal_id,
                "paymentID": terminal_id,
                "parkingProductID": parking_product_id,
                "refId": ref_id,
            }),
            Self::TicketInquiry {
                terminal_id,
                parking_product_id,
                qr_code,
            } => json!({
                "terminalID": terminal_id,
                "deviceID": terminal_id,
                "paymentID": terminal_id,
                "parkingProductID": parking_product_id,
                "qrCode": qr_code,
            }),
            Self::ConfirmQris {
                terminal_id,
                parking_product_id,
                qr_code,
                transaction_id,
                amount,
            } => json!({
                "terminalID": terminal_id,
                "deviceID": terminal_id,
                "paymentID": terminal_id,
                "parkingProductID": parking_product_id,
                "qrCode": qr_code,
                "transactionId": transaction_id,
                "grandTotal": amount,
            }),
            Self::StopRead { lane } | Self::LaneChanged { lane } => json!({
                "loop": lane.loop_detected,
                "gate": lane.gate_ready,
            }),
            Self::ProductChanged { parking_product_id } => json!({
                "parkingProductID": parking_product_id,
            }),
            Self::RestartApp {
                terminal_id,
                app_uid,
            } => json!({
                "terminalID": terminal_id,
                "appUid": app_uid,
            }),
        }
    }
}

/// Status kesehatan layanan prepaid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
    Connected,
    Disconnected(String),
}

impl Connection {
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected)
    }

    pub fn label(&self) -> (&'static str, &'static str) {
        match self {
            Self::Connected => ("Layanan siap", "ok"),
            Self::Disconnected(_) => ("Layanan terputus", "bad"),
        }
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Disconnected(reason) => Some(reason),
            Self::Connected => None,
        }
    }
}
