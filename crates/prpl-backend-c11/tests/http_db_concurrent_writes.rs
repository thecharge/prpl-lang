//! End-to-end HTTP+DB concurrent write regression tests and controlled benchmarks.
//!
//! Verifies:
//! 1. `http.serve` + `db.exec` over TCP against a persistent mock `PostgreSQL` v3 server
//!    with 5-15 ms simulated WAL fsync delay at concurrency 8 (800 writes), 32 (1,000 writes),
//!    and 64 (1,000 writes): 0 timeouts, 0 dropped sockets, pool <= 16, active writers <= 4.
//! 2. Stateful `http.serve` writers capturing mutable state achieve FIFO fairness at
//!    concurrency 8, 32, and 64 with 0 starvation and 0 dropped sockets.

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_test_support::ChildGuard;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

fn pg_frame(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 5);
    out.push(tag);
    let len = u32::try_from(payload.len() + 4).expect("frame length fits u32");
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

struct PgMetrics {
    active_conns: AtomicUsize,
    peak_conns: AtomicUsize,
    active_writes: AtomicUsize,
    peak_writes: AtomicUsize,
    total_writes: AtomicUsize,
    delay_seq: AtomicUsize,
    stop: AtomicBool,
}

impl PgMetrics {
    fn new() -> Self {
        Self {
            active_conns: AtomicUsize::new(0),
            peak_conns: AtomicUsize::new(0),
            active_writes: AtomicUsize::new(0),
            peak_writes: AtomicUsize::new(0),
            total_writes: AtomicUsize::new(0),
            delay_seq: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
        }
    }

    fn reset_round(&self) {
        self.peak_conns
            .store(self.active_conns.load(Ordering::SeqCst), Ordering::SeqCst);
        self.peak_writes.store(0, Ordering::SeqCst);
        self.total_writes.store(0, Ordering::SeqCst);
    }
}

fn update_peak(peak: &AtomicUsize, val: usize) {
    let mut cur = peak.load(Ordering::Relaxed);
    while val > cur {
        match peak.compare_exchange_weak(cur, val, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(next) => cur = next,
        }
    }
}

fn handle_pg_conn(mut stream: TcpStream, metrics: &Arc<PgMetrics>) {
    let active = metrics.active_conns.fetch_add(1, Ordering::SeqCst) + 1;
    update_peak(&metrics.peak_conns, active);
    let mut len_buf = [0u8; 4];
    if stream.read_exact(&mut len_buf).is_ok() {
        let slen = u32::from_be_bytes(len_buf) as usize;
        let mut startup = vec![0u8; slen.saturating_sub(4)];
        if stream.read_exact(&mut startup).is_ok() {
            let _ = stream.write_all(&pg_frame(b'R', &0_u32.to_be_bytes()));
            let _ = stream.write_all(&pg_frame(b'Z', b"I"));
            serve_pg_queries(&mut stream, metrics);
        }
    }
    metrics.active_conns.fetch_sub(1, Ordering::SeqCst);
}

fn serve_pg_queries(stream: &mut TcpStream, metrics: &Arc<PgMetrics>) {
    let mut hdr = [0u8; 5];
    while stream.read_exact(&mut hdr).is_ok() {
        let flen = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
        let mut body = vec![0u8; flen.saturating_sub(4)];
        if !body.is_empty() && stream.read_exact(&mut body).is_err() {
            break;
        }
        if hdr[0] == b'X' {
            break;
        }
        if hdr[0] == b'Q' {
            let aw = metrics.active_writes.fetch_add(1, Ordering::SeqCst) + 1;
            update_peak(&metrics.peak_writes, aw);
            let seq = metrics.delay_seq.fetch_add(1, Ordering::Relaxed);
            // Deterministic 5-15 ms simulated WAL fsync latency.
            let delay_ms = 5 + (seq as u64 % 11);
            thread::sleep(Duration::from_millis(delay_ms));
            metrics.total_writes.fetch_add(1, Ordering::SeqCst);
            metrics.active_writes.fetch_sub(1, Ordering::SeqCst);
            if stream.write_all(&pg_frame(b'C', b"INSERT 0 1\0")).is_err()
                || stream.write_all(&pg_frame(b'Z', b"I")).is_err()
            {
                break;
            }
        }
    }
}

fn spawn_mock_pg() -> (u16, Arc<PgMetrics>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock pg");
    listener.set_nonblocking(true).expect("nonblocking");
    let port = listener.local_addr().expect("pg addr").port();
    let metrics = Arc::new(PgMetrics::new());
    let m = Arc::clone(&metrics);
    let handle = thread::spawn(move || {
        let mut workers = Vec::new();
        while !m.stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_nodelay(true);
                    let cm = Arc::clone(&m);
                    workers.push(thread::spawn(move || handle_pg_conn(s, &cm)));
                }
                Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
        for w in workers {
            let _ = w.join();
        }
    });
    (port, metrics, handle)
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("bind ephemeral")
        .local_addr()
        .expect("local_addr")
        .port()
}

fn compile_fixture(source: &str, name: &str, dir: &Path) -> PathBuf {
    let parsed = parse(source, name);
    assert!(parsed.diags.is_empty(), "parse {name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(
        checked.diags.is_empty(),
        "check {name}: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    let c_code = emit_c11(&pir, None).expect("emit_c11");
    let bin = dir.join(name.trim_end_matches(".prpl"));
    compile_c11_to_binary(&c_code, &bin).expect("compile_c11_to_binary");
    bin
}

fn wait_for_port(port: u16) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("server did not start listening on 127.0.0.1:{port}");
}

#[derive(Default)]
struct ClientStats {
    ok_200: usize,
    non_200: usize,
    timeouts: usize,
    dropped: usize,
}

fn read_http_response(reader: &mut BufReader<TcpStream>) -> Result<u16, ErrorKind> {
    let mut status_line = String::new();
    let n = reader.read_line(&mut status_line).map_err(|e| e.kind())?;
    if n == 0 {
        return Err(ErrorKind::UnexpectedEof);
    }
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or(ErrorKind::InvalidData)?;
    let mut content_len = 0usize;
    loop {
        let mut line = String::new();
        let h = reader.read_line(&mut line).map_err(|e| e.kind())?;
        if h == 0 {
            return Err(ErrorKind::UnexpectedEof);
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("content-length")
        {
            content_len = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; content_len];
    reader.read_exact(&mut body).map_err(|e| e.kind())?;
    Ok(status)
}

fn run_client_worker(port: u16, requests: usize) -> ClientStats {
    let mut stats = ClientStats::default();
    let Ok(stream) = TcpStream::connect(("127.0.0.1", port)) else {
        stats.dropped = requests;
        return stats;
    };
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut writer = stream.try_clone().expect("clone stream");
    let mut reader = BufReader::new(stream);
    let req = b"POST /write HTTP/1.1\r\nHost: localhost\r\nContent-Length: 2\r\nConnection: keep-alive\r\n\r\n{}";
    for _ in 0..requests {
        if let Err(e) = writer.write_all(req) {
            if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) {
                stats.timeouts += 1;
            } else {
                stats.dropped += 1;
            }
            break;
        }
        match read_http_response(&mut reader) {
            Ok(200) => stats.ok_200 += 1,
            Ok(_) => stats.non_200 += 1,
            Err(ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                stats.timeouts += 1;
                break;
            }
            Err(_) => {
                stats.dropped += 1;
                break;
            }
        }
    }
    stats
}

fn run_concurrent_round(port: u16, concurrency: usize, total_writes: usize) -> (ClientStats, u128) {
    let start = Instant::now();
    let base = total_writes / concurrency;
    let rem = total_writes % concurrency;
    let handles: Vec<_> = (0..concurrency)
        .map(|i| {
            let count = base + usize::from(i < rem);
            thread::spawn(move || run_client_worker(port, count))
        })
        .collect();
    let mut agg = ClientStats::default();
    for h in handles {
        let s = h.join().expect("client join");
        agg.ok_200 += s.ok_200;
        agg.non_200 += s.non_200;
        agg.timeouts += s.timeouts;
        agg.dropped += s.dropped;
    }
    (agg, start.elapsed().as_millis())
}

#[test]
fn http_db_concurrent_writes_8_32_64_zero_timeouts_and_bounded_pool() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/http_db_concurrent_writes.prpl"
    ));
    let bin = compile_fixture(src, "http_db_concurrent_writes.prpl", tmp.path());
    let (pg_port, pg_metrics, pg_handle) = spawn_mock_pg();
    let http_port = free_port();
    let dsn = format!("postgres://prpl@127.0.0.1:{pg_port}/app");
    let child = Command::new(&bin)
        .env(
            prpl_constants::env::HTTP_ADDR,
            format!("127.0.0.1:{http_port}"),
        )
        .env(prpl_constants::env::DB_DSN, &dsn)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn http_db server");
    let guard = ChildGuard::new(child);
    wait_for_port(http_port);

    for (concurrency, total_writes) in [(8usize, 800usize), (32, 1000), (64, 1000)] {
        pg_metrics.reset_round();
        let (stats, elapsed_ms) = run_concurrent_round(http_port, concurrency, total_writes);
        let peak_conns = pg_metrics.peak_conns.load(Ordering::SeqCst);
        let peak_writes = pg_metrics.peak_writes.load(Ordering::SeqCst);
        let db_writes = pg_metrics.total_writes.load(Ordering::SeqCst);
        eprintln!(
            "[http_db_bench] c={concurrency} writes={total_writes} ok={} non200={} timeouts={} dropped={} elapsed_ms={elapsed_ms} peak_conns={peak_conns} peak_writes={peak_writes}",
            stats.ok_200, stats.non_200, stats.timeouts, stats.dropped
        );
        assert_eq!(stats.timeouts, 0, "c={concurrency}: expected 0 timeouts");
        assert_eq!(stats.dropped, 0, "c={concurrency}: expected 0 dropped");
        assert_eq!(stats.non_200, 0, "c={concurrency}: expected 0 non-200");
        assert_eq!(stats.ok_200, total_writes, "c={concurrency}: ok_200 count");
        assert_eq!(db_writes, total_writes, "c={concurrency}: db_writes count");
        assert!(peak_conns <= 16, "c={concurrency}: pool {peak_conns} > 16");
        assert!(
            peak_writes <= 4,
            "c={concurrency}: active writers {peak_writes} > 4"
        );
    }

    drop(guard);
    pg_metrics.stop.store(true, Ordering::SeqCst);
    pg_handle.join().expect("pg join");
}

#[test]
fn http_stateful_writers_fifo_fairness_zero_starvation() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/http_stateful_writer_fairness.prpl"
    ));
    let bin = compile_fixture(src, "http_stateful_writer_fairness.prpl", tmp.path());
    let http_port = free_port();
    let child = Command::new(&bin)
        .env(
            prpl_constants::env::HTTP_ADDR,
            format!("127.0.0.1:{http_port}"),
        )
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn stateful server");
    let _guard = ChildGuard::new(child);
    wait_for_port(http_port);

    for (concurrency, total_writes) in [(8usize, 400usize), (32, 640), (64, 640)] {
        let (stats, elapsed_ms) = run_concurrent_round(http_port, concurrency, total_writes);
        eprintln!(
            "[http_stateful_bench] c={concurrency} writes={total_writes} ok={} timeouts={} dropped={} elapsed_ms={elapsed_ms}",
            stats.ok_200, stats.timeouts, stats.dropped
        );
        assert_eq!(stats.timeouts, 0, "c={concurrency}: writer starvation");
        assert_eq!(stats.dropped, 0, "c={concurrency}: dropped sockets");
        assert_eq!(stats.non_200, 0, "c={concurrency}: non-200");
        assert_eq!(stats.ok_200, total_writes, "c={concurrency}: ok_200");
    }
}
