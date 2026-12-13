use serialport::SerialPort;
use std::time::Duration;

pub struct Connection {
    pub port: Box<dyn SerialPort>,
    pub label: String,
    #[cfg(unix)]
    _endpoint: unix::Endpoint,
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::fs::{self, File};
    use std::io;
    use std::os::unix::fs::{symlink, DirBuilderExt};
    use std::path::PathBuf;

    pub(super) struct Endpoint {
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
        pub fn open(_: &str) -> Result<Self, String> {
            let home = std::env::var_os("HOME").ok_or("HOME belum diatur")?;
            let dir = PathBuf::from(home).join(".ureka-simulator");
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
                .map_err(|_| "ttyUreka sedang digunakan simulator lain")?;
            let link = dir.join("ttyUreka");
            match fs::read_link(&link) {
                Ok(path)
                    if path.starts_with("/dev/pts")
                        || path.to_string_lossy().starts_with("/dev/ttys") =>
                {
                    fs::remove_file(&link).map_err(|e| e.to_string())?;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                _ => return Err(format!("Path sudah ada: {}", link.display())),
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
}

#[cfg(windows)]
impl Connection {
    pub fn open(name: &str) -> Result<Self, String> {
        let port = serialport::new(name.trim(), 9600)
            .timeout(Duration::from_millis(2))
            .open()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            port,
            label: name.trim().into(),
        })
    }
}
