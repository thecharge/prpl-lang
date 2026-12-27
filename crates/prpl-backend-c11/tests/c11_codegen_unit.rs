//! Fast deterministic codegen & semantic mutant-killer suite (`Task 6.9`):
//! tests `lib.rs`, `emit_val.rs`, `emit_val_ext.rs`, `emit_coro.rs`, `statemachine.rs`,
//! `cross.rs`, `embedded.rs`, and `container.rs` at `-O0` for fast full-crate mutation testing.

mod common;
use common::run_cmd_retry;
use prpl_backend::{BackendAdapter, TargetCap};
use prpl_backend_c11::emit_val::needs_value_emitter;
use prpl_backend_c11::{
    BuildOptions, C11Backend, CrossTarget, build_compiler_args, compile_c11_to_binary,
    compile_c11_with_options, emit_c11, emit_c11_with_schemata, emit_embedded_c11,
};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

fn lower(src: &str) -> prpl_pir::PirModule {
    let parsed = parse(src, "u.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "u.prpl");
    lower_program(&parsed.program, &checked)
}

#[cfg(target_os = "linux")]
#[test]
fn shared_bpe_concurrent_reloads_under_sanitizers() {
    let dir = tempdir().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let module = lower("use `std/bpe`\nexport fn size(): int { return bpe.vocab_size() }");
    let (source, header) =
        prpl_backend_c11::shared_abi::emit_shared_c_and_header(&module, &[], "PRPL_BPE_H").unwrap();
    fs::write(dir.path().join("prpl_bpe.h"), header).unwrap();
    fs::write(dir.path().join("bpe.c"), source).unwrap();
    for sanitizer in ["-fsanitize=address,undefined", "-fsanitize=thread"] {
        let build = Command::new("cc")
            .current_dir(dir.path())
            .args([
                "-std=c11",
                "-O1",
                "-g",
                sanitizer,
                "-fno-sanitize-recover=all",
                "-fno-pie",
                "-no-pie",
                "-I.",
                "bpe.c",
            ])
            .arg(root.join("tests/language/bpe/consumer.c"))
            .args(["-lm", "-pthread", "-o", "consumer"])
            .status()
            .unwrap();
        assert!(build.success());
        let binary = dir.path().join("consumer");
        let mut cmd = if sanitizer == "-fsanitize=thread" {
            let mut runner = Command::new("setarch");
            runner.args([std::env::consts::ARCH, "-R"]).arg(binary);
            runner
        } else {
            Command::new(binary)
        };
        let run = cmd
            .arg(root.join("examples/bpe_tokenizer/tokenizer.json"))
            .env("TSAN_OPTIONS", "halt_on_error=1")
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{sanitizer}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn shared_buffers_preserve_signed_strides_and_recover_under_sanitizers() {
    let dir = tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/language/native_buffers");
    let module = lower(&fs::read_to_string(fixture.join("series.prpl")).unwrap());
    let (source, header) =
        prpl_backend_c11::shared_abi::emit_shared_c_and_header(&module, &[], "SERIES_H").unwrap();
    fs::write(dir.path().join("series.h"), header).unwrap();
    fs::write(dir.path().join("series.c"), source).unwrap();
    let build = Command::new("cc")
        .current_dir(dir.path())
        .args([
            "-std=c11",
            "-O1",
            "-g",
            "-fsanitize=address,undefined",
            "-fno-sanitize-recover=all",
            "-no-pie",
            "-I.",
            "series.c",
        ])
        .arg(fixture.join("consumer.c"))
        .args(["-lm", "-pthread", "-o", "consumer"])
        .status()
        .unwrap();
    assert!(build.success());
    let run = Command::new(dir.path().join("consumer")).status().unwrap();
    assert!(run.success());
}

fn compile_and_run_fast(c_src: &str, cwd: Option<&Path>, env: &[(&str, &str)]) -> (i32, String) {
    let dir = tempdir().unwrap();
    let bin = dir.path().join("fast_bin");
    let opts = BuildOptions {
        opt_level: 0,
        deterministic: false,
        sanitize: false,
        tsan: false,
        small: false,
        target: CrossTarget::HostNative,
    };
    compile_c11_with_options(c_src, &bin, &opts).expect("fast C11 compile");
    let mut cmd = Command::new(&bin);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = run_cmd_retry(&mut cmd);
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn adapter_cross_embedded_and_needs_value_emitter_boundaries() {
    assert_eq!(C11Backend.name(), "c11");
    let caps = C11Backend.capabilities();
    assert!(
        caps.has(TargetCap::Threads) && caps.has(TargetCap::Heap) && caps.has(TargetCap::Spill)
    );

    let simple = lower("let x = 1 + 2\nprint(x)\n");
    assert!(!needs_value_emitter(&simple, None));
    let emitted = C11Backend.emit(&simple).unwrap();
    assert!(emitted.contains("PRPL_META_VERSION"));
    let dir = tempdir().unwrap();
    let bin = dir.path().join("simple_bin");
    compile_c11_to_binary(&emitted, &bin).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&run_cmd_retry(&mut Command::new(&bin)).stdout),
        "3\n"
    );

    let emb1 = emit_embedded_c11(&simple, 512).unwrap();
    assert!(emb1.contains("PRPL_EMBEDDED_SLAB_BYTES 1024u") && !emb1.contains("<stdio.h>"));
    assert!(
        emit_embedded_c11(&simple, 4096)
            .unwrap()
            .contains("PRPL_EMBEDDED_SLAB_BYTES 4096u")
    );

    for src in [
        "enum E { A }\nprint(1)\n",
        "extern fn ext_f(x: int): int\nprint(1)\n",
        "type Even = int check(n => n % 2 == 0, `e`)\nprint(1)\n",
        "fn f(a: int = 1): int { return a }\n",
        "fn f(...xs: int[]): int { return 0 }\n",
        "fn f(mut x: int) { x = 1 }\n",
        "@isolate\nfn f(): int or Fault { return 1 }\n",
        "@stage(`s`)\nfn f(): int or NodeError { return 1 }\n",
        "@decorator\nfn d(f: fn(): int): fn(): int { return f }\n@d\nfn g(): int { return 1 }\n",
        "fn ov(x: int): int { return x }\nfn ov(x: float): float { return x }\n",
        "fn df() { defer print(`a`)\nassert(true, `ok`) }\n",
        "let [a, b] = [1, 2]\n",
        "for i in 0..3 cap 2 { yield i }\n",
        "for i in 0..3 { let x = [i] }\n",
        "let mut i = 0\nfor i < 2 { let x = [i]\ni += 1 }\n",
        "for { let x = [1]\nstop }\n",
        "let g = 9.81<m/s^2>\n",
        "let n: int(0, 5) = 2\n",
        "print(2 ^ 3)\n",
        "print(null)\n",
    ] {
        assert!(
            needs_value_emitter(&lower(src), None),
            "should use emit_val: {src}"
        );
    }
    assert!(needs_value_emitter(
        &lower("let b = 1\ntest `t` { assert(b == 1) }\n"),
        Some(0)
    ));
    assert_cross_target_flags();
}

#[test]
fn text_slice_methods_clamp_forward_bounds_and_preserve_zero_bytes() {
    let src = r"use `std/text`
fn part(s: text, lo: int, hi: int): text {
    return text.slice(s, lo, hi)
}
fn main() {
    let source = `αb🌍z`
    print(part(source, 3, 0))
    print(part(source, 1, -1))
    print(part(source, -8, 8))
    print(part(source, 0, 0))
    print(source.slice(3, 0))
    print(source.slice(-2, 4))
    print(source[3:0])
    print(source[1:3])
    let with_zero = part(`x\0y`, 0, 3)
    print(text.byte_len(with_zero))
    print(text.byte_at(with_zero, 1))
    print(text.byte_at(with_zero, 2))
}";
    let expected = "\nb🌍\nαb🌍z\n\n\n🌍z\nz🌍b\nb🌍\n3\n0\n121\n";
    let parsed = parse(src, "slice.prpl");
    let vm = prpl_vm::run_program(&parsed.program, &prpl_vm::VmConfig::default());
    assert_eq!(vm.stdout, expected);
    let c = emit_c11(&lower(src), None).unwrap();
    assert!(c.contains("prpl_ufn_part("));
    let (rc, output) = compile_and_run_fast(&c, None, &[]);
    assert_eq!(rc, 0);
    assert_eq!(output, expected);
}

#[cfg(target_os = "linux")]
#[test]
fn byte_operations_drop_unused_case_tables_and_restore_unicode_on_demand() {
    let dir = tempdir().unwrap();
    let build = |name: &str, transform: &str, expected: &[u8]| {
        let src = format!(
            "use `std/text`\nexport fn main(args: text[]) {{\n\
             let value = {transform}\n\
             print(text.byte_len(value))\n\
             print(text.byte_at(value, 0))\n\
             print(text.byte_at(value, 1))\n\
             print(text.byte_at(value, 2))\n\
             print(text.byte_at(value, 3))\n\
             print(text.byte_at(value, 4))\n\
             print(value)\n}}"
        );
        let c = emit_c11(&lower(&src), None).unwrap();
        let bin = dir.path().join(name);
        let opts = BuildOptions {
            opt_level: 3,
            ..BuildOptions::default()
        };
        compile_c11_with_options(&c, &bin, &opts).unwrap();
        let run = run_cmd_retry(Command::new(&bin).arg("ßabc"));
        assert!(run.status.success());
        assert_eq!(run.stdout, expected);
        fs::metadata(bin).unwrap().len()
    };
    let bytes = build(
        "bytes",
        "args[0]",
        "5\n195\n159\n97\n98\n99\nßabc\n".as_bytes(),
    );
    let upper = build(
        "upper",
        "text.upper(args[0])",
        b"5\n83\n83\n65\n66\n67\nSSABC\n",
    );
    // The two Unicode mapping tables alone occupy more than one 4 KiB page.
    assert!(
        bytes + 4096 < upper,
        "byte-only {bytes}, with case mapping {upper}"
    );
}

fn assert_cross_target_flags() {
    for (target, triple, is_musl) in [
        (CrossTarget::LinuxX86_64, "x86_64-linux-musl", true),
        (CrossTarget::LinuxAarch64, "aarch64-linux-musl", true),
        (CrossTarget::LinuxRiscv64, "riscv64-linux-musl", true),
        (CrossTarget::MacosX86_64, "x86_64-macos", false),
        (CrossTarget::MacosAarch64, "aarch64-macos", false),
        (CrossTarget::WindowsX86_64, "x86_64-windows-gnu", false),
    ] {
        assert_eq!(target.zig_triple(), triple);
        assert_eq!(target.is_linux_musl(), is_musl);
        let (_, args) = build_compiler_args(
            Path::new("x.c"),
            Path::new("x"),
            &BuildOptions {
                target,
                opt_level: 3,
                ..BuildOptions::default()
            },
        )
        .unwrap();
        assert!(args.iter().any(|a| a == "-O3") && args.iter().any(|a| a == triple));
        assert_eq!(args.iter().any(|a| a == "-static"), is_musl);
        assert_eq!(args.iter().any(|a| a == "-Wl,--build-id=none"), is_musl);
        assert_eq!(args.iter().any(|a| a == "-fno-unwind-tables"), is_musl);
    }
    let (_, asan_args) = build_compiler_args(
        Path::new("x.c"),
        Path::new("x"),
        &BuildOptions {
            sanitize: true,
            ..BuildOptions::default()
        },
    )
    .unwrap();
    assert!(!asan_args.iter().any(|a| a == "-static"));
    let (_, tsan_args) = build_compiler_args(
        Path::new("x.c"),
        Path::new("x"),
        &BuildOptions {
            tsan: true,
            ..BuildOptions::default()
        },
    )
    .unwrap();
    assert!(!tsan_args.iter().any(|a| a == "-static"));
}

const SIMPLE_SYNC_FIXTURE: &str = r"
@pack
type Row = { name: text = `x`, qty: int = 1, ok: bool }
@align(16)
type Aligned = { v: int }
fn id_row(r: Row): int { return r.qty }
fn math_ops(a: int, b: int): int {
    let mut r = a + b
    let prod = a * b
    r = r - 1
    r -= 1
    r *= 2
    r /= 2
    let rem = r % 3
    if a == b {
        return a - b
    } else if a < b && b >= a && a <= b && b > a && a != b || false {
        return r + rem + prod
    }
    return -r
}
fn stream_sm(flag: bool): yield int {
    defer print(`sm-d1`)
    defer print(`sm-d2`)
    if flag { yield 10 }
    for i in 0..2 { yield 1 }
}
let rows = read(`items.csv`) as Row[] or exit `bad csv`
let mut total = 0
for row in rows {
    total += id_row(row)
    print(`{row.name}:{row.qty}`)
}
let mut i = 0
for i < 4 {
    i += 1
    if i == 2 { skip }
    if i == 4 { stop }
    print(i)
}
for {
    print(`once`)
    stop
}
print(total)
print(math_ops(4, 6))
print(true)
stream_sm(true)
defer print(`main-defer`)
";

#[test]
fn scalar_statemachine_resumes_at_the_correct_loop_and_branch() {
    let pir = lower(
        r"
fn series(flag: bool): yield int {
    defer print(`first`)
    defer print(`second`)
    if flag { yield 11 } else { yield 12 }
    for i in 1..4 {
        yield i
        for j in 5..7 { yield j }
    }
    for k in 4..4 { yield k }
}
",
    );
    assert!(!needs_value_emitter(&pir, None));
    let mut c = emit_c11(&pir, None)
        .unwrap()
        .replace("int main(void)", "int prpl_example(void)");
    c.push_str(
        r#"
int main(void) {
    for (int pass = 0; pass <= 1; ++pass) {
        prpl_frame_series frame = {0};
        frame.prpl_v_flag = pass;
        int64_t value = 0;
        for (int n = 0; n < 10; ++n) {
            if (!prpl_step_series(&frame, &value) || !frame.hdr.yielded) return 1;
            printf("%d ", (int)value);
        }
        if (prpl_step_series(&frame, &value) || !frame.hdr.done || frame.hdr.defer_mask) return 2;
        if (prpl_step_series(&frame, NULL)) return 3;
    }
    return 0;
}
"#,
    );
    let (code, output) = compile_and_run_fast(&c, None, &[]);
    assert_eq!(code, 0);
    assert_eq!(
        output,
        "12 1 5 6 2 5 6 3 5 6 second\nfirst\n11 1 5 6 2 5 6 3 5 6 second\nfirst\n"
    );
}

#[test]
fn simple_sync_lib_statemachine_and_schemata_full_semantics() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("items.csv"),
        "name,qty,ok\nTea,3,true\nCake,5,false\n",
    )
    .unwrap();
    let pir = lower(SIMPLE_SYNC_FIXTURE);
    assert!(!needs_value_emitter(&pir, None));
    let c = emit_c11(&pir, None).unwrap();
    assert!(c.contains("__attribute__((packed))") && c.contains("_Alignas(16)"));
    assert!(c.contains("prpl_task_hdr_t") && c.contains("switch (f->hdr.state)"));
    assert!(c.contains("case 1:") && c.contains("case 2:"));
    assert!(c.contains("prpl_trampoline_run"));
    assert!(c.contains("prpl_rec_Row prpl_v_r"));

    let (code, stdout) = compile_and_run_fast(&c, Some(dir.path()), &[]);
    assert_eq!(code, 0);
    assert_eq!(
        stdout,
        "Tea:3\nCake:5\n1\n3\nonce\n8\n34\ntrue\nsm-d2\nsm-d1\nmain-defer\n"
    );

    let ext_c = emit_c11(&lower("extern fn c_ping(v: int): int\nprint(1)\n"), None).unwrap();
    assert!(ext_c.contains("extern int64_t c_ping(int64_t v);"));

    let sync_ctrl = emit_c11(&lower("assert(true, `ok`)\nexit `bye`\n"), None).unwrap();
    assert!(sync_ctrl.contains("prpl_fault(PRPL_CODE_F001") && sync_ctrl.contains("exit(1);"));

    let sch_pir = lower(
        "fn f(a: int, b: int): int {\n    if a == b { return a - b } else { return a + b }\n}\n",
    );
    let sch = emit_c11_with_schemata(&sch_pir, None).unwrap();
    assert!(sch.contains("prpl_active_mutant_id() == 1"));
    assert!(sch.contains("prpl_active_mutant_id() == 2"));
    assert!(sch.contains("prpl_active_mutant_id() == 3"));
    assert!(sch.contains("        return"));
}

const COMPREHENSIVE_VAL_FIXTURE: &str = r#"
use `std/mem`
use `std/queue`
use `std/board`
use `std/bits`
use `std/http`
use `std/testing`
use `std/db`
use `std/gpu`
type CsvR = { k: text = `z`, n: int = 2, f: float, b: bool }
@pack
type Pkt = { a: u8, b: u32 }
type Circle = { r: float }
type Square = { side: float }
type Even = int check(n => n % 2 == 0, `must be even`)
type Signup = { name: text(1, 5, `bad len`), age: int(13, _) }
enum Choice { A(int), B }
@decorator
fn plus_one(f: fn(): int): fn(): int { return () => f() + 1 }
@plus_one
fn base_five(): int { return 5 }
@isolate
fn risky(n: int): int or Fault {
    assert(n > 0, `neg`)
    return n
}
@stage(`train`)
fn train(): int or NodeError { return 7 }
fn area(c: Circle): float { return 3.0 * c.r ^ 2 }
fn area(s: Square): float { return s.side ^ 2 }
fn var_add(a: int = 10, ...rest: int[]): int { return a + len(rest) }
fn bump(mut x: int) { x += 5 }
@gpu
@allow_mutation(`out`)
fn saxpy(i: u32, a: f32, x: f32[], mut y: f32[]) { y[i] = a * x[i] + y[i] }
fn gen_multi(n: int): yield int {
    defer print(`gd1`)
    defer print(`gd2`)
    let mut i = 0
    for i < n {
        if i == 1 {
            let bonus = i + 10
            print(`b={bonus}`)
        }
        yield i
        yield i + 100
        i += 1
    }
}
fn gen_range(): yield int {
    for i in 0..3 { yield i }
}
fn gen_endless(): yield int {
    let mut k = 10
    for {
        yield k
        k += 1
    }
}
fn or_ret(s: text): int {
    let n = s as int or return -1
    return n
}
fn defer_ret(): int {
    defer print(`d1`)
    defer print(`d2`)
    return 42
}
let csv_rows = read(`v.csv`) as CsvR[] or exit `csv`
let mut mv = 3
bump(mv)
let mut gy = [1.0, 2.0]
gpu.run(saxpy, 2, 2.0, [3.0, 4.0], gy)
let [h = 9, ...mid, last = 8] = [1, 2, 3, 4]
let [p1, ...m2, s1, s2] = [1, 2, 3, 4, 5]
let { a: ra = 1, b: { c: rc }, ...rest_o } = { a: 7, b: { c: 8 }, d: 9 }
let { ...all_o } = { z: 3 }
let { a: _, ..._ } = { a: 1, b: 2 }
let rg = 1..4
let fref = base_five
let fn_call = fref()
let arr_lim = [1, 2, 3]
let _ = arr_lim.take(1)
let mut arr = [1, ...mid]
arr[0] = 99
let mut acc = 0
for item in arr { acc += item }
for x in gen_range() { acc += x }
let mut w = 0
for w < 3 {
    w += 1
    if w == 2 { skip }
}
for { stop }
let r = queue.ring(2)
let _ = queue.push(r, 1)
let _ = queue.push(r, 2)
let ev = queue.push(r, 3)
let bd = board.open(`b`)
let bv = board.get_or_make(bd, `k`, () => 11)
let { sum: bs, carry: bc } = bits.add_carry(1, 2, 0)
testing.mock(`https://example.org`, `fixture`, 200)
let hp = http.get(`https://example.org`) or exit `h`
let dr = db.query_with(`SELECT ?`, [5])
assert(dr is DbError || dr is UnimplementedError)
let cap_out = for i in 0..4 cap 2 { yield i * 2 }
let cap_auto = for i in 0..4 cap auto { yield i }
let m_ok = mem.limit(5000, () => {
    let mut s = 0
    for i in 0..10 {
        let tmp = for j in 0..100 { yield j }
        s += len(tmp)
    }
    return s
}) or -1
let m_bad = mem.limit(1000, () => {
    let mut kept = []
    for i in 0..20 {
        let tmp = for j in 0..100 { yield j }
        kept = [...kept, tmp]
    }
    return len(kept)
})
let e_ok = `4` as Even or 0
let e_bad = `5` as Even
let s_ok = `\{"name": "Ada", "age": 36}` as Signup or exit `s`
let s_bad = `\{"name": "TooLongName", "age": 36}` as Signup
let q = 9.81<m/s^2> * 2.0<s> ^ 2
let narrow: int(0, 10) = 5
let mat = [[1, 2], [3, 4]][0:2, 1]
let ch = Choice.A(55)
let mut ch_v = 0
if ch is Choice.A(v) { ch_v = v }
let is_n = null is null
let is_i = 1 is int
let is_f = 1.0 is float
let is_b = true is bool
let is_t = `x` is text
let short_and = false && (1 == 1)
let short_or = true || (1 == 2)
let sz = sizeof(Pkt)
let off = offsetof(Pkt, `b`)
let st = train()
let iso_ok = risky(5) or 0
let iso_bad = risky(-1)
print(base_five(), mv, gy, h, mid, last, ra, rc, rest_o, acc, ev, bv, bs, bc, hp.status, dr is DbError || dr is UnimplementedError, cap_out, cap_auto, m_ok, m_bad is MemoryError, e_ok, e_bad is ValidationError, s_ok.age, s_bad.path, q, narrow, mat, ch_v, is_n, is_i, is_f, is_b, is_t, short_and, short_or, sz, off, st is NodeError, iso_ok, iso_bad is Fault, area({ r: 1.0 }), area({ side: 2.0 }), var_add(), var_add(1, ...[2, 3]), or_ret(`bad`), defer_ret(), csv_rows[0].k, csv_rows[0].n, csv_rows[0].f, csv_rows[0].b, p1, m2, s1, s2, all_o.z, rg, fn_call, gen_multi(2) |> collect(), gen_endless() |> take(2) |> collect())
"#;

#[test]
fn emit_val_coro_and_ext_comprehensive_single_binary_semantics() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("v.csv"), "k,n,f,b\nA,4,1.5,true\n").unwrap();
    let pir = lower(COMPREHENSIVE_VAL_FIXTURE);
    let c = emit_c11(&pir, None).unwrap();
    let mut pir_no_cty = pir;
    pir_no_cty.record_field_c_types.clear();
    let c_fallback = emit_c11(&pir_no_cty, None).unwrap();
    assert!(
        c_fallback.contains("double f;")
            && c_fallback.contains("bool b;")
            && c_fallback.contains("const char * k;")
    );
    let (code, stdout) =
        compile_and_run_fast(&c, Some(dir.path()), &[("PRPL_FAIL_STAGE", "train")]);
    assert_eq!(code, 0, "stdout={stdout}");
    assert!(stdout.contains("b=11\n"));
    assert!(stdout.contains("gd2\ngd1\n"));
    assert!(stdout.contains("d2\nd1\n"));
    assert!(stdout.contains("6 8 [7.0, 10.0] 1 [2, 3] 4 7 8 { d: 9 } 107 1 11 3 0 200 true [0, 2, 4, 6] [0, 1, 2, 3] 1000 true 4 true 36 name 39.24 m 5 [2, 4] 55 true true true true true false true 5 1 true 5 true 3.0 4.0 10 3 -1 42 A 4 1.5 true 1 [2, 3] 4 5 3 [1, 2, 3] 6 [0, 100, 1, 101] [10, 11]"));
}

#[test]
fn retry_only_before_a_busy_executable_starts() {
    use std::io::ErrorKind::{ExecutableFileBusy, PermissionDenied};
    let mut attempts = [Err(ExecutableFileBusy.into()), Ok(3)].into_iter();
    assert_eq!(
        common::retry_busy(|| attempts.next().unwrap(), || {}).unwrap(),
        3
    );
    for (kind, expected) in [(PermissionDenied, 0), (ExecutableFileBusy, 9)] {
        let mut waits = 0;
        let error = common::retry_busy::<()>(|| Err(kind.into()), || waits += 1).unwrap_err();
        assert_eq!(error.kind(), kind);
        assert_eq!(waits, expected);
    }
}

#[test]
#[cfg(target_os = "linux")]
fn sanitized_builds_link_the_requested_runtime_and_reject_cross_targets() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("instrumented");
    let source =
        "int read_at(int *p) { return *p + 1; } int main(void) { int n=0; return read_at(&n)-1; }";
    for (tsan, symbols) in [
        (false, &["__asan_init", "__ubsan_handle_"][..]),
        (true, &["__tsan_init"][..]),
    ] {
        let options = BuildOptions {
            sanitize: !tsan,
            tsan,
            ..BuildOptions::default()
        };
        compile_c11_with_options(source, &bin, &options).unwrap();
        let nm = std::process::Command::new("nm")
            .arg("-u")
            .arg(&bin)
            .output()
            .unwrap();
        assert!(nm.status.success());
        let undefined = String::from_utf8(nm.stdout).unwrap();
        for symbol in symbols {
            assert!(undefined.contains(symbol), "{undefined}");
        }
        let cross = BuildOptions {
            target: CrossTarget::LinuxAarch64,
            ..options
        };
        let output = dir.path().join("cross");
        let reason = prpl_diag::error_text!(cross_sanitizer_unsupported);
        assert_eq!(
            build_compiler_args(&dir.path().join("unit.c"), &output, &cross).unwrap_err(),
            reason
        );
        assert_eq!(
            compile_c11_with_options(source, &output, &cross).unwrap_err(),
            reason
        );
        assert!(!output.exists());
    }
}

#[test]
fn stream_loop_carries_outer_decimal_and_text_with_arena_rewind() {
    let src = r"
let mut total: decimal = 0.00d
let mut last = ``
for line in read_lines(`items.txt`) {
    total = total + 1.25d
    last = line
}
print(total)
print(last)
";
    let parsed = parse(src, "carry.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let pir = lower_program(
        &parsed.program,
        &check_program(&parsed.program, "carry.prpl"),
    );
    let c = emit_c11(&pir, None).expect("emit c11");
    for needle in [
        "prpl_decimal_carry",
        "prpl_text_carry",
        "pv_keep_decimal(",
        "pv_keep_text(",
        "prpl_arena_rewind(",
        "pv_free_text_carry(",
    ] {
        assert!(c.contains(needle), "expected {needle} in generated C");
    }
}

#[test]
fn cap_loops_with_sleep_dispatch_parallel_workers() {
    let src = r"
let out = for i in 0..4 cap 4 {
    sleep(10)
    yield i
}
for i in 0..4 cap 4 {
    sleep(10)
}
print(len(out))
";
    let parsed = parse(src, "cap_sleep.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let pir = lower_program(
        &parsed.program,
        &check_program(&parsed.program, "cap_sleep.prpl"),
    );
    let c = emit_c11(&pir, None).expect("emit c11");
    assert_eq!(
        c.matches("_entry, &").count(),
        2,
        "both yield and statement-only sleep cap loops must dispatch parallel workers"
    );
}

#[test]
fn stream_loop_carries_outer_list_record_map_and_board() {
    let src = r"
use `std/board`
let mut xs = [0]
let mut rec = { a: `` }
let mut b: Board<text> = board.open()
for line in read_lines(`items.txt`) {
    xs = [1, 2]
    rec = { a: line }
    b = board.open()
}
print(len(xs))
print(rec.a)
";
    let parsed = parse(src, "carry_val.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let pir = lower_program(
        &parsed.program,
        &check_program(&parsed.program, "carry_val.prpl"),
    );
    let c = emit_c11(&pir, None).expect("emit c11");
    for needle in [
        "prpl_val_carry",
        "pv_keep_val(",
        "pv_finish_val(",
        "prpl_arena_rewind(",
    ] {
        assert!(c.contains(needle), "expected {needle} in generated C");
    }
}

#[test]
fn plain_main_without_imports_emits_data_runtime_for_carry_and_range_guards() {
    let carry_src = r"
fn main() {
    let mut xs = [0]
    for i in 0..5 {
        xs = [i, i + 1]
    }
    print(xs)
}
";
    let p1 = parse(carry_src, "plain_carry.prpl");
    assert!(p1.diags.is_empty(), "{:?}", p1.diags);
    let c1 = emit_c11(
        &lower_program(&p1.program, &check_program(&p1.program, "plain_carry.prpl")),
        None,
    )
    .expect("emit c11");
    assert!(c1.contains("typedef struct {\n    prpl_val_t val;\n    prpl_storage storage;"));

    let range_src = r"
fn main() {
    let xs: int(0, 255)[] = [1, 2, 255]
    print(xs)
}
";
    let p2 = parse(range_src, "plain_range.prpl");
    assert!(p2.diags.is_empty(), "{:?}", p2.diags);
    let c2 = emit_c11(
        &lower_program(&p2.program, &check_program(&p2.program, "plain_range.prpl")),
        None,
    )
    .expect("emit c11");
    assert!(c2.contains("static bool pv_in_range("));
}

#[test]
fn board_put_loop_uses_scoped_iteration_commit() {
    let src = r"
use `std/board`
let totals: Board<int> = board.open()
for line in read_lines(`rows.txt`) {
    let cur = board.get(totals, line) or 0
    board.put(totals, line, cur + 1)
}
print(len(board.keys(totals)))
";
    let parsed = parse(src, "board_loop.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let pir = lower_program(
        &parsed.program,
        &check_program(&parsed.program, "board_loop.prpl"),
    );
    let c = emit_c11(&pir, None).expect("emit c11");
    assert!(c.contains("prpl_scope_begin("), "expected scoped loop");
    assert!(c.contains("prpl_scope_end("), "expected scoped commit");
}
