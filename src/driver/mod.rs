//! Pengendali perangkat fisik.
//!
//! * [`serial`] — daftar port dan pembaca kartu standar/tiket.
//! * [`ureka`] — pengendali palang Ureka lewat serial.
//! * [`sensor`] — GPIO sensor tanpa sentuh/loop pada Raspberry Pi.
//! * [`printer`] — struk lewat CUPS (`lp`).
//! * [`sound`] — panduan suara dari folder `sound/` sistem lama.

pub mod pcsc;
pub mod printer;
pub mod sensor;
pub mod serial;
pub mod sound;
pub mod ureka;
