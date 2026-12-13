# Ureka Simulator

Aplikasi desktop terpisah untuk menguji terminal parkir dalam mode **operasional**.
Yang disimulasikan adalah pengendali Ureka, bukan pembaca kartu atau layanan prepaid.

## Menjalankan

- **macOS:** buka `dist/Ureka Simulator.app` (build Apple Silicon), atau jalankan `./start.sh` dengan Rust 1.89+.
- **Ubuntu desktop:** pasang Rust 1.89+, `build-essential`, `pkg-config`, `libudev-dev`, `libxkbcommon-dev`, dan `libgl1-mesa-dev`. Jalankan `./start.sh`. Untuk binary mandiri: `cargo build --locked --release`, lalu buka `target/release/ureka-simulator`.
- **Windows:** dengan Rust MSVC dan Visual Studio Build Tools, jalankan `cargo build --locked --release`. Buka `target\release\ureka-simulator.exe`. Sediakan pasangan COM virtual (misalnya com0com); isi port pertama di simulator, lalu pilih **Sambungkan**. Terminal memakai port kedua.

Di macOS/Ubuntu simulator otomatis membuat `~/.ureka-simulator/ttyUreka`.
Klik **Salin port**. Di aplikasi parkir buka **F2 → Perangkat → Ureka serial**,
tempel path lengkap pada **Port serial Ureka**, set baud **9600**, lalu simpan.
Port ini tidak harus muncul di pemindaian adapter USB. Gunakan port lain untuk pembaca kartu.

## Memeriksa lajur

Awalnya `IN1` mati (kosong) dan `IN2` aktif (gerbang siap). Permintaan
`*STATUS#` harus terlihat di RX dan `*STAT0100#` di TX. Jika playlist iklan
aktif, terminal dapat memutar video. Aktifkan **IN1** untuk menghadirkan
kendaraan dan menghentikan iklan. **IN3** dan **IN4** adalah loop mobil dan bus.

Setiap perubahan sakelar mengirim `*INxON#` / `*INxOFF#`. Indikator OUT1
menampilkan perintah `*OPEN1#` atau `*CLOSE1#` terakhir; sensor posisi
gerbang diatur manual lewat IN2. **Putuskan** menutup port. **Sambungkan**
membuatnya kembali di path yang sama.
