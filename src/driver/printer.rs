//! Struk keluar lewat printer sistem (CUPS `lp`).
//!
//! BR-08: struk dibuat setelah transaksi keluar berhasil. Isi struk disusun
//! di sini dari hasil prepaid; pengendali mengirimnya ke printer bawaan
//! sistem atau mencetak ke berkas bila `lp` tidak tersedia.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::config::TerminalConfig;
use crate::controller::core::{format_card, rupiah, ReceiptView};

/// Halaman teks struk (80 mm, 32 kolom).
pub fn receipt_text(config: &TerminalConfig, receipt: &ReceiptView, now_wib: &str) -> String {
    let line = "-".repeat(32);
    let mut out = String::new();
    out.push_str(&format!("{}\n", config.location_name));
    out.push_str(&format!("{}\n", config.gate_name));
    out.push_str(&format!("{now_wib}\n"));
    out.push_str(&format!("{line}\n"));
    out.push_str(&format!("Total      : {}\n", rupiah(receipt.total)));
    out.push_str(&format!(
        "Durasi     : {}\n",
        receipt.duration.clone().unwrap_or_else(|| "-".into())
    ));
    out.push_str(&format!(
        "Kartu      : {}\n",
        format_card(receipt.card_number.as_deref())
    ));
    out.push_str(&format!(
        "Kendaraan  : {}\n",
        receipt.product_name.clone().unwrap_or_else(|| "-".into())
    ));
    out.push_str(&format!(
        "Plat       : {}\n",
        receipt.vehicle_number.clone().unwrap_or_else(|| "-".into())
    ));
    out.push_str(&format!(
        "Dokumen    : {}\n",
        receipt
            .doc_no
            .map(|doc| format!("{doc:06}"))
            .unwrap_or_else(|| "-".into())
    ));
    out.push_str(&format!("{line}\n"));
    out.push_str("Terima kasih. Hati-hati di jalan.\n\n\n");
    out
}

/// Cetak struk. Bila `printer` kosong, memakai printer bawaan.
pub fn print(
    config: &TerminalConfig,
    receipt: &ReceiptView,
    now_wib: &str,
    printer: &str,
) -> Result<(), String> {
    let text = receipt_text(config, receipt, now_wib);
    let mut command = Command::new("lp");
    if !printer.trim().is_empty() {
        command.arg("-d").arg(printer.trim());
    }
    command
        .arg("-t")
        .arg(format!(
            "{}-{}",
            config.gate_name.replace(' ', "_"),
            receipt.doc_no.unwrap_or(0)
        ))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("printer tidak tersedia: {error}"))?;
    if let Some(stdin) = child.stdin.as_mut() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|error| format!("struk tidak terkirim: {error}"))?;
    }
    match child.wait_with_output() {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(format!(
            "printer menolak struk: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(error) => Err(format!("printer gagal: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_text_contains_design_fields() {
        let receipt = ReceiptView {
            doc_no: Some(31),
            total: 3_000,
            duration: Some("02 jam 15 menit".into()),
            card_number: Some("0140 8821 6395".into()),
            product_name: Some("Mobil".into()),
            vehicle_number: Some("B 1234 ABC".into()),
        };
        let text = receipt_text(
            &TerminalConfig::default(),
            &receipt,
            "Sabtu, 28 November 2026 04:50:53 WIB",
        );
        assert!(text.contains("Rp. 3.000,-"));
        assert!(text.contains("02 jam 15 menit"));
        assert!(text.contains("0140 8821 6395"));
        assert!(text.contains("B 1234 ABC"));
        assert!(text.contains("000031"));
        assert!(text.contains("Terima kasih"));
    }
}
