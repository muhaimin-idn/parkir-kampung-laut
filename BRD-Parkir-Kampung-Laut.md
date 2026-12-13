# Dokumen Kebutuhan Bisnis (BRD) — Alur Parkir Kampung Laut

**Status:** Draf untuk validasi pengelola parkir dan penyedia layanan pembayaran  
**Dasar:** Kode terminal gerbang, layanan prepaid untuk transaksi parkir, dan modul pemantauan pengendali LAN.

## 1. Tujuan dan ruang lingkup

Tujuannya adalah mengaitkan izin melintas dengan transaksi parkir yang disetujui dan memastikan pengendara menerima tagihan untuk sesi yang benar. Pengendara masuk menggunakan kartu atau meminta tiket tanpa kartu. Saat keluar, kartu atau tiket digunakan untuk menemukan sesi parkirnya. Terminal meminta palang membuka setelah layanan menyatakan check-in berhasil atau menyetujui transaksi keluar. Menampilkan tagihan atau QRIS saja belum memberikan izin keluar.

| Pihak | Peran dalam proses |
|---|---|
| Pengendara | Menempatkan kendaraan di area sensor, menempelkan kartu atau meminta/memindai tiket, membayar bila ditagih, dan mengambil bukti transaksi bila diperlukan. |
| Terminal gerbang | Membaca sensor dan pemindai tiket, memilih produk kendaraan, serta meminta transaksi ke Layanan Prepaid Parkir. Terminal menampilkan hasil, memberi panduan suara, mengirim perintah buka palang, dan meminta pencetakan. |
| **Pemantau Gerbang LAN** | Membaca masukan pengendali melalui jaringan dan mengembalikan dua indikator, `door1` dan `door2`, kepada proses yang meminta status. Perintah buka palang tetap dikirim oleh terminal setelah transaksi disetujui. |
| **Layanan Prepaid Parkir** | Menghubungkan terminal, pembaca kartu, dan server parkir lokal. Layanan ini mengajukan check-in kartu atau tiket, meminta tagihan, memproses debit kartu atau hasil pembayaran QRIS, lalu meneruskan hasil transaksi ke terminal. |
| Server parkir lokal | Mencatat sesi masuk, menyediakan ID transaksi, produk, durasi dan nominal saat sesi dicari, serta memberi keputusan atas konfirmasi transaksi keluar. |
| Pengelola parkir dan petugas | Menetapkan produk kendaraan serta konfigurasi lajur dan menyepakati penanganan transaksi atau perangkat yang bermasalah. |

Dokumen mencakup pemantauan lajur, gerbang masuk dan keluar, klasifikasi kendaraan, pembayaran, bukti transaksi, dan persiapan untuk kendaraan berikutnya. Rumus tarif, kebijakan member, dan penyelesaian dana antarbank tidak ditentukan oleh kode yang tersedia.

### Tanggung jawab Layanan Prepaid Parkir

- **Perangkat dan masukan:** Layanan menerima identitas terminal, produk parkir aktif, status loop/gerbang, serta pengaturan pembaca dari terminal. Layanan mencari pembaca serial sesuai konfigurasi dan mencoba menyambung kembali bila perangkat tidak tersedia. Data kartu juga dapat diterima dari pembaca PC/SC. Untuk transaksi tiket, terminal yang mengirimkan permintaan tiket masuk atau kode tiket yang dipindai saat keluar.
- **Hasil ke terminal:** Layanan meneruskan hasil check-in (`onRespInquiryGetIn`), rincian tagihan (`onDisplaySend`), hasil transaksi keluar (`onRespInquiryGetOut`), atau gangguan pembayaran (`onErrorPayment`). Persetujuan check-in atau konfirmasi keluar dari server (`statusCode` `0000`) diteruskan sebagai status `200` pada hasil transaksi yang bersangkutan.
- **Bukti kunjungan:** ID transaksi dari hasil pencarian sesi dipakai untuk konfirmasi keluar. Nomor dokumen (`docNo`) dipakai di layar dan sebagai referensi permintaan foto CCTV, bersama kode unit dan identitas terminal. Layanan meminta foto setelah check-in berhasil, saat sesi keluar ditemukan, dan setelah konfirmasi QRIS berhasil. Persetujuan transaksi tidak bergantung pada keberhasilan foto.

## 2. Alur satu kendaraan

**Loop** adalah sensor keberadaan kendaraan di lajur. **Gerbang siap** berarti sinyal pengendali mengizinkan terminal memulai pembacaan. Posisi fisik palang perlu diperiksa tersendiri; keberhasilan transaksi atau pengiriman perintah buka belum membuktikan palang telah bergerak.

```mermaid
flowchart TD
    LAN["Lajur LAN: pemantau membaca masukan pengendali"] --> A{"Kendaraan terdeteksi dan gerbang siap?"}
    U["Lajur Ureka: status diterima melalui serial"] --> A
    A -->|Belum| W["Tunggu lajur siap"]
    A -->|Ya| B{"Arah gerbang"}
    B -->|Masuk| C["Tempel kartu atau minta tiket melalui sensor tanpa sentuh"]
    C --> D{"Hasil check-in dari server parkir"}
    B -->|Keluar| E["Tempel kartu atau pindai kode pada tiket masuk"]
    E --> F["Prepaid meminta sesi dan tagihan ke server parkir"]
    F -->|Kartu dengan tagihan positif| P["Pembaca mendebit kartu sesuai tagihan"]
    P -->|Debit berhasil| Q["Prepaid meminta konfirmasi keluar ke server parkir"]
    F -->|Tagihan nol| Q
    F -->|QRIS tersedia| G["Pengendara memindai QRIS di layar untuk membayar"]
    G -->|Hasil pembayaran diterima Prepaid| Q
    Q --> H{"Hasil konfirmasi server"}
    D -->|Berhasil| I["Terminal mengirim perintah buka palang"]
    H -->|Berhasil dan gerbang siap| I
    D -->|Ditolak| J["Sampaikan alasan tanpa mengirim perintah buka"]
    P -->|Debit ditolak| J
    H -->|Gagal atau belum terkonfirmasi| N["Terminal belum mendapat izin keluar"]
    I --> K["Kendaraan melintas dan meninggalkan area sensor"]
```

## 3. Kebutuhan operasional

### Persiapan lajur

- **BR-01 — Identitas terminal.** Saat terhubung, layar menerima nama gerbang, nama lokasi/unit, arah masuk atau keluar, dan status sensor. Area QRIS mulai kosong. Layanan Prepaid Parkir menerima identitas terminal, arah gerbang, konfigurasi pembaca kartu, dan status awal sensor.
- **BR-02 — Awal pelayanan.** Saat kendaraan terdeteksi dan gerbang siap, terminal meminta Layanan Prepaid Parkir memproses kartu sesuai arah lajur. Di gerbang masuk, pengendara mendengar sambutan; di gerbang keluar, pengendara diminta menempelkan kartu. Permintaan menyertakan identitas terminal pembayaran dan produk parkir yang berlaku.

### Gerbang masuk

| ID | Langkah pengendara | Respons yang dibutuhkan |
|---|---|---|
| BR-03 | **Masuk dengan kartu.** Pengendara menempelkan kartu. | Pada pembaca serial standar, Prepaid menolak jenis kartu yang diblokir sebelum mengajukan check-in. Untuk check-in, Prepaid mengirim jenis dan identitas kartu, saldo awal, serta waktu masuk ke server tanpa mendebit saldo. Jika server menyetujui, Prepaid menandai hasil sebagai transaksi kartu. Terminal menampilkan **“Cek in berhasil, silakan masuk”**, informasi kartu dan saldo positif bila tersedia, lalu mengirim perintah buka tanpa mencetak tiket masuk otomatis. |
| BR-04 | **Masuk tanpa kartu.** Pengendara mengaktifkan sensor tanpa sentuh (*touchless*) untuk meminta tiket. | Prepaid meminta server mencatat waktu masuk, produk kendaraan, dan referensi trailer bila ada. Setelah berhasil, Prepaid menandai hasil sebagai transaksi tanpa kartu. Terminal mengirim perintah buka dan, jika cetak otomatis aktif, mencetak tiket untuk dipindai saat keluar. Jika check-in ditolak, tidak ada perintah buka. |

### Gerbang keluar

| ID | Tahap | Respons yang dibutuhkan |
|---|---|---|
| BR-05 | **Cari sesi parkir.** Pengendara menempelkan kartu atau mengarahkan kode pada tiket masuk ke pemindai terminal. | Prepaid meminta server mencari sesi berdasarkan identitas kartu atau kode tiket, lalu menggunakan ID transaksi dan nominal dari hasil pencarian. Jika terminal menerima rincian tagihan dengan `docNo`, layar menampilkan nominal, jenis kendaraan, waktu masuk/keluar, dan durasi sesuai data yang tersedia. Nomor polisi dapat diteruskan ke layar bila diterima. |
| BR-06 | **Bayar melalui QRIS, bila ditawarkan.** Pengendara memindai QRIS pada layar memakai aplikasi pembayaran. | Layar menampilkan QRIS, nominal, dan nomor dokumen dari layanan. Selama baru ada QRIS atau tagihan, terminal tidak mengirim perintah buka dan tidak menampilkan “Pembayaran berhasil”. |
| BR-07 | **Terima hasil akhir.** Prepaid meneruskan konfirmasi keluar yang berhasil dari server dan status gerbang masih siap. | Terminal mengirim perintah buka, menampilkan **“Pembayaran berhasil”**, dan menyimpan hasil terakhir untuk pencetakan. Ringkasan dapat memuat nomor dokumen, total, waktu masuk/keluar, durasi, jenis kendaraan, pelat, informasi kartu, saldo positif, serta nama/tipe member bila tersedia. Tanpa hasil keluar yang berhasil, terminal tidak mengirim perintah buka untuk transaksi itu. |
| BR-08 | **Ambil struk keluar.** | Jika cetak otomatis aktif, terminal meminta pencetakan setelah transaksi keluar berhasil. Pengendara juga dapat mengaktifkan sensor tanpa sentuh untuk mencetak hasil keluar terakhir yang masih tersimpan. Cetak otomatis tidak menghapus hasil tersebut; setelah permintaan cetak lewat sensor dijalankan, referensinya dikosongkan. |

**Dasar konfirmasi keluar oleh Layanan Prepaid Parkir:**

| Kondisi tagihan | Tindakan sebelum terminal menerima hasil keluar berhasil |
|---|---|
| Kartu, nominal positif | Prepaid meminta pembaca mendebit sebesar tagihan dari server. Setelah pembaca melaporkan debit berhasil, Prepaid mengirim bukti debit, nominal, serta saldo sebelum dan sesudah debit ke server untuk dikonfirmasi. |
| Kartu atau tiket, nominal nol | Prepaid langsung meminta konfirmasi keluar senilai nol atas ID transaksi tersebut. Pengendara tidak perlu membayar dengan kartu atau QRIS. |
| Pembayaran melalui QRIS | Saat menerima hasil pembayaran (`confirmByQris`), Prepaid meminta pembacaan kartu dihentikan dan mengajukan nominal pembayaran untuk ID transaksi aktif ke server. Jika server menyetujui, Prepaid mengirim `onRespInquiryGetOut` dengan status `200`; jika ditolak, Prepaid mengirim `onErrorPayment`. |

`onDisplaySend` membawa rincian tagihan dan `onDisplayQR` menampilkan QRIS pada terminal. `onRespProcessGateOut` hanya dicatat oleh terminal. Ketiganya belum memberi izin keluar. Penerbit QRIS parkir dan sumber pemberitahuan pembayaran yang memanggil `confirmByQris` belum terlihat pada kode yang tersedia.

### Akhir pelayanan

Panduan suara saat akses diberikan adalah **“Silakan masuk”** di gerbang masuk dan **“Terima kasih”** di gerbang keluar.

**BR-09 — Siapkan lajur untuk kendaraan berikutnya.** Jika gerbang tidak lagi siap atau kendaraan meninggalkan loop, terminal meminta Prepaid menghentikan pembacaan aktif. Pada pembaca satu arah yang tetap aktif, Prepaid memperbarui status lajur untuk menentukan apakah kartu boleh diproses. Saat loop kosong, terminal membersihkan status pemindaian dan permintaan tiket; di lajur keluar, QRIS disembunyikan. Pembersihan layar ini tidak membuktikan tagihan dibatalkan oleh layanan pembayaran.

## 4. Aturan menurut konfigurasi lajur

| Konfigurasi | Dampak pada pelayanan |
|---|---|
| Pengendali palang | Ureka memakai koneksi serial untuk status sensor dan perintah buka. Pada lajur dengan pengendali LAN, pembacaan status mengikuti BR-10. Terminal mengirim perintah buka ke pengendali jaringan sesuai hasil transaksi. |
| Klasifikasi kendaraan | Pada Ureka dengan *multi-loop*, prioritas produk adalah **bus** (`MKP-MBL-008`), lalu **mobil** (`MKP-MBL-006`), lalu **sepeda motor** (produk bawaan terminal). Jika sensor bus dan mobil sama-sama aktif, bus dipilih. Tanpa *multi-loop*, Ureka memakai label “Kendaraan”. Indikator mobil/motor dari GPIO pada jalur non-Ureka tidak dengan sendirinya menetapkan tarif berbeda. |
| Lajur trailer | Permintaan tiket tanpa kartu untuk trailer memiliki syarat tambahan: kendaraan masih terdeteksi, status gerbang sudah beralih dari kondisi siap, sensor tanpa sentuh aktif, dan referensi kartu (`refId`) tersedia. Terminal mengirim referensi tersebut ke Prepaid, yang meneruskannya ke server saat check-in. Sumber awal referensi belum terlihat dalam kode. |
| Gerbang tunggal | Pada mode `isSinggleGate`, terminal tidak membuka sendiri port pemindai tiket keluar. Prepaid memulai pencarian sesi dengan kode tiket kosong. Jika server memberi tagihan positif, Prepaid mengaktifkan pembacaan kartu dan mengirim rincian tagihan ke terminal; jika nol, berlaku konfirmasi tanpa debit. |
| Pembaca satu arah dan PC/SC | Pada check-in melalui kedua jalur ini, Prepaid memeriksa status kendaraan dan kesiapan gerbang. Jika salah satu syarat tidak terpenuhi, Prepaid mengembalikan penolakan `211` tanpa mengajukan check-in ke server. |

### Pemantauan gerbang LAN

**BR-10 — Baca status pengendali LAN.** Setiap kali `startMonitoringGate` dipanggil, pemantau meminta event ID `0` ke pengendali yang ditetapkan dalam konfigurasi terminal. Nilai desimal `InPut` pada respons menentukan hasil berikut:

| Nilai `InPut` | `door1` | `door2` |
|---|---|---|
| `0` | `false` | `false` |
| `16` | `true` | `false` |
| `288` | `false` | `true` |
| Nilai lain | `true` | `true` |

Nilai `Lock` ikut dibaca, tetapi tidak digunakan untuk menentukan kedua indikator. Untuk memulai atau menghentikan pembacaan kartu (BR-02 dan BR-09), terminal parkir memakai status `loop` dan `gate` dari proses pemantau (*worker*). Pemetaan `door1`/`door2` ke kedua status lajur tersebut dan interval pembacaan pada lajur parkir belum ditunjukkan dalam kode yang tersedia.

## 5. Penolakan dan gangguan

| Kondisi | Respons sistem |
|---|---|
| Permintaan status ke pengendali LAN gagal dan fungsi pembaca melaporkan status `500` | Pemantau mengembalikan `door1=false` dan `door2=false`, sama seperti pembacaan `InPut=0`. Dari dua indikator saja, petugas tidak dapat membedakan gangguan koneksi dari pembacaan tersebut atau memastikan posisi palang. |
| Respons pengendali LAN tidak dapat diurai atau tidak memuat `InPut` | Jika isi event tidak dapat diurai, fungsi dapat berakhir tanpa mengembalikan status. Jika isi dapat diurai tetapi `InPut` hilang atau tidak terbaca sebagai angka, kode memakai aturan “Nilai lain” (`true`, `true`). |
| Server parkir: data tidak ditemukan (`0001`, `0004`, `0006`) atau sesi masih ada (`0002`) | Sampaikan penyebab melalui suara dan tampilkan pesan layanan bila layar terhubung. Permintaan yang ditolak tidak menghasilkan perintah buka. |
| Saldo tidak cukup (`804F`), transaksi kartu belum selesai (`8054`), atau transaksi gagal (`0003`) | Sampaikan penyebab yang sesuai. Untuk transaksi keluar, layar menampilkan pesan kesalahan dari layanan dan terminal tidak mengirim perintah buka. |
| Waktu baca kartu habis (`8004`) atau pembaca mengalami gangguan (`80FD`) | Prepaid menangani `8004` pada pembaca dengan mencoba kembali sesuai mode dan kondisi lajur. Untuk `80FD`, gangguan diteruskan dan terminal meminta pengendara mencoba lagi. Kode tanpa panduan suara khusus memakai pesan kesalahan teknis. |
| Layanan mengirim notifikasi gangguan pembayaran (`onErrorPayment`) | Terminal menampilkan pesan jika tersedia, memutar panduan suara sesuai status, dan menjadwalkan permintaan baca kartu ulang sesuai arah setelah **4 detik**. Untuk penolakan check-in kartu biasa, permintaan kartu diulang bila status gerbang dan pemindaian masih aktif. |
| Layanan Prepaid Parkir belum terhubung ke terminal | Pada alur reguler, terminal mencatat bahwa layanan tidak tersedia. Tidak ada persetujuan lokal untuk melanjutkan transaksi. |
| Saldo sudah terdebit, tetapi konfirmasi ke server gagal | Prepaid mengirim rincian debit ke log transaksi lokal (MongoDB) dan tidak mengirim hasil keluar berhasil ke terminal. Catatan ini menjadi bahan penelusuran; pengiriman ulang konfirmasi maupun pengembalian saldo otomatis tidak ditunjukkan oleh kode. |
| Pembayaran disetujui tetapi palang tidak bergerak atau struk tidak keluar | Persetujuan pembayaran dan hasil perangkat harus dibedakan. Prosedur bantuan petugas, verifikasi pembayaran, dan penerbitan bukti pengganti belum ditentukan. |

## 6. Kriteria penerimaan (UAT)

| Uji | Skenario | Kriteria lulus yang dapat diamati |
|---|---|---|
| 01 · BR-01/02 | Layar tersambung; lajur mula-mula kosong, lalu kendaraan tiba. | Nama dan arah gerbang benar, QRIS kosong. Saat loop aktif dan gerbang siap, panduan sesuai arah terdengar dan pembacaan dimulai. |
| 02 · BR-03/04 | Pada gerbang masuk, uji kartu sah dan permintaan tiket tanpa kartu dengan cetak otomatis aktif. | Kedua check-in yang disetujui menghasilkan pesan berhasil dan perintah buka. Hanya transaksi tanpa kartu menghasilkan tiket cetak. |
| 03 · BR-05/07 | Pengendara keluar dengan kartu dan tagihan positif saat gerbang siap. | Nominal debit sesuai tagihan. Setelah server mengonfirmasi bukti debit, terminal menampilkan “Pembayaran berhasil” untuk nomor dokumen tersebut dan mengirim perintah buka. |
| 04 · BR-05/06/07 | Pindai tiket masuk, tampilkan QRIS, lalu selesaikan pembayaran. | Saat QRIS tampil, nominal dan nomor dokumen cocok dengan tagihan dan belum ada perintah buka. Setelah hasil akhir untuk transaksi itu diterima dan gerbang siap, terminal mengirim perintah buka. |
| 05 · BR-03/07 | Layanan menolak check-in karena sesi masih ada, atau menolak keluar karena saldo tidak cukup. | Pengendara mendapat alasan yang sesuai; tidak ada perintah buka dari respons penolakan. |
| 06 · BR-08 | Cetak otomatis dimatikan; setelah keluar berhasil, aktifkan sensor cetak dua kali tanpa transaksi baru. | Tidak ada cetak otomatis. Aktivasi pertama meminta struk hasil terakhir; aktivasi kedua tidak meminta struk yang sama lagi. |
| 07 · BR-09 | Kendaraan meninggalkan loop di gerbang keluar ketika QRIS masih tampil dan pembaca standar aktif. | Pembacaan berhenti dan QRIS lama hilang dari layar. |
| 08 · Klasifikasi | Pada Ureka *multi-loop*, uji sensor bus+mobil, mobil saja, lalu kendaraan tanpa kedua penanda kelas. | Permintaan transaksi masing-masing memakai produk bus, mobil, lalu produk bawaan sepeda motor. |
| 09 · BR-03 | Pengendara menempelkan jenis kartu yang diblokir pada pembaca serial standar di gerbang masuk. | Prepaid melaporkan kartu tidak didukung; tidak ada permintaan check-in ke server atau perintah buka dari terminal. |
| 10 · BR-05/07 | Server mengembalikan tagihan nol, masing-masing untuk sesi kartu dan sesi tiket. | Prepaid meminta konfirmasi senilai nol untuk ID transaksi hasil pencarian tanpa mendebit kartu atau menunggu QRIS. Izin keluar diberikan setelah server menyetujui dan gerbang siap. |
| 11 · BR-07 | Pembaca melaporkan debit berhasil, tetapi server gagal mengonfirmasi. | Rincian debit tersedia untuk ditelusuri di log lokal. Tidak ada hasil keluar berhasil atau perintah buka untuk transaksi tersebut. |
| 12 · BR-10 | Bandingkan pembacaan LAN untuk `InPut` bernilai `0`, `16`, `288`, dan satu nilai numerik lain. | Setiap pasangan `door1`/`door2` sesuai tabel BR-10. Perubahan `Lock` saja tidak mengubah hasil. |
| 13 · BR-10 | Bandingkan pembacaan `InPut=0` dengan kegagalan komunikasi yang dilaporkan sebagai `500`. | Keduanya mengembalikan `false`/`false`. Pemantauan saja tidak menghasilkan perintah buka pada kedua kondisi tersebut. |

## 7. Keputusan sebelum persetujuan operasional

| Pemilik keputusan | Hal yang perlu disepakati |
|---|---|
| Pengelola parkir | Tarif dan kebijakan member per produk; penanganan tiket hilang, tiket gagal tercetak, atau check-in tanpa kartu ketika cetak otomatis dimatikan. |
| Penyedia pembayaran dan pengelola | Sumber hasil pelunasan QRIS serta cara mencocokkan ID transaksi, nomor dokumen, dan nominal sebelum hasil diteruskan ke Prepaid. Sepakati masa berlaku tagihan, penanganan hasil terlambat/ganda, dan siapa yang menyelesaikan kasus saldo terdebit tetapi konfirmasi server belum berhasil. |
| Tim perangkat dan petugas | Cocokkan `door1`/`door2` dengan sensor kendaraan dan sinyal kesiapan gerbang di lajur LAN. Sepakati cara mengenali koneksi putus atau bacaan tidak valid, memverifikasi posisi fisik palang, dan menangani transaksi yang sudah disetujui ketika palang atau printer gagal. |
| Tim integrasi | Sumber referensi kartu untuk trailer, cara server memilih sesi gerbang tunggal ketika kode tiket kosong, penerapan daftar blokir pada pembaca satu arah/PC/SC, serta pemrosesan tiket jika dipindai saat status loop/gerbang Ureka tidak berubah. |
