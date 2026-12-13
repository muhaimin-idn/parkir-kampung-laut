use serialport::SerialPort;
use std::fs::{self, File};
use std::os::unix::fs::{symlink, DirBuilderExt};
use std::path::PathBuf;
use std::time::Duration;

pub struct Connection {
    pub port: Box<dyn SerialPort>,
    pub label: String,
    _endpoint: Endpoint,
}

struct Endpoint {
    link: PathBuf,
    target: PathBuf,
    _lock: File,
    _slave: serialport::TTYPort,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if fs::read_link(&self.link).ok().as_ref() == Some(&self.target) {
            let _ = fs::remove_file(&self.link);
        }
    }
}

impl Connection {
    pub fn open() -> Result<Self, String> {
        let home = std::env::var_os("HOME").ok_or("HOME belum diatur")?;
        let dir = PathBuf::from(home).join(".qprox-simulator");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|e| e.to_string())?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("port.lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|_| "ttyQProx sedang digunakan simulator lain")?;
        let link = dir.join("ttyQProx");
        match fs::read_link(&link) {
            Ok(target)
                if target.starts_with("/dev/pts")
                    || target.to_string_lossy().starts_with("/dev/ttys") =>
            {
                fs::remove_file(&link).map_err(|e| e.to_string())?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Ok(_) => return Err(format!("Path sudah ada: {}", link.display())),
            Err(error) => return Err(format!("Path tidak bisa dibaca: {error}")),
        }
        let (mut master, slave) = serialport::TTYPort::pair().map_err(|e| e.to_string())?;
        master
            .set_timeout(Duration::from_millis(2))
            .map_err(|e| e.to_string())?;
        let target = PathBuf::from(slave.name().ok_or("PTY tidak memiliki nama")?);
        symlink(&target, &link).map_err(|e| e.to_string())?;
        Ok(Self {
            port: Box::new(master),
            label: link.display().to_string(),
            _endpoint: Endpoint {
                link,
                target,
                _lock: lock,
                _slave: slave,
            },
        })
    }
}
