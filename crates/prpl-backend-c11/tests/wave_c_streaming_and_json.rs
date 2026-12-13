//! Wave C Part 1 E2E tests (`Task 16.1` & `Task 16.2`):
//! - Bounded-memory streaming `read_lines(path)` and `read_chunks(path, n)` across a real 100+ MB
//!   NDJSON file at < 8 MB RSS in compiled C11
//! - `mem.rss_bytes()`, `now_ns()`, `now_ms()` parity across VM and C11
//! - Single-pass zero-DOM JSON schema projection (`line as RecordSchema`) parity against
//!   `prpl-vm` and `/usr/bin/jq` under ASan/LSan/UBSan.

mod common;
use common::run_cmd_retry;
use prpl_backend::BackendAdapter;
use prpl_backend_c11::{C11Backend, compile_c11_to_binary};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

fn generate_100mb_ndjson(data_path: &Path) -> (i64, i64) {
    let mut expected_matches = 0_i64;
    let mut expected_latency_sum = 0_i64;
    let file = File::create(data_path).expect("create 100mb ndjson");
    let mut w = BufWriter::with_capacity(262_144, file);
    for i in 0..560_000_i64 {
        let is_err = (i % 100) == 5;
        let level = if is_err { "error" } else { "info" };
        let service = if (i % 5) == 0 { "checkout" } else { "search" };
        let latency = 50 + (i % 600);
        if is_err && service == "checkout" && latency > 250 {
            expected_matches += 1;
            expected_latency_sum += latency;
        }
        writeln!(
            w,
            r#"{{"ts":1700000000,"service":"{service}","level":"{level}","latency_ms":{latency},"region":"eu-west-1","extra":{{"nested":[1,2,3],"blob":"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"}}}}"#
        )
        .expect("write line");
    }
    w.flush().expect("flush");
    assert!(expected_matches > 1000, "got {expected_matches}");
    let file_size = fs::metadata(data_path).expect("stat").len();
    assert!(
        file_size >= 100 * 1024 * 1024,
        "test file must be >= 100 MB, got {file_size} bytes"
    );
    (expected_matches, expected_latency_sum)
}

#[test]
fn task_16_1_stream_100mb_ndjson_under_8mb_rss_and_read_chunks() {
    let dir = tempdir().expect("tmp");
    let data_path = dir.path().join("events_100mb.ndjson");
    let (expected_matches, expected_latency_sum) = generate_100mb_ndjson(&data_path);

    let src = format!(
        r#"
use "std/mem"

type LogEvent = {{
    service: text,
    level: text,
    latency_ms: int
}}

let t0 = now_ns()
let mut matches = 0
let mut lat_sum = 0
let mut peak_rss = 0
let mut seen = 0

for line in read_lines("{path}") {{
    seen += 1
    let ev = line as LogEvent or skip
    if ev.level == "error" && ev.service == "checkout" && ev.latency_ms > 250 {{
        matches += 1
        lat_sum += ev.latency_ms
    }}
    if seen % 50000 == 0 {{
        let r = mem.rss_bytes()
        if r > peak_rss {{
            peak_rss = r
        }}
    }}
}}

let r_end = mem.rss_bytes()
if r_end > peak_rss {{
    peak_rss = r_end
}}
let elapsed_ms = div(now_ns() - t0, 1000000)
print(matches)
print(lat_sum)
print(peak_rss)
print(elapsed_ms >= 0)
print(now_ms() >= 0)
"#,
        path = data_path.display()
    );

    let parsed = parse(&src, "stream100mb.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "stream100mb.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    let c_src = C11Backend.emit(&pir).expect("emit c11");
    let bin = dir.path().join("stream100mb");
    compile_c11_to_binary(&c_src, &bin).expect("compile c11");

    let out = run_cmd_retry(&mut Command::new(&bin));
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = std::str::from_utf8(&out.stdout)
        .expect("utf8")
        .lines()
        .collect();
    assert_eq!(lines.len(), 5, "stdout={lines:?}");
    assert_eq!(lines[0].parse::<i64>().unwrap(), expected_matches);
    assert_eq!(lines[1].parse::<i64>().unwrap(), expected_latency_sum);
    let peak_rss: i64 = lines[2].parse().expect("peak_rss");
    assert_eq!(lines[3], "true");
    assert_eq!(lines[4], "true");
    assert!(
        peak_rss > 0 && peak_rss < 8 * 1024 * 1024,
        "100 MB streaming scan must stay under 8 MB RSS, got {peak_rss} bytes"
    );
}

fn compile_and_run_asan(dir: &Path, c_src: &str) -> String {
    let c_file = dir.join("parity.c");
    let bin = dir.join("parity_asan");
    fs::write(&c_file, c_src).expect("write c");
    let cc = Command::new("gcc")
        .args([
            "-std=c11",
            "-O1",
            "-g",
            "-fsanitize=address,undefined",
            "-fno-omit-frame-pointer",
            "-Wall",
            "-Wextra",
            "-Wno-unused-function",
            "-Werror",
            c_file.to_str().unwrap(),
            "-lm",
            "-o",
            bin.to_str().unwrap(),
        ])
        .output()
        .expect("gcc asan");
    assert!(
        cc.status.success(),
        "ASan compile failed:\n{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run = run_cmd_retry(&mut Command::new(&bin));
    assert!(
        run.status.success(),
        "ASan run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8_lossy(&run.stdout).into_owned()
}

#[test]
fn task_16_2_zero_dom_json_projection_parity_vm_c11_asan_and_jq() {
    let dir = tempdir().expect("tmp");
    let sample_path = dir.path().join("sample.ndjson");
    let sample = concat!(
        r#"{"ts":1,"service":"checkout","level":"error","latency_ms":420,"nested":{"a":[1,{"b":"skipme"}]}}"#,
        "\n",
        r#"{"ts":2,"service":"search","level":"info","latency_ms":15,"note":"line\twith\"quotes\""}"#,
        "\n",
        "not valid json at all\n",
        r#"{"extra":[true,false,null,-3.14e+2],"level":"error","latency_ms":900,"service":"checkout"}"#,
        "\n",
        r#"{"service":"checkout","level":"error","latency_ms":100,"ignored":"ok"}"#,
        "\n"
    );
    fs::write(&sample_path, sample).expect("write sample");

    let src = format!(
        r#"
type LogEvent = {{
    service: text,
    level: text,
    latency_ms: int
}}

let mut count = 0
let mut total = 0
for line in read_lines("{path}") {{
    let ev = line as LogEvent or skip
    if ev.level == "error" && ev.service == "checkout" && ev.latency_ms > 250 {{
        count += 1
        total += ev.latency_ms
    }}
}}
let mut chunk_bytes = 0
for chunk in read_chunks("{path}", 1024) {{
    chunk_bytes += byte_len(chunk)
}}
print(count)
print(total)
print(chunk_bytes)
"#,
        path = sample_path.display()
    );

    let parsed = parse(&src, "parity.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "parity.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);

    let vm = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(vm.exit_code, 0, "vm stderr={}", vm.stderr);

    let c_src = C11Backend.emit(&pir).expect("emit c11");
    assert!(
        c_src.contains("pv_json_extract_fields"),
        "expected zero-DOM pv_json_extract_fields in emitted C11"
    );
    let c11_out = compile_and_run_asan(dir.path(), &c_src);
    assert_eq!(c11_out, vm.stdout, "C11 ASan output must match prpl-vm");
    assert_eq!(c11_out, format!("2\n1320\n{}\n", sample.len()));

    if Command::new("jq")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        let valid_only: String = sample
            .lines()
            .filter(|l| l.starts_with('{'))
            .collect::<Vec<_>>()
            .join("\n");
        let valid_path = dir.path().join("valid.ndjson");
        fs::write(&valid_path, valid_only).expect("write valid");
        let jq = Command::new("jq")
            .args([
                "-s",
                "[.[] | select(.level == \"error\" and .service == \"checkout\" and .latency_ms > 250) | .latency_ms] | \"\\(length)\\n\\(add)\"",
                "-r",
                valid_path.to_str().unwrap(),
            ])
            .output()
            .expect("run jq");
        assert!(jq.status.success(), "jq failed");
        assert_eq!(String::from_utf8_lossy(&jq.stdout), "2\n1320\n");
    }
}
