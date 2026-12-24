use std::env;
use std::fs;
use std::thread;

#[inline(always)]
fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^= x >> 31;
    x
}

#[inline(always)]
fn parse_u64_fast(buf: &[u8], pos: &mut usize) -> i64 {
    let mut v: i64 = 0;
    let mut p = *pos;
    let len = buf.len();
    while p < len {
        let d = buf[p].wrapping_sub(b'0');
        if d >= 10 { break; }
        v = v * 10 + (d as i64);
        p += 1;
    }
    *pos = p;
    v
}

fn process_chunk(chunk: &[u8]) -> (i64, i64, i64, i64, i64, u64) {
    let mut total: i64 = 0;
    let mut matched: i64 = 0;
    let mut sum_lat: i64 = 0;
    let mut max_lat: i64 = 0;
    let mut sum_bytes: i64 = 0;
    let mut hash: u64 = 0;

    for line in chunk.split(|&b| b == b'\n') {
        if line.is_empty() || line[0] != b'{' { continue; }
        total += 1;
        let mut q = 6; // after {"ts":
        let ts = parse_u64_fast(line, &mut q);
        q += 8; // ,"svc":"
        let b0 = line[q];
        let svc_len = if b0 == b'c' && line[q..].starts_with(b"checkout\"") {
            9
        } else if b0 == b'b' && line[q..].starts_with(b"billing\"") {
            8
        } else {
            continue;
        };
        q += svc_len + 8; // ,"lvl":"
        let l0 = line[q];
        let lvl_len = if l0 == b'e' && line[q..].starts_with(b"error\"") {
            6
        } else if l0 == b'w' && line[q..].starts_with(b"warn\"") {
            5
        } else {
            continue;
        };
        q += lvl_len + 7; // ,"lat":
        let lat = parse_u64_fast(line, &mut q);
        if lat >= 250 {
            q += 9; // ,"bytes":
            let bytes = parse_u64_fast(line, &mut q);
            matched += 1;
            sum_lat += lat;
            if lat > max_lat { max_lat = lat; }
            sum_bytes += bytes;
            hash ^= mix64((ts as u64) ^ ((lat as u64) << 17) ^ ((bytes as u64) << 33));
        }
    }
    (total, matched, sum_lat, max_lat, sum_bytes, hash)
}

fn main() {
    let path = env::args().nth(1).expect("usage: w1 <ndjson>");
    let data = fs::read(&path).expect("read");
    let sz = data.len();
    let nthreads = if sz < 1024 * 1024 { 1 } else { 8 };
    let chunk_sz = sz / nthreads;

    let mut ranges = Vec::with_capacity(nthreads);
    let mut cur = 0;
    for i in 0..nthreads {
        let s = cur;
        let mut e = if i == nthreads - 1 { sz } else { s + chunk_sz };
        if e < sz {
            while e < sz && data[e] != b'\n' { e += 1; }
            if e < sz { e += 1; }
        }
        ranges.push((s, e));
        cur = e;
    }

    let (mut total, mut matched, mut sum_lat, mut max_lat, mut sum_bytes, mut hash) =
        (0i64, 0i64, 0i64, 0i64, 0i64, 0x14650fb0739d0383u64);

    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(nthreads);
        for &(s, e) in &ranges {
            let slice = &data[s..e];
            handles.push(scope.spawn(move || process_chunk(slice)));
        }
        for h in handles {
            let (t, m, sl, ml, sb, hs) = h.join().unwrap();
            total += t;
            matched += m;
            sum_lat += sl;
            if ml > max_lat { max_lat = ml; }
            sum_bytes += sb;
            hash ^= hs;
        }
    });

    println!("W1 total={} matched={} sum_lat={} max_lat={} sum_bytes={} hash={:016x}",
             total, matched, sum_lat, max_lat, sum_bytes, hash);
}
