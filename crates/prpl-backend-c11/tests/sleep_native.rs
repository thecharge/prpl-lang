//! Native C11 `sleep(ms)` tests: wall-clock timing, `forever` + `sleep` + `break`,
//! POSIX `EINTR` retry loop, Win32 chunked `Sleep`, and async fiber timer hook preservation.

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn sleep_emits_eintr_retry_win32_chunking_and_async_hook() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sleep_native_wall_clock.prpl"
    ));
    let parsed = parse(src, "sleep_native_wall_clock.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "sleep_native_wall_clock.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    let c_src = emit_c11(&pir, None).expect("emit_c11");

    assert!(
        c_src.contains("while (nanosleep(&rem, &rem) == -1 && errno == EINTR)"),
        "POSIX/macOS sleep must retry nanosleep on EINTR"
    );
    assert!(
        c_src.contains("g_prpl_async_sleep_hook && g_prpl_async_sleep_hook(ms)"),
        "sleep must preserve async fiber timer hook"
    );
    assert!(
        c_src.contains("defined(_WIN32)")
            && c_src.contains("UINT32_MAX")
            && c_src.contains("Sleep(chunk)"),
        "Windows sleep must chunk ms > UINT32_MAX via Sleep(DWORD)"
    );
}

#[test]
fn sleep_native_wall_clock_and_forever_break() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sleep_native_wall_clock.prpl"
    ));
    let parsed = parse(src, "sleep_native_wall_clock.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "sleep_native_wall_clock.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    let c_src = emit_c11(&pir, None).expect("emit_c11");

    let tmp = tempfile::tempdir().expect("tempdir");
    let bin = tmp.path().join("sleep_wall_clock");
    compile_c11_to_binary(&c_src, &bin).expect("compile_c11_to_binary");

    let start = Instant::now();
    let out = Command::new(&bin).output().expect("run sleep binary");
    let elapsed = start.elapsed();

    assert!(
        out.status.success(),
        "sleep binary failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "ok:3:true:true\n");
    assert!(
        elapsed >= Duration::from_millis(25),
        "expected wall-clock elapsed >= 25 ms, got {elapsed:?}"
    );
}
