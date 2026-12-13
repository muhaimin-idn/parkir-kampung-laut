# QPROX / OPROX Simulator

Simulator reader serial sesuai dokumen teknis OPROX/QPROX:

- `38400 8N1`
- PTY macOS/Linux: `~/.qprox-simulator/ttyQProx`
- Frame `DLE STX ... LRC DLE ETX`
- Byte stuffing `0x10 -> 0x10 0x10`
- Command `76`, `75`, `42`, `43`, `45`, `47`, `52`, dan `57`

Jalankan:

```sh
./start.sh
```

Pilih `Serial · QProx` pada terminal parkir dan gunakan port:

```text
~/.qprox-simulator/ttyQProx
```

Simulator menyediakan inventori kartu. Kartu dapat ditambah dan dihapus dari
UI dengan data Bank, UID, Card Number, dan Balance. Bank otomatis dipetakan:

```text
BCA     = 01
MANDIRI = 02
BNI     = 03
BRI     = 04
```

UID harus 14 karakter hexadecimal, Card Number harus 16 digit, dan Balance
dipadding kiri menjadi 10 digit. Kartu terpilih dipakai saat simulator
menjawab command reader.

Alur kartu mengikuti reader:

```text
request terminal → simulator menunggu tempel → klik TEMPEL KARTU → response
```

Response manual yang tersedia di bagian atas UI adalah `OK`, `Expired`,
`Unsupported`, dan `Error`. Timeout mengikuti timer reader terminal (15 detik),
bukan pilihan simulator. Untuk command `43`/deduct, response `OK` mengurangi
saldo kartu jika saldo mencukupi; saldo baru langsung terlihat di inventori.
Jika nominal melebihi saldo, simulator otomatis mengirim `804F` dan saldo tidak
berubah.

Log RX/TX ditampilkan dalam format hex.
