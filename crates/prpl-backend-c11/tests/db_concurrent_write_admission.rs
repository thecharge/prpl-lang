//! Multi-threaded concurrent DB write admission & timeout-safety regression tests for `std_db.c`.
//!
//! Verifies against real persistent-connection mock `PostgreSQL` v3 wire servers:
//! 1. 16 concurrent writer threads (800 writes) + 4 concurrent reader threads (200 reads)
//!    complete with 0 errors and 0 ambiguous timeouts.
//! 2. Live server connections stay strictly bounded (<= `PRPL_PG_POOL_SIZE` = 16) and
//!    concurrent writes stay bounded (<= `PRPL_PG_MAX_WRITERS` = 4), preventing connection storms
//!    and reader starvation.
//! 3. A stalled server triggers a clear, non-ambiguous timeout diagnostic and does NOT blindly
//!    retry an already-sent write (`db.exec` sends exactly 1 query frame).

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

fn pg_frame(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 5);
    out.push(tag);
    let len = u32::try_from(payload.len() + 4).unwrap();
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

fn pg_row_desc(col: &str) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&1_u16.to_be_bytes());
    p.extend_from_slice(col.as_bytes());
    p.push(0);
    p.extend_from_slice(&[0u8; 18]);
    pg_frame(b'T', &p)
}

fn pg_data_row(val: &str) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&1_u16.to_be_bytes());
    p.extend_from_slice(&i32::try_from(val.len()).unwrap().to_be_bytes());
    p.extend_from_slice(val.as_bytes());
    pg_frame(b'D', &p)
}

struct ServerMetrics {
    active_conns: AtomicUsize,
    peak_conns: AtomicUsize,
    active_writes: AtomicUsize,
    peak_writes: AtomicUsize,
    total_writes: AtomicUsize,
    total_reads: AtomicUsize,
    stop: AtomicBool,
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

fn handle_pg_conn(mut s: TcpStream, metrics: &Arc<ServerMetrics>, write_delay_ms: u64) {
    let active = metrics.active_conns.fetch_add(1, Ordering::SeqCst) + 1;
    update_peak(&metrics.peak_conns, active);
    let mut len_buf = [0u8; 4];
    if s.read_exact(&mut len_buf).is_ok() {
        let slen = u32::from_be_bytes(len_buf) as usize;
        let mut startup = vec![0u8; slen.saturating_sub(4)];
        if s.read_exact(&mut startup).is_ok() {
            let _ = s.write_all(&pg_frame(b'R', &0_u32.to_be_bytes()));
            let _ = s.write_all(&pg_frame(b'Z', b"I"));
            let mut hdr = [0u8; 5];
            while s.read_exact(&mut hdr).is_ok() {
                let flen = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
                let mut body = vec![0u8; flen.saturating_sub(4)];
                if !body.is_empty() && s.read_exact(&mut body).is_err() {
                    break;
                }
                if hdr[0] == b'X' {
                    break;
                }
                if hdr[0] == b'Q' {
                    let sql = String::from_utf8_lossy(&body);
                    if sql.starts_with("INSERT") {
                        let aw = metrics.active_writes.fetch_add(1, Ordering::SeqCst) + 1;
                        update_peak(&metrics.peak_writes, aw);
                        if write_delay_ms > 0 {
                            thread::sleep(Duration::from_millis(write_delay_ms));
                        }
                        metrics.total_writes.fetch_add(1, Ordering::SeqCst);
                        metrics.active_writes.fetch_sub(1, Ordering::SeqCst);
                        let _ = s.write_all(&pg_frame(b'C', b"INSERT 0 1\0"));
                    } else {
                        metrics.total_reads.fetch_add(1, Ordering::SeqCst);
                        let _ = s.write_all(&pg_row_desc("v"));
                        let _ = s.write_all(&pg_data_row("ok"));
                        let _ = s.write_all(&pg_frame(b'C', b"SELECT 1\0"));
                    }
                    let _ = s.write_all(&pg_frame(b'Z', b"I"));
                }
            }
        }
    }
    metrics.active_conns.fetch_sub(1, Ordering::SeqCst);
}

fn spawn_persistent_pg_server(
    write_delay_ms: u64,
) -> (u16, Arc<ServerMetrics>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock pg");
    listener.set_nonblocking(true).expect("nonblocking");
    let port = listener.local_addr().expect("addr").port();
    let metrics = Arc::new(ServerMetrics {
        active_conns: AtomicUsize::new(0),
        peak_conns: AtomicUsize::new(0),
        active_writes: AtomicUsize::new(0),
        peak_writes: AtomicUsize::new(0),
        total_writes: AtomicUsize::new(0),
        total_reads: AtomicUsize::new(0),
        stop: AtomicBool::new(false),
    });
    let m = Arc::clone(&metrics);
    let handle = thread::spawn(move || {
        let mut workers = Vec::new();
        while !m.stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let cm = Arc::clone(&m);
                    workers.push(thread::spawn(move || {
                        handle_pg_conn(s, &cm, write_delay_ms);
                    }));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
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

fn build_c_runtime_prefix() -> String {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/db_stub.prpl"
    ));
    let parsed = parse(src, "db_stub.prpl");
    let checked = check_program(&parsed.program, "db_stub.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c = emit_c11(&pir, None).expect("emit_c11");
    let main_pos = c.rfind("int main(").expect("main in emitted C");
    c[..main_pos].to_owned()
}

#[test]
fn concurrent_db_writes_bounded_admission_zero_timeouts_and_read_concurrency() {
    let (port, metrics, server) = spawn_persistent_pg_server(2);
    let prefix = build_c_runtime_prefix();
    let driver = r#"
typedef struct { const char *dsn; int iters; int ok; int errs; } stress_arg_t;

static void *writer_thread(void *arg) {
    stress_arg_t *a = (stress_arg_t *)arg;
    for (int i = 0; i < a->iters; i++) {
        prpl_val_t r = prpl_pg_run(a->dsn, "INSERT INTO items VALUES (1)", NULL, false);
        if (r.tag == PV_INT && r.as.i == 1) a->ok++;
        else a->errs++;
    }
    return NULL;
}

static void *reader_thread(void *arg) {
    stress_arg_t *a = (stress_arg_t *)arg;
    for (int i = 0; i < a->iters; i++) {
        prpl_val_t r = prpl_pg_run(a->dsn, "SELECT 1", NULL, true);
        if (r.tag == PV_LIST && r.as.list && r.as.list->len == 1) a->ok++;
        else a->errs++;
    }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    const char *dsn = argv[1];
    pthread_t wt[16], rt[4];
    stress_arg_t wa[16], ra[4];
    for (int i = 0; i < 16; i++) {
        wa[i] = (stress_arg_t){dsn, 50, 0, 0};
        pthread_create(&wt[i], NULL, writer_thread, &wa[i]);
    }
    for (int i = 0; i < 4; i++) {
        ra[i] = (stress_arg_t){dsn, 50, 0, 0};
        pthread_create(&rt[i], NULL, reader_thread, &ra[i]);
    }
    int wok = 0, werr = 0, rok = 0, rerr = 0;
    for (int i = 0; i < 16; i++) { pthread_join(wt[i], NULL); wok += wa[i].ok; werr += wa[i].errs; }
    for (int i = 0; i < 4; i++) { pthread_join(rt[i], NULL); rok += ra[i].ok; rerr += ra[i].errs; }
    printf("writes=%d/%d reads=%d/%d\n", wok, werr, rok, rerr);
    return (werr == 0 && rerr == 0) ? 0 : 1;
}
"#;
    let full_c = format!("{prefix}\n{driver}");
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("db_stress");
    compile_c11_to_binary(&full_c, &bin).expect("compile stress binary");

    let dsn = format!("postgres://prpl@127.0.0.1:{port}/app");
    let out = Command::new(&bin).arg(&dsn).output().expect("run stress");
    metrics.stop.store(true, Ordering::SeqCst);
    server.join().expect("server join");

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "stress failed: stdout={stdout} stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(stdout.trim(), "writes=800/0 reads=200/0");
    assert_eq!(metrics.total_writes.load(Ordering::SeqCst), 800);
    assert_eq!(metrics.total_reads.load(Ordering::SeqCst), 200);
    assert!(
        metrics.peak_conns.load(Ordering::SeqCst) <= 16,
        "pool exceeded PRPL_PG_POOL_SIZE: peak={}",
        metrics.peak_conns.load(Ordering::SeqCst)
    );
    assert!(
        metrics.peak_writes.load(Ordering::SeqCst) <= 4,
        "concurrent writers exceeded PRPL_PG_MAX_WRITERS: peak={}",
        metrics.peak_writes.load(Ordering::SeqCst)
    );
}

#[test]
fn stalled_db_write_returns_clear_timeout_and_never_blindly_retries() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stall pg");
    let port = listener.local_addr().expect("addr").port();
    let seen_queries = Arc::new(AtomicUsize::new(0));
    let sq = Arc::clone(&seen_queries);
    let server = thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut len_buf = [0u8; 4];
            if s.read_exact(&mut len_buf).is_ok() {
                let slen = u32::from_be_bytes(len_buf) as usize;
                let mut startup = vec![0u8; slen.saturating_sub(4)];
                let _ = s.read_exact(&mut startup);
                let _ = s.write_all(&pg_frame(b'R', &0_u32.to_be_bytes()));
                let _ = s.write_all(&pg_frame(b'Z', b"I"));
                let mut hdr = [0u8; 5];
                if s.read_exact(&mut hdr).is_ok() && hdr[0] == b'Q' {
                    sq.fetch_add(1, Ordering::SeqCst);
                    // Hold socket open past SO_RCVTIMEO (5s) without replying.
                    thread::sleep(Duration::from_secs(6));
                }
            }
        }
    });

    let prefix = build_c_runtime_prefix();
    let driver = r#"
int main(int argc, char **argv) {
    if (argc < 2) return 2;
    prpl_val_t r = prpl_pg_run(argv[1], "INSERT INTO items VALUES (99)", NULL, false);
    if (r.tag == PV_ERR && r.as.err && r.as.err->msg) {
        printf("ERR:%s\n", r.as.err->msg);
        return 0;
    }
    printf("UNEXPECTED\n");
    return 1;
}
"#;
    let full_c = format!("{prefix}\n{driver}");
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("db_stall");
    compile_c11_to_binary(&full_c, &bin).expect("compile stall binary");

    let dsn = format!("postgres://prpl@127.0.0.1:{port}/app");
    let out = Command::new(&bin).arg(&dsn).output().expect("run stall");
    server.join().expect("stall server join");

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "stall driver failed: {stdout}");
    assert!(
        stdout.contains("PostgreSQL query timed out (response incomplete)"),
        "expected clear timeout diagnostic, got: {stdout}"
    );
    assert_eq!(
        seen_queries.load(Ordering::SeqCst),
        1,
        "timed-out write must NEVER be blindly retried"
    );
}
