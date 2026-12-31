//! Wave 4 Agent A integration, performance, sanitizer, and parity tests
//! covering Tasks 1.12, 1.13, 1.16, 1.17, 1.20, 1.32, and 2.3.

use prpl_backend_c11::{
    BuildOptions, CrossTarget, EmbeddedArch, compile_c11_to_binary, compile_c11_with_options,
    emit_c11, emit_embedded_for_arch,
};
use prpl_check::check_program;
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::parse;
use prpl_test_support::ChildGuard;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;

fn lower_src(src: &str, name: &str) -> PirModule {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    lower_program(&parsed.program, &checked)
}

fn compile_opt(c_src: &str, out_bin: &Path, extra_defines: &[&str]) {
    let dir = out_bin.parent().expect("parent");
    let c_path = out_bin.with_extension("c");
    std::fs::write(&c_path, c_src).expect("write c");
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_owned());
    let mut cmd = Command::new(cc);
    cmd.args([
        "-std=c11",
        "-O3",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
    ]);
    for def in extra_defines {
        cmd.arg(format!("-D{def}"));
    }
    cmd.arg(&c_path)
        .arg("-o")
        .arg(out_bin)
        .args(["-lm", "-lpthread"]);
    let out = cmd.current_dir(dir).output().expect("compile C11");
    assert!(
        out.status.success(),
        "C11 compile failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn free_loopback_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    l.local_addr().expect("local addr").port()
}

fn raw_http_exchange(port: u16, req: &str) -> String {
    let mut stream = None;
    for _ in 0..40 {
        if let Ok(s) = TcpStream::connect(("127.0.0.1", port)) {
            stream = Some(s);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let mut s = stream.expect("connect to server");
    s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .expect("timeout");
    s.write_all(req.as_bytes()).expect("write request");
    let mut resp = String::new();
    s.read_to_string(&mut resp).expect("read response");
    resp
}

#[test]
fn task_1_12_matmul_150x1024_transpose_all_4_dtypes_under_20ms_and_bit_exact() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave4_slow_matmul.prpl"
    ));
    let pir = lower_src(src, "wave4_slow_matmul.prpl");
    let c_src = emit_c11(&pir, None).expect("emit c11");
    let tmp = tempfile::tempdir().expect("tempdir");
    let fast_bin = tmp.path().join("matmul_fast");
    let scalar_bin = tmp.path().join("matmul_scalar");
    compile_opt(&c_src, &fast_bin, &[]);
    compile_opt(&c_src, &scalar_bin, &["PRPL_FORCE_SCALAR"]);

    let fast_out = Command::new(&fast_bin).output().expect("run fast");
    assert!(
        fast_out.status.success(),
        "{}",
        String::from_utf8_lossy(&fast_out.stderr)
    );
    let scalar_out = Command::new(&scalar_bin).output().expect("run scalar");
    assert!(
        scalar_out.status.success(),
        "{}",
        String::from_utf8_lossy(&scalar_out.stderr)
    );
    let fast_s = String::from_utf8_lossy(&fast_out.stdout);
    let scalar_s = String::from_utf8_lossy(&scalar_out.stdout);
    eprintln!("matmul fast:\n{fast_s}matmul scalar:\n{scalar_s}");

    let fast_lines: Vec<&str> = fast_s.lines().collect();
    let scalar_lines: Vec<&str> = scalar_s.lines().collect();
    assert_eq!(fast_lines.len(), 4);
    assert_eq!(scalar_lines.len(), 4);
    for (fl, sl) in fast_lines.iter().zip(scalar_lines.iter()) {
        let fparts: Vec<&str> = fl.split_whitespace().collect();
        let sparts: Vec<&str> = sl.split_whitespace().collect();
        assert_eq!(fparts[0], sparts[0]);
        assert_eq!(
            fparts[2], sparts[2],
            "first elem mismatch for {}",
            fparts[0]
        );
        assert_eq!(fparts[3], sparts[3], "last elem mismatch for {}", fparts[0]);
        let us: u64 = fparts[1].parse().expect("us");
        assert!(
            us < 20_000,
            "matmul {} took {} us (limit 20,000 us)",
            fparts[0],
            us
        );
    }
}

#[test]
fn task_1_13_mem_limit_recycles_warm_pages_and_enforces_oom() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave4_mem_limit_recycle.prpl"
    ));
    let pir = lower_src(src, "wave4_mem_limit_recycle.prpl");
    let c_src = emit_c11(&pir, None).expect("emit c11");
    let tmp = tempfile::tempdir().expect("tempdir");
    let bin = tmp.path().join("mem_recycle");
    compile_opt(&c_src, &bin, &[]);

    let out = Command::new(&bin).output().expect("run mem_recycle");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // sum_{k=0}^{499} 2*k = 499 * 500 = 249500, oom caught -> -1
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "249500 -1");

    if let Ok(st) = Command::new("strace")
        .args(["-c", "-e", "munmap"])
        .arg(&bin)
        .output()
        && st.status.success()
    {
        let summary = String::from_utf8_lossy(&st.stderr);
        eprintln!("strace munmap:\n{summary}");
        let munmap_calls: u64 = summary
            .lines()
            .find(|l| l.trim_end().ends_with("munmap"))
            .and_then(|l| l.split_whitespace().nth(3))
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        assert!(
            munmap_calls <= 16,
            "expected <= 16 munmap calls across 500 mem.limit rounds, got {munmap_calls}"
        );
    }
}

#[test]
fn task_1_16_embedded_chip_limit_keeps_5000_rounds_in_32kb_asan_ubsan() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave4_chip_limit_keeps.prpl"
    ));
    let pir = lower_src(src, "wave4_chip_limit_keeps.prpl");
    let c_src = emit_embedded_for_arch(&pir, EmbeddedArch::Riscv32Imac, 32 * 1024).expect("emit");
    let tmp = tempfile::tempdir().expect("tempdir");
    let c_path = tmp.path().join("chip_keeps.c");
    let harness_path = tmp.path().join("harness.c");
    let bin = tmp.path().join("chip_keeps_asan");
    let patched = c_src.replace(
        "__builtin_trap();",
        "{extern int puts(const char*);extern const char *prpl_emb_stderr_ptr(void);extern void _exit(int);extern int fflush(void*);puts(prpl_emb_stderr_ptr());fflush(0);_exit(2);}",
    );
    std::fs::write(&c_path, &patched).expect("write c");
    let harness = r"
#include <stdio.h>
extern int prpl_embedded_run(void);
extern const char *prpl_emb_stdout_ptr(void);
extern const char *prpl_emb_stderr_ptr(void);
int main(void) {
    int r = prpl_embedded_run();
    fputs(prpl_emb_stdout_ptr(), stdout);
    fputs(prpl_emb_stderr_ptr(), stderr);
    return r;
}
";
    std::fs::write(&harness_path, harness).expect("write harness");
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_owned());
    let compile = Command::new(cc)
        .args([
            "-std=c11",
            "-O1",
            "-g",
            "-fsanitize=address,undefined",
            "-fno-omit-frame-pointer",
            "-w",
        ])
        .arg(&c_path)
        .arg(&harness_path)
        .arg("-o")
        .arg(&bin)
        .arg("-lm")
        .output()
        .expect("compile embedded ASan+UBSan");
    assert!(
        compile.status.success(),
        "ASan+UBSan compile failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&bin).output().expect("run embedded");
    assert!(
        run.status.success(),
        "embedded 5000-round test failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    // sum_{k=0}^{4999} 99 * k = 99 * 4999 * 5000 / 2 = 1237252500; kept[99] = 99 * 4999 = 494901
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "1237252500 494901"
    );
}

#[test]
fn task_1_17_post_stream_sse_and_raw_generator_200_ok() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave4_post_stream.prpl"
    ));
    let pir = lower_src(src, "wave4_post_stream.prpl");
    let c_src = emit_c11(&pir, None).expect("emit c11");
    let tmp = tempfile::tempdir().expect("tempdir");
    let bin = tmp.path().join("post_stream_srv");
    compile_c11_to_binary(&c_src, &bin).expect("compile server");
    let port = free_loopback_port();
    let child = ChildGuard::spawn_piped(Command::new(&bin).arg(format!("127.0.0.1:{port}")))
        .expect("spawn server");

    let r1 = raw_http_exchange(
        port,
        "POST /post-stream HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
    );
    assert!(
        r1.contains("200 OK")
            && r1.contains("Transfer-Encoding: chunked")
            && r1.contains("s0:hello\n")
            && r1.contains("s1:hello\n"),
        "r1={r1}"
    );
    let r2 = raw_http_exchange(
        port,
        "POST /post-sse HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 3\r\nConnection: close\r\n\r\nsse",
    );
    assert!(
        r2.contains("200 OK")
            && r2.contains("Content-Type: text/event-stream")
            && r2.contains("data: c0:sse")
            && r2.contains("data: c1:sse"),
        "r2={r2}"
    );
    let r3 = raw_http_exchange(
        port,
        "POST /post-raw HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 3\r\nConnection: close\r\n\r\nraw",
    );
    assert!(
        r3.contains("200 OK")
            && r3.contains("Transfer-Encoding: chunked")
            && r3.contains("r0:raw\n")
            && r3.contains("r1:raw\n"),
        "r3={r3}"
    );
    let out = child.wait_with_output().expect("wait server");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "3");
}

#[test]
fn task_1_20_fs_sha256_hardware_accel_6_2mb_under_8ms_and_parity() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave4_fs_sha256.prpl"
    ));
    let pir = lower_src(src, "wave4_fs_sha256.prpl");
    let c_src = emit_c11(&pir, None).expect("emit c11");
    let tmp = tempfile::tempdir().expect("tempdir");
    let hw_bin = tmp.path().join("sha_hw");
    let sc_bin = tmp.path().join("sha_scalar");
    compile_opt(&c_src, &hw_bin, &[]);
    compile_opt(&c_src, &sc_bin, &["PRPL_FORCE_SCALAR"]);

    // 6.2 MB deterministic payload.
    let payload_path = tmp.path().join("payload_6_2mb.bin");
    let mut data = vec![0u8; 6_501_171];
    for (i, b) in data.iter_mut().enumerate() {
        *b = u8::try_from((i.wrapping_mul(31) ^ (i >> 7)) & 0xFF).unwrap_or(0);
    }
    std::fs::write(&payload_path, &data).expect("write payload");

    let hw_out = Command::new(&hw_bin)
        .arg(&payload_path)
        .output()
        .expect("run hw");
    assert!(
        hw_out.status.success(),
        "{}",
        String::from_utf8_lossy(&hw_out.stderr)
    );
    let sc_out = Command::new(&sc_bin)
        .arg(&payload_path)
        .output()
        .expect("run scalar");
    assert!(
        sc_out.status.success(),
        "{}",
        String::from_utf8_lossy(&sc_out.stderr)
    );

    let hw_str = String::from_utf8_lossy(&hw_out.stdout);
    let sc_str = String::from_utf8_lossy(&sc_out.stdout);
    let hw_parts: Vec<&str> = hw_str.split_whitespace().collect();
    let sc_parts: Vec<&str> = sc_str.split_whitespace().collect();
    assert_eq!(hw_parts[0], sc_parts[0], "hw vs scalar sha256 mismatch");
    eprintln!(
        "fs.sha256 6.2MB: hw={}us scalar={}us digest={}",
        hw_parts[1], sc_parts[1], hw_parts[0]
    );

    if let Ok(ref_out) = Command::new("sha256sum").arg(&payload_path).output()
        && ref_out.status.success()
    {
        let ref_hex = String::from_utf8_lossy(&ref_out.stdout)
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_owned();
        assert_eq!(hw_parts[0], ref_hex, "hw vs sha256sum mismatch");
    }

    let hw_us: u64 = hw_parts[1].parse().expect("hw us");
    assert!(
        hw_us < 8_000,
        "fs.sha256 6.2MB took {hw_us} us (limit 8000 us)"
    );
}

#[test]
fn task_1_32_prpl07_per_test_dot_i8_reachability_and_dead_code_stripping() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave4_prpl07_reachability.prpl"
    ));
    let pir = lower_src(src, "wave4_prpl07_reachability.prpl");
    let c_dot = emit_c11(&pir, Some(0)).expect("emit uses_dot");
    let c_unrel = emit_c11(&pir, Some(1)).expect("emit unrelated");

    // Dead-code stripping: unrelated test must not declare unreachable `score` or `unused_helper`.
    assert!(!c_unrel.contains("prpl_fn_score"), "{c_unrel}");
    assert!(!c_unrel.contains("prpl_fn_unused_helper"), "{c_unrel}");
    assert!(!c_unrel.contains("prpl_fn_dot_i8"), "{c_unrel}");

    let tmp = tempfile::tempdir().expect("tempdir");
    for (label, c_code) in [("uses_dot", &c_dot), ("unrelated", &c_unrel)] {
        for engine in ["PRPL_MEM_ENGINE_TREE", "PRPL_MEM_ENGINE_SLAB"] {
            let bin = tmp.path().join(format!("{label}_{engine}"));
            compile_opt(c_code, &bin, &[engine]);
            let run = Command::new(&bin).output().expect("run test bin");
            assert!(
                run.status.success(),
                "{label} ({engine}) failed:\n{}",
                String::from_utf8_lossy(&run.stderr)
            );
        }
    }
}

#[test]
fn task_2_3_win32_std_fs_compiles_cleanly() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave4_win32_fs_smoke.prpl"
    ));
    let pir = lower_src(src, "wave4_win32_fs_smoke.prpl");
    let c_src = emit_c11(&pir, None).expect("emit c11");
    assert!(c_src.contains("GetFileAttributesA"));
    assert!(c_src.contains("_stat64"));
    assert!(c_src.contains("FindFirstFileA"));
    assert!(c_src.contains("GetFileType"));
    assert!(c_src.contains("STD_INPUT_HANDLE"));

    // Cross-compile to x86_64-windows-gnu when zig is available on PATH.
    if Command::new("zig").arg("version").output().is_ok() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let out_exe = tmp.path().join("win32_fs_smoke.exe");
        let opts = BuildOptions {
            target: CrossTarget::WindowsX86_64,
            ..BuildOptions::default()
        };
        compile_c11_with_options(&c_src, &out_exe, &opts)
            .expect("x86_64-windows-gnu cross-compile of Win32 std/fs");
        assert!(out_exe.exists());
    }
}
