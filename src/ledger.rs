//! Catatan sesi parkir untuk mode simulasi.
//!
//! Aturan tagihan dan kode tiket berada di [`crate::domain`]. Modul ini hanya
//! menyimpan sesi di SQLite supaya sesi bertahan setelah aplikasi ditutup:
//! check-in menolak kode yang sesinya masih terbuka, pencarian sesi keluar
//! memakai kode kartu atau tiket, dan konfirmasi keluar menutup sesi.

use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::domain::VehicleKind;

/// Satu sesi parkir.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: i64,
    /// `KARTU:<nomor>` atau `TIKET:<angka>`; unik selama sesi terbuka.
    pub code: String,
    pub product_code: String,
    pub product_name: String,
    pub card_number: Option<String>,
    pub vehicle_number: Option<String>,
    pub check_in_unix: i64,
    pub check_out_unix: Option<i64>,
    /// Tarif per jam pada saat masuk.
    pub tariff: i64,
    pub status: SessionStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionStatus {
    Open,
    Closed,
}

/// Hasil operasi catatan.
#[derive(Debug, PartialEq, Eq)]
pub enum RecordError {
    Duplicate,
    NotFound,
    AlreadyClosed,
    Storage(String),
}

/// Tarif simulasi per jam. Angka ini hanya untuk mode simulasi; di mode
/// operasional nominal selalu berasal dari layanan prepaid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tariff {
    pub motorcycle_hourly: i64,
    pub car_hourly: i64,
    pub bus_hourly: i64,
    pub daily_threshold_minutes: i64,
    pub daily_cap: i64,
}

impl Default for Tariff {
    fn default() -> Self {
        Self {
            motorcycle_hourly: 2_000,
            car_hourly: 5_000,
            bus_hourly: 10_000,
            daily_threshold_minutes: 1_440,
            daily_cap: 30_000,
        }
    }
}

impl Tariff {
    pub fn hourly(self, kind: VehicleKind) -> i64 {
        match kind {
            VehicleKind::Bus => self.bus_hourly,
            VehicleKind::Car => self.car_hourly,
            VehicleKind::Motorcycle | VehicleKind::Unknown => self.motorcycle_hourly,
        }
    }

    /// Tagihan per jam penuh; minimal satu jam, dibatasi `daily_cap` setelah
    /// melewati ambang harian.
    pub fn amount(self, kind: VehicleKind, minutes: i64) -> i64 {
        let hours = (minutes.max(1) + 59) / 60;
        let raw = hours * self.hourly(kind);
        if minutes > self.daily_threshold_minutes {
            raw.min(self.daily_cap)
        } else {
            raw
        }
    }
}

/// Rincian tagihan untuk layar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bill {
    pub session_id: i64,
    pub code: String,
    pub doc_no: u64,
    pub product_name: String,
    pub total: i64,
    pub check_in_unix: i64,
    pub minutes: i64,
    pub card_number: Option<String>,
    pub vehicle_number: Option<String>,
}

impl Bill {
    pub fn from_session(session: &Session, tariff: Tariff, now: i64, kind: VehicleKind) -> Self {
        let minutes = (now - session.check_in_unix).max(0) / 60;
        Self {
            session_id: session.id,
            code: session.code.clone(),
            doc_no: session.id as u64,
            product_name: session.product_name.clone(),
            total: tariff.amount(kind, minutes),
            check_in_unix: session.check_in_unix,
            minutes,
            card_number: session.card_number.clone(),
            vehicle_number: session.vehicle_number.clone(),
        }
    }
}

/// Catatan sesi.
pub struct Recorder {
    db: Mutex<rusqlite::Connection>,
}

impl Recorder {
    pub fn open(path: Option<&Path>) -> Result<Self, String> {
        let connection = match path {
            Some(path) => {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| format!("folder basis data tidak bisa dibuat: {error}"))?;
                }
                rusqlite::Connection::open(path)
                    .map_err(|error| format!("basis data simulasi tidak bisa dibuka: {error}"))?
            }
            None => rusqlite::Connection::open_in_memory()
                .map_err(|error| format!("basis data dalam memori gagal: {error}"))?,
        };
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS sessions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    code TEXT NOT NULL,
                    product_code TEXT NOT NULL,
                    product_name TEXT NOT NULL,
                    card_number TEXT,
                    vehicle_number TEXT,
                    check_in INTEGER NOT NULL,
                    check_out INTEGER,
                    tariff INTEGER NOT NULL,
                    status TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS sessions_open ON sessions(code, status);",
            )
            .map_err(|error| format!("skema basis data gagal: {error}"))?;
        Ok(Self {
            db: Mutex::new(connection),
        })
    }

    pub fn memory() -> Self {
        Self::open(None).expect("SQLite dalam memori selalu bisa dibuka")
    }

    fn db(&self) -> std::sync::MutexGuard<'_, rusqlite::Connection> {
        self.db
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Check-in baru. Kode yang masih punya sesi terbuka ditolak.
    pub fn check_in(&self, entry: NewSession<'_>) -> Result<Session, RecordError> {
        let db = self.db();
        let open: Option<i64> = db
            .query_row(
                "SELECT id FROM sessions WHERE code = ?1 AND status = 'open'",
                [entry.code],
                |row| row.get(0),
            )
            .ok();
        if open.is_some() {
            return Err(RecordError::Duplicate);
        }
        db.execute(
            "INSERT INTO sessions (code, product_code, product_name, card_number, vehicle_number, check_in, tariff, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'open')",
            rusqlite::params![
                entry.code,
                entry.product_code,
                entry.product_name,
                entry.card_number,
                entry.vehicle_number,
                entry.now,
                entry.hourly
            ],
        )
        .map_err(|error| RecordError::Storage(error.to_string()))?;
        let id = db.last_insert_rowid();
        Ok(Session {
            id,
            code: entry.code.to_string(),
            product_code: entry.product_code.to_string(),
            product_name: entry.product_name.to_string(),
            card_number: entry.card_number.map(str::to_string),
            vehicle_number: entry.vehicle_number.map(str::to_string),
            check_in_unix: entry.now,
            check_out_unix: None,
            tariff: entry.hourly,
            status: SessionStatus::Open,
        })
    }

    pub fn find_open(&self, code: &str) -> Option<Session> {
        self.db()
            .query_row(
                "SELECT id, code, product_code, product_name, card_number, vehicle_number,
                        check_in, check_out, tariff, status
                 FROM sessions WHERE code = ?1 AND status = 'open'",
                [code],
                row_to_session,
            )
            .ok()
    }

    pub fn latest_open(&self) -> Option<Session> {
        self.db()
            .query_row(
                "SELECT id, code, product_code, product_name, card_number, vehicle_number,
                        check_in, check_out, tariff, status
                 FROM sessions WHERE status = 'open' ORDER BY id DESC LIMIT 1",
                [],
                row_to_session,
            )
            .ok()
    }

    pub fn find_by_id(&self, id: i64) -> Option<Session> {
        self.db()
            .query_row(
                "SELECT id, code, product_code, product_name, card_number, vehicle_number,
                        check_in, check_out, tariff, status
                 FROM sessions WHERE id = ?1",
                [id],
                row_to_session,
            )
            .ok()
    }

    pub fn close(&self, id: i64, now: i64) -> Result<(), RecordError> {
        let changed = self
            .db()
            .execute(
                "UPDATE sessions SET status = 'closed', check_out = ?1 WHERE id = ?2 AND status = 'open'",
                rusqlite::params![now, id],
            )
            .map_err(|error| RecordError::Storage(error.to_string()))?;
        if changed == 0 {
            return Err(match self.find_by_id(id) {
                None => RecordError::NotFound,
                Some(_) => RecordError::AlreadyClosed,
            });
        }
        Ok(())
    }

    pub fn open_count(&self) -> i64 {
        self.db()
            .query_row(
                "SELECT COUNT(*) FROM sessions WHERE status = 'open'",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0)
    }

    pub fn total_count(&self) -> i64 {
        self.db()
            .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
            .unwrap_or(0)
    }

    pub fn all_sessions(&self) -> Result<Vec<Session>, String> {
        let db = self.db();
        let mut statement = db
            .prepare(
                "SELECT id, code, product_code, product_name, card_number, vehicle_number,
                        check_in, check_out, tariff, status
                 FROM sessions ORDER BY id",
            )
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], row_to_session)
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }
}

/// Data check-in baru.
pub struct NewSession<'a> {
    pub code: &'a str,
    pub product_code: &'a str,
    pub product_name: &'a str,
    pub card_number: Option<&'a str>,
    pub vehicle_number: Option<&'a str>,
    pub now: i64,
    pub hourly: i64,
}

fn row_to_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<Session> {
    let status: String = row.get(9)?;
    Ok(Session {
        id: row.get(0)?,
        code: row.get(1)?,
        product_code: row.get(2)?,
        product_name: row.get(3)?,
        card_number: row.get(4)?,
        vehicle_number: row.get(5)?,
        check_in_unix: row.get(6)?,
        check_out_unix: row.get(7)?,
        tariff: row.get(8)?,
        status: if status == "closed" {
            SessionStatus::Closed
        } else {
            SessionStatus::Open
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(code: &str, now: i64) -> NewSession<'_> {
        NewSession {
            code,
            product_code: "MKP-MBL-006",
            product_name: "Mobil",
            card_number: Some("0140 8821 6395"),
            vehicle_number: None,
            now,
            hourly: 5_000,
        }
    }

    #[test]
    fn check_in_and_close_round_trip() {
        let recorder = Recorder::memory();
        let session = recorder
            .check_in(entry("KARTU:014088216395", 1_000))
            .expect("check-in");
        let bill = Bill::from_session(
            &session,
            Tariff::default(),
            1_000 + 75 * 60,
            VehicleKind::Car,
        );
        assert_eq!(bill.minutes, 75);
        assert_eq!(bill.total, 10_000, "75 menit dibulatkan ke dua jam");
        recorder.close(session.id, 1_000 + 75 * 60).expect("close");
        assert!(recorder.find_open("KARTU:014088216395").is_none());
        assert_eq!(recorder.open_count(), 0);
    }

    #[test]
    fn duplicate_open_session_is_rejected() {
        let recorder = Recorder::memory();
        recorder.check_in(entry("KARTU:1", 0)).expect("first");
        assert_eq!(
            recorder.check_in(entry("KARTU:1", 10)).unwrap_err(),
            RecordError::Duplicate
        );
    }

    #[test]
    fn closing_twice_reports_already_closed() {
        let recorder = Recorder::memory();
        let session = recorder.check_in(entry("KARTU:2", 0)).expect("check-in");
        recorder.close(session.id, 5).expect("close");
        assert_eq!(
            recorder.close(session.id, 6).unwrap_err(),
            RecordError::AlreadyClosed
        );
        assert_eq!(recorder.close(999, 6).unwrap_err(), RecordError::NotFound);
    }

    #[test]
    fn reopening_after_close_is_allowed() {
        let recorder = Recorder::memory();
        let session = recorder.check_in(entry("KARTU:3", 0)).expect("first");
        recorder.close(session.id, 60).expect("close");
        assert!(recorder.check_in(entry("KARTU:3", 120)).is_ok());
    }

    #[test]
    fn tariff_is_capped_after_daily_threshold() {
        let tariff = Tariff::default();
        assert_eq!(tariff.amount(VehicleKind::Motorcycle, 0), 2_000);
        assert_eq!(tariff.amount(VehicleKind::Motorcycle, 61), 4_000);
        assert_eq!(tariff.amount(VehicleKind::Car, 1_500), 30_000);
    }
}
