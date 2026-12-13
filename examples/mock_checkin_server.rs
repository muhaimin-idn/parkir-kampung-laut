use std::io::{Read, Write};
use std::net::TcpListener;

fn main() {
    let listener = TcpListener::bind("127.0.0.1:18090").expect("bind gagal");
    println!("mock check-in server listening on 127.0.0.1:18090");
    for stream in listener.incoming() {
        let mut stream = match stream {
            Ok(s) => s,
            Err(_) => continue,
        };
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap_or(0);
        let request = String::from_utf8_lossy(&buf[..n]);
        println!("REQUEST:\n{}", request);
        let path = request.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("/");
        // parse body
        let body = request.split("\r\n\r\n").nth(1).unwrap_or("").trim();
        let response_body = if path == "/trx/confirm" {
            r#"{"status":200,"message":"Confirm berhasil","data":{"result":{"docNo":12345,"grandTotal":5000,"currentBalance":95000,"productName":"Mobil","duration":"1 jam"}}}"#.to_string()
        } else if path == "/checkin" {
            format!(r#"{{"status":200,"message":"OK","data":{{"checkInDatetime":"{}","accepted":true}}}}"#, chrono_like_now())
        } else {
            r#"{"status":404,"message":"endpoint tidak ditemukan","data":null}"#.to_string()
        };
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response_body.len(),
            response_body
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
        println!("RESPONSE BODY: {}", body);
    }
}

fn chrono_like_now() -> String {
    // reuse logic? simple epoch formatting not needed for mock
    "2026-11-28 21:30:00".to_string()
}
