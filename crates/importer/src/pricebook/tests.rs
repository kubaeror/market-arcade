use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::thread;

use super::build::{PriceCents, RawItem, decimal_to_cents, parse_rows};
use super::http_get_brotli;

#[test]
fn decimal_to_cents_is_exact_and_rounds_half_up() {
    assert_eq!(decimal_to_cents("0"), Some(0));
    assert_eq!(decimal_to_cents("0.02"), Some(2));
    assert_eq!(decimal_to_cents("2.45"), Some(245));
    assert_eq!(decimal_to_cents("12.3"), Some(1_230));
    assert_eq!(decimal_to_cents("175016.36"), Some(17_501_636));
    assert_eq!(decimal_to_cents("0.004"), Some(0));
    assert_eq!(decimal_to_cents("0.005"), Some(1));
    assert_eq!(decimal_to_cents("1.234"), Some(123));
    assert_eq!(decimal_to_cents("10000000"), Some(1_000_000_000));
}

#[test]
fn decimal_to_cents_rejects_negative_malformed_and_oversized() {
    assert_eq!(decimal_to_cents(""), None);
    assert_eq!(decimal_to_cents("-0.01"), None);
    assert_eq!(decimal_to_cents("+1.00"), None);
    assert_eq!(decimal_to_cents(".5"), None);
    assert_eq!(decimal_to_cents("5."), None);
    assert_eq!(decimal_to_cents("1e2"), None);
    assert_eq!(decimal_to_cents("abc"), None);
    assert_eq!(decimal_to_cents("10000000.01"), None);
    assert_eq!(decimal_to_cents("999999999999999999999"), None);
}

#[test]
fn raw_price_json_handles_null_integer_and_decimal_values() {
    let none: Option<PriceCents> = serde_json::from_str("null").unwrap();
    assert!(none.is_none());
    let integer: Option<PriceCents> = serde_json::from_str("12").unwrap();
    assert_eq!(integer, Some(PriceCents(1_200)));
    let decimal: Option<PriceCents> = serde_json::from_str("2.45").unwrap();
    assert_eq!(decimal, Some(PriceCents(245)));
    assert!(serde_json::from_str::<PriceCents>("-1").is_err());
    assert!(serde_json::from_str::<PriceCents>("10000000.01").is_err());
    assert!(serde_json::from_str::<PriceCents>("\"2.45\"").is_err());
}

#[test]
fn raw_row_parser_rejects_negative_price_and_accepts_null_prices() {
    let ok: Vec<RawItem> = parse_rows(
        "items",
        br#"[{"market_hash_name":"A","version":null,"currency":"USD",
             "suggested_price":1.5,"min_price":null,"max_price":null,
             "mean_price":null,"median_price":null,"quantity":0,
             "updated_at":1700000000}]"#,
    )
    .unwrap();
    assert_eq!(ok.len(), 1);
    assert!(ok[0].min_price.is_none());
    assert_eq!(ok[0].suggested_price, Some(PriceCents(150)));
    assert!(
        parse_rows::<RawItem>(
            "items",
            br#"[{"market_hash_name":"A","version":null,"currency":"USD",
                 "suggested_price":-1,"quantity":0,"updated_at":1700000000}]"#,
        )
        .is_err()
    );
}

#[test]
fn http_get_brotli_sends_accept_encoding_br_and_decodes_body() {
    let compressed = include_bytes!("../../tests/fixtures/pricebook/items.json.br");
    let expected = include_bytes!("../../tests/fixtures/pricebook/items.json");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local listener");
    let addr = listener.local_addr().expect("listener address");
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut request = Vec::new();
        let mut buf = [0_u8; 1024];
        loop {
            let read = stream.read(&mut buf).unwrap_or(0);
            if read == 0 {
                break;
            }
            request.extend_from_slice(&buf[..read]);
            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
        let header = String::from_utf8_lossy(&request).to_lowercase();
        assert!(header.contains("accept-encoding: br"), "headers: {header}");
        let response_head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Encoding: br\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            compressed.len()
        );
        stream.write_all(response_head.as_bytes()).unwrap();
        stream.write_all(compressed).unwrap();
        stream.flush().unwrap();
    });
    let url = format!("http://{addr}/items");
    let bytes = http_get_brotli(&url, 4 * 1024 * 1024, 10).expect("brotli fetch");
    handle.join().expect("server thread");
    assert_eq!(bytes, expected);
}
