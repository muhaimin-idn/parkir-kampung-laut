//! Pembaca kartu PC/SC (mis. ACS ACR122/ACR125).
//!
//! UID kartu dibaca lewat layanan PC/SC (macOS framework, Windows winscard,
//! Linux pcsclite) dan dikirim sebagai baris kode yang sama dengan pembaca
//! serial, sehingga lapisan controller tidak perlu diubah. Pustaka diikat
//! saat kompilasi; bila tidak tersedia, pembaca melaporkan "layanan PC/SC
//! tidak tersedia" saat dibuka.

#[cfg(target_os = "macos")]
#[link(name = "PCSC", kind = "framework")]
extern "system" {}
#[cfg(all(unix, not(target_os = "macos")))]
#[link(name = "pcsclite")]
extern "system" {}
#[cfg(target_os = "windows")]
#[link(name = "winscard")]
extern "system" {}

use std::ffi::{c_char, c_long, c_ulong, CString};
use std::sync::OnceLock;

use cbc::Encryptor as CbcEncryptor;
use des::cipher::{BlockDecryptMut, BlockEncryptMut, KeyInit, KeyIvInit};
use des::{Des, TdesEde3};

const SCARD_S_SUCCESS: c_long = 0;
const SCARD_SHARE_SHARED: c_ulong = 2;
const SCARD_STATE_UNAWARE: u32 = 0;
const SCARD_STATE_PRESENT: u32 = 0x00000020;
const SCARD_LEAVE_CARD: c_ulong = 0;

type Handle = usize;

#[repr(C)]
struct ScardReaderState {
    sz_reader: *const c_char,
    user_data: *mut u8,
    current_state: u32,
    event_state: u32,
    atr: [u8; 36],
    atr_length: u32,
}

#[repr(C)]
struct ScardIoRequest {
    dw_protocol: u32,
    cb_pci_length: u32,
}

extern "system" {
    fn SCardEstablishContext(
        scope: c_ulong,
        reserved1: *const u8,
        reserved2: *const u8,
        context: *mut Handle,
    ) -> c_long;
    fn SCardReleaseContext(context: Handle) -> c_long;
    fn SCardListReaders(
        context: Handle,
        groups: *const c_char,
        readers: *mut u8,
        length: *mut c_ulong,
    ) -> c_long;
    fn SCardConnect(
        context: Handle,
        reader: *const c_char,
        share: c_ulong,
        preferred: c_ulong,
        card: *mut Handle,
        protocol: *mut c_ulong,
    ) -> c_long;
    fn SCardDisconnect(card: Handle, disposition: c_ulong) -> c_long;
    fn SCardGetStatusChange(
        context: Handle,
        timeout: c_ulong,
        states: *mut ScardReaderState,
        count: c_ulong,
    ) -> c_long;
    fn SCardTransmit(
        card: Handle,
        send_pci: *const ScardIoRequest,
        send_buffer: *const u8,
        send_length: c_ulong,
        recv_pci: *mut ScardIoRequest,
        recv_buffer: *mut u8,
        recv_length: *mut c_ulong,
    ) -> c_long;
}

struct Service {
    context: Handle,
}

fn service() -> Option<&'static Service> {
    static SERVICE: OnceLock<Option<Service>> = OnceLock::new();
    SERVICE.get_or_init(establish).as_ref()
}

fn establish() -> Option<Service> {
    let mut context: Handle = 0;
    let code =
        unsafe { SCardEstablishContext(0, std::ptr::null(), std::ptr::null(), &mut context) };
    (code == SCARD_S_SUCCESS).then_some(Service { context })
}

impl Drop for Service {
    fn drop(&mut self) {
        unsafe { SCardReleaseContext(self.context) };
    }
}

pub fn available() -> bool {
    service().is_some()
}

/// Daftar nama pembaca PC/SC yang terpasang.
pub fn list_readers() -> Result<Vec<String>, String> {
    let service = service().ok_or_else(|| "layanan PC/SC tidak tersedia".to_string())?;
    list_readers_inner(service.context)
}

#[derive(Clone, Debug)]
pub struct PcscCard {
    pub uid: String,
    pub card_type: String,
    pub card_number: String,
    pub balance: i64,
}

pub struct PcscReader {
    names: Vec<String>,
    selected: Option<usize>,
    last_uid: Option<String>,
    last_card: Option<PcscCard>,
}

impl PcscReader {
    pub fn open(selected: Option<&str>) -> Result<Self, String> {
        let service = service().ok_or_else(|| "layanan PC/SC tidak tersedia".to_string())?;
        let names = list_readers_inner(service.context)?;
        if names.is_empty() {
            return Err("tidak ada pembaca PC/SC terpasang".into());
        }
        let selected = selected
            .and_then(|name| names.iter().position(|item| item == name))
            .or_else(|| (names.len() == 1).then_some(0));
        Ok(Self {
            names,
            selected,
            last_uid: None,
            last_card: None,
        })
    }

    pub fn path(&self) -> String {
        self.selected
            .and_then(|index| self.names.get(index))
            .cloned()
            .unwrap_or_else(|| "PC/SC".into())
    }

    pub fn reader_count(&self) -> usize {
        self.names.len()
    }

    pub fn poll_lines(&mut self) -> Vec<String> {
        let index = match self.selected {
            Some(index) => index,
            None => return Vec::new(),
        };
        let Some(name) = self.names.get(index).cloned() else {
            return Vec::new();
        };
        let Ok(reader_cstr) = CString::new(name) else {
            return Vec::new();
        };
        let service = match service() {
            Some(service) => service,
            None => return Vec::new(),
        };
        let mut state = ScardReaderState {
            sz_reader: reader_cstr.as_ptr(),
            user_data: std::ptr::null_mut(),
            current_state: SCARD_STATE_UNAWARE,
            event_state: 0,
            atr: [0; 36],
            atr_length: 36,
        };
        let status_rc = unsafe { SCardGetStatusChange(service.context, 0, &mut state, 1) };
        if status_rc != SCARD_S_SUCCESS && status_rc != 0x00000000 {
            // timeout/no change is acceptable; continue to try connect.
        }
        if state.event_state & SCARD_STATE_PRESENT == 0 {
            if self.last_uid.is_some() {
                eprintln!("pcsc: kartu ditarik");
            }
            self.last_uid = None;
            self.last_card = None;
            return Vec::new();
        }
        // Sudah dibaca sekali selama kartu masih tertempel: jangan ulangi.
        if self.last_uid.is_some() {
            return Vec::new();
        }
        eprintln!("pcsc: kartu terdeteksi");
        let mut card: Handle = 0;
        let mut protocol: c_ulong = 0;
        let code = unsafe {
            SCardConnect(
                service.context,
                reader_cstr.as_ptr(),
                SCARD_SHARE_SHARED,
                3,
                &mut card,
                &mut protocol,
            )
        };
        if code != SCARD_S_SUCCESS {
            self.last_uid = None;
            return Vec::new();
        }
        let result = read_pcsc_card(card, protocol);
        unsafe { SCardDisconnect(card, SCARD_LEAVE_CARD) };
        let (uid, card_code, balance) = match result {
            Ok(value) => value,
            Err(_) => {
                self.last_uid = None;
                self.last_card = None;
                return Vec::new();
            }
        };
        if self.last_uid.as_deref() == Some(uid.as_str()) {
            return Vec::new();
        }
        let card_type = card_code.split('|').next().unwrap_or("").to_string();
        let card_no = card_code.split('|').nth(1).unwrap_or("").to_string();
        eprintln!(
            "pcsc: cardNo={} uidCard={} cardType={}",
            card_no, uid, card_type
        );
        self.last_uid = Some(uid.clone());
        self.last_card = Some(PcscCard {
            uid,
            card_type: card_code.split('|').next().unwrap_or("00").to_string(),
            card_number: card_code.split('|').nth(1).unwrap_or("").to_string(),
            balance,
        });
        vec![card_code]
    }

    pub fn last_card(&self) -> Option<PcscCard> {
        self.last_card.clone()
    }

    pub fn forget_pending(&mut self) {
        // Kartu PC/SC tetap dianggap sudah dibaca sampai benar-benar
        // ditarik; jangan reset last_uid di sini.
    }

    pub fn nudge(&mut self) {}

    pub fn select_first(&mut self) {
        if self.selected.is_none() && !self.names.is_empty() {
            self.selected = Some(0);
        }
    }

    pub fn card_present(&self) -> bool {
        self.last_uid.is_some()
    }
}

fn list_readers_inner(context: Handle) -> Result<Vec<String>, String> {
    let mut length: c_ulong = 0;
    let code =
        unsafe { SCardListReaders(context, std::ptr::null(), std::ptr::null_mut(), &mut length) };
    if code != SCARD_S_SUCCESS || length == 0 {
        return Ok(Vec::new());
    }
    let mut buffer = vec![0u8; length as usize];
    let code =
        unsafe { SCardListReaders(context, std::ptr::null(), buffer.as_mut_ptr(), &mut length) };
    if code != SCARD_S_SUCCESS {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    let mut start = 0usize;
    while start < buffer.len() {
        let end = start
            + buffer[start..]
                .iter()
                .position(|b| *b == 0)
                .unwrap_or(buffer.len() - start);
        if end == start {
            break;
        }
        if let Ok(name) = String::from_utf8(buffer[start..end].to_vec()) {
            names.push(name);
        }
        start = end + 1;
    }
    Ok(names)
}

fn transmit(
    card: Handle,
    protocol: c_ulong,
    apdu: &[u8],
    max_recv: usize,
) -> Result<Vec<u8>, String> {
    let send_pci = ScardIoRequest {
        dw_protocol: protocol as u32,
        cb_pci_length: std::mem::size_of::<ScardIoRequest>() as u32,
    };
    let mut recv_pci = ScardIoRequest {
        dw_protocol: 0,
        cb_pci_length: std::mem::size_of::<ScardIoRequest>() as u32,
    };
    let mut recv = vec![0u8; max_recv];
    let mut recv_len = max_recv as c_ulong;
    let rc = unsafe {
        SCardTransmit(
            card,
            &send_pci,
            apdu.as_ptr(),
            apdu.len() as c_ulong,
            &mut recv_pci,
            recv.as_mut_ptr(),
            &mut recv_len,
        )
    };
    if rc != SCARD_S_SUCCESS {
        return Err(format!("SCardTransmit gagal: {rc}"));
    }
    recv.truncate(recv_len as usize);
    Ok(recv)
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{:02X}", byte));
    }
    out
}

fn from_hex(text: &str) -> Result<Vec<u8>, String> {
    if text.len() % 2 != 0 {
        return Err("hex ganjil".into());
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    for chunk in text.as_bytes().chunks(2) {
        let value = u8::from_str_radix(std::str::from_utf8(chunk).unwrap_or(""), 16)
            .map_err(|_| "hex tidak valid".to_string())?;
        out.push(value);
    }
    Ok(out)
}

fn send_apdu(card: Handle, protocol: c_ulong, hex: &str) -> Result<String, String> {
    let apdu = from_hex(hex)?;
    let recv = transmit(card, protocol, &apdu, 256)?;
    Ok(to_hex(&recv))
}

fn get_uid(card: Handle, protocol: c_ulong) -> Result<String, String> {
    let data = send_apdu(card, protocol, "FFCA000000")?;
    if data.len() < 4 {
        return Err("UID tidak ditemukan".into());
    }
    let uid = data[..data.len() - 4].to_string();
    Ok(format!("{:0>14}", uid.to_uppercase()))
}

#[allow(unused_assignments)]
fn get_card_type(card: Handle, protocol: c_ulong) -> Result<(String, String), String> {
    let mut card_type = "00".to_string();
    let mut card_number = "00000000000000".to_string();

    let bri = send_apdu(card, protocol, "905A00000301000000").unwrap_or_default();
    if bri == "9100" {
        card_type = "04".to_string();
    } else {
        let bni = send_apdu(card, protocol, "00A4040008A000424E4910000100").unwrap_or_default();
        if bni == "9000" {
            card_type = "03".to_string();
        } else {
            let mandiri =
                send_apdu(card, protocol, "00A40400080000000000000001").unwrap_or_default();
            if mandiri.len() >= 4 && &mandiri[mandiri.len() - 4..] == "9000" {
                card_type = "02".to_string();
            } else {
                let bca = send_apdu(card, protocol, "00A404000BA0000000180F0000018001")
                    .unwrap_or_default();
                if bca.len() >= 4 && &bca[bca.len() - 4..] == "9000" {
                    card_type = "01".to_string();
                } else {
                    let dki =
                        send_apdu(card, protocol, "00A4040008A0000005714E4A43").unwrap_or_default();
                    if dki.len() >= 4 && &dki[dki.len() - 4..] == "9000" {
                        card_type = "05".to_string();
                        if dki.len() >= 32 {
                            if dki.len() >= 32 {
                                card_number = dki[16..32].to_string();
                            }
                        }
                    } else {
                        card_type = "00".to_string();
                    }
                }
            }
        }
    }
    Ok((card_type, card_number))
}

fn to_little_endian(data: &str) -> String {
    if data.len() < 6 {
        return data.to_string();
    }
    format!("{}{}{}", &data[4..6], &data[2..4], &data[0..2])
}

fn binary_agent(str_value: &str) -> String {
    let mut out = String::new();
    for chunk in str_value.as_bytes().chunks(2) {
        if chunk.len() == 2 {
            out.push(chunk[1] as char);
        }
    }
    out
}

fn get_card_number(
    card_type: &str,
    card: Handle,
    protocol: c_ulong,
    pan: &str,
    uid_card: &str,
) -> Result<(String, i64), String> {
    let mut card_number = pan.to_string();
    let mut balance = 0i64;
    match card_type {
        "01" => {
            let res = send_apdu(card, protocol, "00A4010002020012").unwrap_or_default();
            if res.len() >= 4 && &res[res.len() - 4..] == "9000" {
                let res = send_apdu(card, protocol, "00B081008E").unwrap_or_default();
                if res.len() >= 4 && &res[res.len() - 4..] == "9000" {
                    if res.len() >= 240 {
                        card_number = binary_agent(&res[208..240]);
                    }
                    let res = send_apdu(card, protocol, "803200030400000000").unwrap_or_default();
                    if res.len() >= 4 && &res[res.len() - 4..] == "9000" {
                        if res.len() >= 8 {
                            balance = i64::from_str_radix(&res[2..8], 16).unwrap_or(0);
                        }
                    }
                }
            }
        }
        "02" => {
            let resp = send_apdu(card, protocol, "00B300003F").unwrap_or_default();
            if resp.len() >= 4 && &resp[resp.len() - 4..] == "9000" {
                if resp.len() >= 16 {
                    if resp.len() >= 16 {
                        card_number = resp[..16].to_string();
                    }
                }
                let resp = send_apdu(card, protocol, "00B500000A").unwrap_or_default();
                if resp.len() >= 4 && &resp[resp.len() - 4..] == "9000" {
                    balance = i64::from_str_radix(&to_little_endian(&resp[..6]), 16).unwrap_or(0);
                }
            }
        }
        "03" => {
            let resp = send_apdu(card, protocol, "0084000008").unwrap_or_default();
            if resp.len() >= 4 && &resp[resp.len() - 4..] == "9000" {
                let crn = resp[..16].to_string();
                let resp = send_apdu(card, protocol, &format!("903203000A1201{}00", crn))
                    .unwrap_or_default();
                if resp.len() >= 4 && &resp[resp.len() - 4..] == "9000" {
                    if resp.len() >= 32 {
                        card_number = resp[16..32].to_string();
                    }
                    balance = i64::from_str_radix(&resp[4..10], 16).unwrap_or(0);
                }
            }
        }
        "04" => {
            let resp = send_apdu(card, protocol, "90BD0000070000000017000000").unwrap_or_default();
            if resp.len() >= 4 && &resp[resp.len() - 4..] == "9100" {
                if resp.len() >= 22 {
                    card_number = resp[6..22].to_string();
                }
                let resp = send_apdu(card, protocol, "905A00000303000000").unwrap_or_default();
                if resp.len() < 4 || &resp[resp.len() - 4..] != "9100" {
                    return Ok((card_number, balance));
                }
                let resp = send_apdu(card, protocol, "900A0000010000").unwrap_or_default();
                if resp.len() < 4 || &resp[resp.len() - 4..] != "91AF" {
                    return Ok((card_number, balance));
                }
                let key_card = &resp[..resp.len() - 4];
                let str_enkripsi = enkripsi(
                    &(card_number.clone() + uid_card + "FF"),
                    "0000030080000000",
                    key_card,
                );
                let resp = send_apdu(card, protocol, &format!("90AF000010{}00", str_enkripsi))
                    .unwrap_or_default();
                if resp.len() < 4 || &resp[resp.len() - 4..] != "9100" {
                    return Ok((card_number, balance));
                }
                let resp = send_apdu(card, protocol, "906C0000010000").unwrap_or_default();
                if resp.len() < 4 || &resp[resp.len() - 4..] != "9100" {
                    return Ok((card_number, balance));
                }
                balance = i64::from_str_radix(&to_little_endian(&resp[..resp.len() - 4]), 16)
                    .unwrap_or(0);
            }
        }
        "05" => {
            balance = pan.parse().unwrap_or(0);
            let resp = send_apdu(card, protocol, "904C000004").unwrap_or_default();
            if resp.len() >= 4 && &resp[resp.len() - 4..] == "9000" {
                balance = i64::from_str_radix(&resp[..8], 16).unwrap_or(balance);
            }
        }
        _ => {}
    }
    let _ = uid_card;
    Ok((card_number, balance))
}

fn read_pcsc_card(card: Handle, protocol: c_ulong) -> Result<(String, String, i64), String> {
    let uid = get_uid(card, protocol)?;
    let (card_type, initial_pan) = get_card_type(card, protocol)?;
    let (card_number, balance) = if card_type == "00" {
        ("00000000000000".to_string(), 0)
    } else {
        match get_card_number(&card_type, card, protocol, &initial_pan, &uid) {
            Ok((number, bal)) => (number, bal),
            Err(_) => (initial_pan, 0),
        }
    };
    Ok((uid, format!("{}|{}", card_type, card_number), balance))
}

impl std::fmt::Debug for PcscReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcscReader")
            .field("names", &self.names)
            .field("selected", &self.selected)
            .finish()
    }
}

fn hex_decode(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() / 2);
    for chunk in s.as_bytes().chunks(2) {
        if chunk.len() == 2 {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(chunk).unwrap_or(""), 16) {
                out.push(v);
            }
        }
    }
    out
}

fn hex_encode(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len() * 2);
    for byte in b {
        out.push_str(&format!("{:02X}", byte));
    }
    out
}

fn xor_hex(a: &str, b: &str) -> String {
    let ba = hex_decode(a);
    let bb = hex_decode(b);
    let len = ba.len().max(bb.len());
    let mut out = vec![0u8; len];
    for i in 0..len {
        let x = if i < ba.len() { ba[i] } else { 0 };
        let y = if i < bb.len() { bb[i] } else { 0 };
        out[i] = x ^ y;
    }
    hex_encode(&out)
}

fn encrypt_3des(plaintext_hex: &str, key_hex: &str, iv_hex: &str) -> String {
    let mut key = key_hex.to_string();
    if key.len() != 48 {
        if key.len() == 32 {
            key = format!("{}{}", key, &key[..16]);
        } else if key.len() == 16 {
            key = format!("{}{}{}", key, key, key);
        } else {
            key = "00000000000000000000000000000000".to_string();
        }
    }
    let key_bytes = hex_decode(&key);
    let iv_bytes = hex_decode(iv_hex);
    let plaintext = hex_decode(plaintext_hex);
    let enc = CbcEncryptor::<TdesEde3>::new_from_slices(&key_bytes, &iv_bytes).unwrap();
    let mut buf = plaintext.clone();
    buf.resize(plaintext.len() + 8, 0);
    let ct = enc
        .encrypt_padded_mut::<des::cipher::block_padding::Pkcs7>(&mut buf, plaintext.len())
        .unwrap();
    hex_encode(ct)
}

fn des_ecb_decrypt(ciphertext_hex: &str, key_hex: &str) -> String {
    let key_bytes = hex_decode(key_hex);
    let mut data = hex_decode(ciphertext_hex);
    if key_bytes.len() == 8 {
        if let Ok(mut cipher) = Des::new_from_slice(&key_bytes) {
            for chunk in data.chunks_mut(8) {
                if chunk.len() == 8 {
                    cipher.decrypt_block_mut(chunk.into());
                }
            }
        }
    }
    hex_encode(&data)
}

fn encrypt_des(plaintext_hex: &str, key: &str) -> String {
    let key1 = &key[..16.min(key.len())];
    let a2 = des_ecb_decrypt(plaintext_hex, key1); // NOTE: Node uses decryptDes(plaintextHex, key1)
                                                   // Actually Node: a2 = decryptDes(plaintextHex, key1)
    let secret_key = if key.len() >= 32 { &key[16..32] } else { key1 };
    let data = hex_decode(&a2);
    let mut encrypted = data.clone();
    if hex_decode(secret_key).len() == 8 {
        if let Ok(mut cipher) = Des::new_from_slice(&hex_decode(secret_key)) {
            for chunk in encrypted.chunks_mut(8) {
                if chunk.len() == 8 {
                    cipher.encrypt_block_mut(chunk.into());
                }
            }
        }
    }
    let enc_hex = hex_encode(&encrypted);
    des_ecb_decrypt(&enc_hex, key1)
}

pub fn enkripsi(text: &str, secret: &str, iv: &str) -> String {
    let encrypt_level1 = encrypt_level1(text, secret);
    let a2 = encrypt_des(iv, &encrypt_level1);
    let xor_input = xor_hex("1122334455667788", iv);
    let a3 = encrypt_des(&xor_input, &encrypt_level1);
    let a4 = xor_hex(&(a2[2..16].to_string() + &a2[0..2]), &a3);
    let result = format!("{}{}", a3, encrypt_des(&a4, &encrypt_level1));
    result.to_uppercase()
}

fn encrypt_level1(str: &str, str2: &str) -> String {
    let encrypt1 = encrypt_3des(str, "C19650206D25028919900408BD198925", "0000000000000000");
    let encrypt1 = &encrypt1[..encrypt1.len().min(32)];
    encrypt_3des(encrypt1, "E19920217C0720092002F0330F260610", str2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_probe_does_not_panic() {
        let _ = available();
    }

    #[test]
    fn reader_without_service_reports_error() {
        if available() {
            return;
        }
        assert!(PcscReader::open(None).is_err());
    }
}
