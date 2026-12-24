use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader};

fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^= x >> 31;
    x
}

fn parse_i64_after(line: &str, key: &str) -> Option<i64> {
    let idx = line.find(key)? + key.len();
    let rest = &line[idx..];
    let end = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if end == 0 { return None; }
    rest[..end].parse::<i64>().ok()
}

fn parse_str_after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let idx = line.find(key)? + key.len();
    let rest = &line[idx..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn main() {
    let path = env::args().nth(1).expect("usage: w1 <ndjson>");
    let file = File::open(&path).expect("open");
    let reader = BufReader::new(file);

    let mut total: i64 = 0;
    let mut matched: i64 = 0;
    let mut sum_lat: i64 = 0;
    let mut max_lat: i64 = 0;
    let mut sum_bytes: i64 = 0;
    let mut hash: u64 = 0x14650fb0739d0383;

    for line_res in reader.lines() {
        let line = line_res.expect("read");
        if !line.starts_with('{') { continue; }
        total += 1;
        let ts = match parse_i64_after(&line, "\"ts\":") { Some(v) => v, None => continue };
        let svc = match parse_str_after(&line, "\"svc\":\"") { Some(v) => v, None => continue };
        let lvl = match parse_str_after(&line, "\"lvl\":\"") { Some(v) => v, None => continue };
        let lat = match parse_i64_after(&line, "\"lat\":") { Some(v) => v, None => continue };
        let bytes = match parse_i64_after(&line, "\"bytes\":") { Some(v) => v, None => continue };

        if (lvl == "error" || lvl == "warn") && (svc == "checkout" || svc == "billing") && lat >= 250 {
            matched += 1;
            sum_lat += lat;
            if lat > max_lat { max_lat = lat; }
            sum_bytes += bytes;
            hash ^= mix64((ts as u64) ^ ((lat as u64) << 17) ^ ((bytes as u64) << 33));
        }
    }
    println!("W1 total={} matched={} sum_lat={} max_lat={} sum_bytes={} hash={:016x}",
             total, matched, sum_lat, max_lat, sum_bytes, hash);
}
