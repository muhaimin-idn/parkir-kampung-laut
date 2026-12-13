use std::thread::sleep;
use std::time::Duration;
fn main() {
    let mut reader = parkir_kampung_laut::driver::pcsc::PcscReader::open(None).unwrap();
    println!("reader={}", reader.path());
    println!("TAP DAN TAHAN KARTU SEKARANG (30 detik)...");
    for i in 0..30 {
        let lines = reader.poll_lines();
        if !lines.is_empty() {
            println!("poll {} lines={:?}", i, lines);
        }
        sleep(Duration::from_millis(1000));
    }
    println!("done");
}
