//! Pesan status yang tampil di dalam halaman, bukan sebagai toast mengambang.

use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Notices {
    entry: Option<Entry>,
}

struct Entry {
    text: String,
    until: Instant,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Info,
    Warning,
    Error,
}

impl Notices {
    pub fn info(&mut self, text: impl Into<String>) {
        self.push(text.into(), Kind::Info);
    }

    pub fn warn(&mut self, text: impl Into<String>) {
        self.push(text.into(), Kind::Warning);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.push(text.into(), Kind::Error);
    }

    fn push(&mut self, text: String, kind: Kind) {
        let life = if kind == Kind::Error { 8 } else { 4 };
        self.entry = Some(Entry {
            text,
            until: Instant::now() + Duration::from_secs(life),
            kind,
        });
    }

    /// Pesan terbaru yang masih berlaku untuk digambar di halaman.
    pub fn current(&self) -> Option<(&str, Kind)> {
        self.entry
            .as_ref()
            .filter(|entry| entry.until > Instant::now())
            .map(|entry| (entry.text.as_str(), entry.kind))
    }
}
