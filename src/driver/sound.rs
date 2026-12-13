//! Panduan suara.
//!
//! Nama berkas diambil dari kode lama (`sound/*.mp3`). Terminal mencari
//! folder itu di samping executable, lalu memutarnya lewat pemutar sistem.
//! Bila berkas tidak ditemukan, log mencatat teks panduan supaya layar
//! tetap bisa dipakai dan operator tahu suara mana yang dimaksud.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::controller::core::Cue;

/// Lokasi berkas suara untuk satu panduan.
pub fn cue_path(cue: Cue) -> Option<PathBuf> {
    let file = cue.file();
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.join("sound"));
            roots.push(dir.join("assets/sound"));
            roots.push(dir.join("public/sound"));
        }
    }
    roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("public/sound"));
    roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("sound"));
    roots
        .into_iter()
        .map(|root| root.join(file))
        .find(|path| path.is_file())
}

/// Pemutar suara sistem.
pub fn system_player(path: &Path) -> Option<Command> {
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("afplay");
        command.arg(path);
        Some(command)
    }
    #[cfg(target_os = "linux")]
    {
        ["paplay", "aplay", "mpg123", "ffplay"]
            .iter()
            .find_map(|player| {
                if !which(player) {
                    return None;
                }
                let mut command = Command::new(player);
                if *player == "ffplay" {
                    command.args(["-nodisp", "-autoexit", "-loglevel", "quiet"]);
                }
                command.arg(path);
                Some(command)
            })
    }
    #[cfg(target_os = "windows")]
    {
        let mut command = Command::new("powershell");
        command.args(["-NoProfile", "-Command"]).arg(format!(
            "(New-Object Media.SoundPlayer '{}').PlaySync()",
            path.display()
        ));
        Some(command)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = path;
        None
    }
}

#[cfg(target_os = "linux")]
fn which(binary: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(binary).is_file()))
        .unwrap_or(false)
}

/// Putar panduan tanpa memblokir antarmuka.
pub fn play(cue: Cue) -> Result<(), String> {
    spawn(cue).map(|_| ())
}

/// Mulai suara dan kembalikan prosesnya agar pemanggil dapat mengetahui kapan
/// audio selesai, sehingga suara berulang tidak saling menimpa.
pub fn spawn(cue: Cue) -> Result<Child, String> {
    let Some(path) = cue_path(cue) else {
        return Err(format!("berkas suara {} belum ada", cue.file()));
    };
    let Some(mut player) = system_player(&path) else {
        return Err("pemutar suara sistem tidak ditemukan".into());
    };
    player
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("suara gagal diputar: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_files_follow_legacy_names() {
        assert_eq!(Cue::WelcomeIn.file(), "selamat_datang_parkir_in.mp3");
        assert_eq!(Cue::Thanks.file(), "terimakasih.mp3");
        assert_eq!(Cue::ErrorBalance.file(), "saldo_tidak_cukup.mp3");
    }

    #[test]
    fn every_cue_has_a_log_caption() {
        for cue in [
            Cue::WelcomeIn,
            Cue::Thanks,
            Cue::ErrorBalance,
            Cue::ErrorInvalid,
        ] {
            assert!(!cue.caption().is_empty());
            assert!(cue.file().ends_with(".mp3"));
        }
    }
}
