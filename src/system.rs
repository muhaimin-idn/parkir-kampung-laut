//! Informasi mesin terminal: alamat IP jaringan dan identitas perangkat.

use std::net::UdpSocket;

/// Alamat IPv4 pertama yang bukan loopback.
pub fn network_ip() -> String {
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        // Tidak mengirim data; connect hanya menentukan rute keluar.
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(address) = socket.local_addr() {
                if !address.ip().is_loopback() {
                    return address.ip().to_string();
                }
            }
        }
    }
    // Cadangan: antarmuka lokal.
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = std::process::Command::new("ifconfig").output() {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix("inet ") {
                    let ip = rest.split_whitespace().next().unwrap_or_default();
                    if !ip.is_empty() && ip != "127.0.0.1" {
                        return ip.to_string();
                    }
                }
            }
        }
    }
    "—".to_string()
}

/// Identitas perangkat untuk lisensi (best effort, tanpa dependensi tambahan).
pub fn hardware_id() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = std::process::Command::new("ioreg")
            .args(["-rd1", "-c", "IOPlatformExpertDevice"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if line.contains("IOPlatformUUID") {
                    let parts: Vec<&str> = line.split('"').collect();
                    // Format: "IOPlatformUUID" = "UUID"
                    if parts.len() >= 4 {
                        let uuid = parts[parts.len() - 2];
                        if uuid.len() >= 16 {
                            return uuid.to_string();
                        }
                    }
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        for path in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
            if let Ok(text) = std::fs::read_to_string(path) {
                let id = text.trim();
                if !id.is_empty() {
                    return id.to_string();
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(output) = std::process::Command::new("reg")
            .args([
                "query",
                r"HKLM\SOFTWARE\Microsoft\Cryptography",
                "/v",
                "MachineGuid",
            ])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if line.contains("MachineGuid") {
                    if let Some(value) = line.split_whitespace().last() {
                        if value.len() >= 16 {
                            return value.to_string();
                        }
                    }
                }
            }
        }
    }
    "—".to_string()
}
