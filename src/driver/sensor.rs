//! Sensor tanpa sentuh dan loop mobil pada Raspberry Pi.
//!
//! Kode lama memakai pin BCM 2 (sensor tanpa sentuh) dan BCM 3 (loop mobil)
//! lewat `rpi-gpio`. Pengendali di sini membaca pengaturan yang sama dari
//! konfigurasi bila tersedia, dan tidak melakukan apa pun pada mesin tanpa
//! GPIO. Pembacaan GPIO cukup mengubah status; keputusan transaksi tetap di
//! [`crate::controller`].

/// Konfigurasi pin sensor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorPins {
    /// Pin BCM untuk sensor tanpa sentuh (statusTouch == 0 saat aktif).
    pub touchless: u8,
    /// Pin BCM untuk sensor presence/loop mobil.
    pub mobile_loop: u8,
}

impl Default for SensorPins {
    fn default() -> Self {
        // Sama dengan kode lama.
        Self {
            touchless: 2,
            mobile_loop: 3,
        }
    }
}

/// Apakah perangkat ini punya GPIO yang bisa dipakai.
pub fn gpio_available() -> bool {
    cfg!(target_os = "linux")
        && std::path::Path::new("/dev/gpiochip0").exists()
        && std::env::consts::ARCH.starts_with("aarch64")
}

/// Terjemahkan nilai pin (0 = ditekan/ada) ke status logis.
pub fn touch_active(value: u8) -> bool {
    value == 0
}

pub fn loop_detected(value: u8) -> bool {
    value == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_signal_means_present() {
        assert!(touch_active(0));
        assert!(!touch_active(1));
        assert!(loop_detected(0));
        assert!(!loop_detected(1));
    }

    #[test]
    fn default_pins_match_legacy_code() {
        let pins = SensorPins::default();
        assert_eq!(pins.touchless, 2);
        assert_eq!(pins.mobile_loop, 3);
    }
}
