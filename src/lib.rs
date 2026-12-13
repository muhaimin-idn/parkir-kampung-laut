//! Terminal gerbang parkir Kampung Laut.
//!
//! * [`config`] — konfigurasi terminal (`konfig-gate.json`).
//! * [`defs`] — palet dan ukuran dari desain FigCraft.
//! * [`domain`] — aturan transaksi dari BRD, tanpa I/O.
//! * [`controller`] — tahap layar, payload prepaid, dan transisi.
//! * [`ledger`] — catatan sesi parkir mode simulasi.
//! * [`nett`] — pemantau gerbang LAN dan klien layanan prepaid.
//! * [`ui`] — layar kiosk (eframe) yang mengikuti desain FigCraft.
//!
//! Pengendali perangkat (serial, printer, suara, loop layanan) hanya
//! tersedia di luar WebAssembly: [`driver`] dan [`runtime`].

pub mod config;
pub mod controller;
pub mod defs;
pub mod domain;
pub mod ledger;
pub mod nett;
pub mod system;
pub mod ui;

#[cfg(not(target_arch = "wasm32"))]
pub mod driver;

#[cfg(not(target_arch = "wasm32"))]
pub mod runtime;
