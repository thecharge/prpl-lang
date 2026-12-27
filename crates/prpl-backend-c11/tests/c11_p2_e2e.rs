//! Phase P2 C11 backend E2E tests (`Tasks 6.4, 6.6, 6.7, 6.8, 6.9`):
//! native vs `prpl-vm` parity, ASan+UBSan clean execution, stackless `MayWait`
//! state-machine + MSB->LSB `defer_mask` unwinding, single-compile `PRPL_MUTANT_ID`
//! schemata, `zig cc` cross-compilation, and dual-directory SHA-256 reproducibility.

use prpl_backend::BackendAdapter;
use prpl_backend_c11::{
    BuildOptions, C11Backend, CrossTarget, build_compiler_args, compile_c11_to_binary,
    compile_c11_with_options, emit_c11, emit_c11_with_schemata,
};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

mod common;
#[path = "common/parallel.rs"]
mod parallel;
use common::run_cmd_retry;
use parallel::run_parallel;

fn compile_and_run_parity(src: &str, sanitize: bool) {
    let parsed = parse(src, "parity.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "parity.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c_src = emit_c11(&pir, None).expect("emit c11");

    let dir = tempdir().unwrap();
    let bin = dir.path().join("prog");
    let opts = BuildOptions {
        sanitize,
        ..BuildOptions::default()
    };
    compile_c11_with_options(&c_src, &bin, &opts).expect("compile c11");

    let native = run_cmd_retry(&mut Command::new(&bin));
    let vm = run_program(&parsed.program, &VmConfig::default());

    assert_eq!(
        native.status.code().unwrap_or(-1),
        vm.exit_code,
        "exit code mismatch"
    );
    assert_eq!(
        String::from_utf8_lossy(&native.stdout),
        vm.stdout,
        "stdout mismatch"
    );
}

#[test]
fn local_deferred_actions_only_run_after_registration() {
    compile_and_run_parity(
        r"
fn take(n: int): int? {
    if n < 0 { return null }
    return n
}
fn report(n: int) { print(n) }
fn claim(n: int): int {
    let first = take(n) or return -1
    defer report(first)
    if n == 0 { return 0 }
    let second = n + 4
    defer report(second)
    defer print(first + second)
    assert(n < 2, `interrupt`)
    return second
}
print(claim(-1))
print(claim(0))
print(claim(1))
print(claim(2))
",
        true,
    );
}

#[test]
fn full_defer_mask_preserves_reverse_order_and_excess_fails_verification() {
    let program = |n: usize| {
        use std::fmt::Write as _;
        let mut actions = String::new();
        for i in 0..n {
            writeln!(actions, "defer print({i})").unwrap();
        }
        format!("fn release(): int {{\n{actions}return 1\n}}\nprint(release())\n")
    };
    let parsed = parse(&program(67), "overflow.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "overflow.prpl");
    let module = lower_program(&parsed.program, &checked);
    assert_eq!(
        emit_c11(&module, None).unwrap_err(),
        "SSA function 'release' exceeds 64 defer slots (67)"
    );
    compile_and_run_parity(&program(64), true);
}

#[test]
fn capped_loops_reach_the_last_signed_integer_without_wraparound() {
    compile_and_run_parity(
        r"
fn identity(value: int): int { return value }
let ordered = for i in 9223372036854775805..9223372036854775807 cap 4 {
    let n = identity(i)
    yield n
}
let concurrent = for i in 9223372036854775805..9223372036854775807 cap 4 { yield identity(i) }
print(ordered)
print(concurrent)
",
        true,
    );
}

#[test]
fn sync_c11_matches_prpl_vm_and_is_asan_ubsan_clean() {
    let src = r"
fn compute(n: int): int {
    defer print(`cleanup-1`)
    defer print(`cleanup-2`)
    let mut acc = 0
    let mut i = 0
    for i < n {
        i += 1
        if i == 2 {
            skip
        }
        if i == 5 {
            stop
        }
        acc += i * 3
    }
    return acc
}

let res = compute(10)
print(`res={res}`)
assert(res == 24, `expected 24`)
";
    compile_and_run_parity(src, false);
    compile_and_run_parity(src, true);
}

#[test]
fn checked_overflow_f002_and_div_zero_f004_trap_with_exit_2() {
    let ovf_src = "let x = 9223372036854775807 + 1\nprint(x)\n";
    compile_and_run_parity(ovf_src, false);

    let div0_src = "let x = div(10, 0)\nprint(x)\n";
    compile_and_run_parity(div0_src, false);
}

#[test]
fn may_wait_state_machine_unwinds_defer_mask_in_lifo_order_under_asan() {
    let src = r"
fn stream_task(x: int): yield int {
    defer print(`first-registered`)
    defer print(`second-registered`)
    yield x
    yield x + 1
}

stream_task(7)
print(`done`)
";
    let parsed = parse(src, "sm.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "sm.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c_src = C11Backend.emit(&pir).expect("emit state machine c11");
    assert!(c_src.contains("prpl_task_hdr_t"));
    assert!(c_src.contains("switch (f->hdr.state)"));
    assert!(c_src.contains("defer_mask"));
    assert!(c_src.contains("prpl_trampoline_run"));

    let dir = tempdir().unwrap();
    let bin = dir.path().join("sm_bin");
    compile_c11_with_options(
        &c_src,
        &bin,
        &BuildOptions {
            sanitize: true,
            ..BuildOptions::default()
        },
    )
    .expect("compile state machine under ASan+UBSan");

    let out = run_cmd_retry(&mut Command::new(&bin));
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "second-registered\nfirst-registered\ndone\n"
    );
}

#[test]
fn single_compile_mutant_schemata_switches_via_env_without_recompiling() {
    let src = r"
fn add(a: int, b: int): int {
    return a + b
}

test `add works` {
    assert(add(2, 3) == 5, `sum`)
}
";
    let parsed = parse(src, "mut.prpl");
    let checked = check_program(&parsed.program, "mut.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c_src = emit_c11_with_schemata(&pir, Some(0)).unwrap();
    assert!(c_src.contains("PRPL_MUTANT_ID"));

    let dir = tempdir().unwrap();
    let bin = dir.path().join("mut_bin");
    compile_c11_to_binary(&c_src, &bin).unwrap();

    // Baseline PRPL_MUTANT_ID=0 passes
    let base = run_cmd_retry(Command::new(&bin).env("PRPL_MUTANT_ID", "0"));
    assert_eq!(base.status.code(), Some(0));

    // Mutant PRPL_MUTANT_ID=1 (`a + b` -> `a - b`) is killed (F001 exit 2)
    let killed = run_cmd_retry(Command::new(&bin).env("PRPL_MUTANT_ID", "1"));
    assert_eq!(killed.status.code(), Some(2));
}

#[test]
fn packed_aligned_extern_and_embedded_meta_emit_valid_c11() {
    let src = r"
@pack
type Pkt = {
    tag: bool
    seq: int
}

@align(16)
type Vec2 = {
    x: float
    y: float
}

@allow_unsafe(`ffi`)
extern fn ext_ping(v: int): int

print(`ok`)
";
    let parsed = parse(src, "meta.prpl");
    let checked = check_program(&parsed.program, "meta.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c_src = emit_c11(&pir, None).unwrap();
    assert!(c_src.contains("__attribute__((packed))"));
    assert!(c_src.contains("_Alignas(16)"));
    assert!(c_src.contains("extern int64_t ext_ping(int64_t v);"));
    assert!(c_src.contains("PRPL_META_VERSION"));
    assert!(c_src.contains("PRPL_META_GIT_REV"));
    assert!(c_src.contains("PRPL_META_LOCK_SHA256"));
}

#[test]
fn deterministic_reproducible_sha256_and_cross_compilation() {
    let src = "fn sq(x: int): int {\n    return x * x\n}\nprint(sq(9))\n";
    let parsed = parse(src, "repro.prpl");
    let checked = check_program(&parsed.program, "repro.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c_src = emit_c11(&pir, None).unwrap();

    // Build in two completely different directories and verify identical SHA-256!
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let bin_a = dir_a.path().join("app");
    let bin_b = dir_b.path().join("app");
    compile_c11_to_binary(&c_src, &bin_a).unwrap();
    compile_c11_to_binary(&c_src, &bin_b).unwrap();

    let hash_a = sha256_file(&bin_a);
    let hash_b = sha256_file(&bin_b);
    assert_eq!(
        hash_a, hash_b,
        "binaries from two directories must be bit-identical"
    );

    // Cross-compile to ARM64 and RISC-V 64 Linux static ELF binaries via MIT zig cc!
    for target in [CrossTarget::LinuxAarch64, CrossTarget::LinuxRiscv64] {
        let out = dir_a.path().join(format!("app_{}", target.zig_triple()));
        compile_c11_with_options(
            &c_src,
            &out,
            &BuildOptions {
                target,
                ..BuildOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("cross-compile to {} failed: {e}", target.zig_triple()));
        let bytes = fs::read(&out).unwrap();
        assert_eq!(&bytes[0..4], b"\x7fELF", "expected valid ELF header");
    }

    // Verify all 6 CrossTarget triples format cleanly
    for target in [
        CrossTarget::LinuxX86_64,
        CrossTarget::MacosX86_64,
        CrossTarget::MacosAarch64,
        CrossTarget::WindowsX86_64,
    ] {
        let (_, args) = build_compiler_args(
            Path::new("a.c"),
            Path::new("a"),
            &BuildOptions {
                target,
                ..BuildOptions::default()
            },
        )
        .unwrap();
        assert!(args.iter().any(|a| a == target.zig_triple()));
    }
}

#[test]
fn c11_csv_loader_and_all_operators_and_control_flow_parity() {
    let examples_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/language/examples");
    let adults_src = fs::read_to_string(examples_dir.join("01_adults.prpl")).unwrap();
    let parsed = parse(&adults_src, "01_adults.prpl");
    let checked = check_program(&parsed.program, "01_adults.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c_src = emit_c11(&pir, None).unwrap();
    let dir = tempdir().unwrap();
    let bin = dir.path().join("adults");
    compile_c11_to_binary(&c_src, &bin).unwrap();
    let out = run_cmd_retry(Command::new(&bin).current_dir(&examples_dir));
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Ada from London is an adult\nChen from Taipei is an adult\n2 adults out of 4 people\n"
    );

    let ops_src = r"
fn calc_ops(a: int, b: int): int {
    let mut x = a
    x -= 1
    x *= 2
    if x != b && x >= 2 || false {
        return (x % 5) + (2 ^ 3) - (-1)
    } else {
        return 0
    }
}
let mut s = 0
for i in 0..4 {
    s += i
}
let f: float = 3.5 + 1.0 - 2.0 * 1.0 / 2.0
let ok: bool = !false && (1 <= 2) && (3 > 2) && (1 < 2)
mem.limit(1024, () => {
    print(`calc={calc_ops(4, 99)} s={s} f={f} ok={ok}`)
})
";
    compile_and_run_parity(ops_src, false);

    let exit_src = "exit `stop-now`\n";
    let p_ex = parse(exit_src, "ex.prpl");
    let c_ex = check_program(&p_ex.program, "ex.prpl");
    let pir_ex = lower_program(&p_ex.program, &c_ex);
    let bin_ex = dir.path().join("ex");
    compile_c11_to_binary(&emit_c11(&pir_ex, None).unwrap(), &bin_ex).unwrap();
    let out_ex = run_cmd_retry(&mut Command::new(&bin_ex));
    assert_eq!(out_ex.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out_ex.stderr).contains("stop-now"));
}

#[test]
fn c11_adapter_and_cross_compiler_args_assertions() {
    use prpl_backend::TargetCap;
    assert_eq!(C11Backend.name(), "c11");
    let caps = C11Backend.capabilities();
    assert!(caps.has(TargetCap::Threads));
    assert!(caps.has(TargetCap::Heap));
    assert!(caps.has(TargetCap::Spill));

    assert!(CrossTarget::LinuxX86_64.is_linux_musl());
    assert!(!CrossTarget::MacosAarch64.is_linux_musl());
    assert_eq!(
        CrossTarget::HostNative.is_linux_musl(),
        cfg!(target_os = "linux")
    );

    let (_, musl_args) =
        build_compiler_args(Path::new("a.c"), Path::new("a"), &BuildOptions::default()).unwrap();
    assert!(musl_args.iter().any(|a| a == "-Wl,--build-id=none"));

    let (_, san_args) = build_compiler_args(
        Path::new("a.c"),
        Path::new("a"),
        &BuildOptions {
            sanitize: true,
            ..BuildOptions::default()
        },
    )
    .unwrap();
    assert!(!san_args.iter().any(|a| a == "-Wl,--build-id=none"));
    assert!(san_args.iter().any(|a| a.contains("fsanitize=address")));

    let (_, mac_args) = build_compiler_args(
        Path::new("a.c"),
        Path::new("a"),
        &BuildOptions {
            target: CrossTarget::MacosAarch64,
            ..BuildOptions::default()
        },
    )
    .unwrap();
    assert!(!mac_args.iter().any(|a| a == "-Wl,--build-id=none"));
}

#[test]
fn c11_schemata_and_statemachine_assertions() {
    let sch_src = "fn cmp_sub(a: int, b: int): int {\n    if a == b { return a - b } else { return a + b }\n}\n";
    let sp = parse(sch_src, "s.prpl");
    let sc = check_program(&sp.program, "s.prpl");
    let spir = lower_program(&sp.program, &sc);
    let sc_c = emit_c11_with_schemata(&spir, None).unwrap();
    assert!(sc_c.contains("prpl_active_mutant_id() == 1"));
    assert!(sc_c.contains("prpl_active_mutant_id() == 2"));
    assert!(sc_c.contains("prpl_active_mutant_id() == 3"));
    assert!(sc_c.contains("        return"));

    let sm_src = "type Pt = { x: int }\nfn id_pt(p: Pt): int { return p.x }\nfn nested_gen(flag: bool): yield int {\n    if flag { yield 1 }\n    for i in 0..2 { yield i }\n}\ndefer print(`end`)\nprint(1)\n";
    let mp = parse(sm_src, "m.prpl");
    let mc = check_program(&mp.program, "m.prpl");
    let mpir = lower_program(&mp.program, &mc);
    let mc_c = emit_c11(&mpir, None).unwrap();
    assert!(mc_c.contains("prpl_rec_Pt prpl_v_p"));
    assert!(mc_c.contains("case 1:"));
    assert!(mc_c.contains("case 2:"));
    assert!(mc_c.contains("puts(\"end\");"));
}

#[test]
fn task_6_6_sync_conformance_suite_matches_vm_byte_for_byte_under_asan_ubsan() {
    let cases_dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/language/conformance/cases");
    let sync_cases = [
        "ctl_assert",
        "ctl_exit",
        "ctl_for_forms",
        "ctl_is",
        "err_or_forms",
        "fn_basics",
        "l3_extern",
        "l3_layout",
        "lex_numbers_text",
        "syn_continuation",
        "typ_arrays",
        "typ_as_passes_error",
        "typ_broadcast",
        "typ_int_div",
        "typ_mix",
        "typ_optional",
        "typ_overflow",
        "typ_static_narrowing_ok",
        "val_destructuring",
        "val_let_mut",
        "val_spread",
    ];
    let dir = tempdir().unwrap();
    run_parallel(sync_cases.len(), |i| {
        let name = sync_cases[i];
        let path = cases_dir.join(format!("{name}.prpl"));
        let src = fs::read_to_string(&path).expect("read conformance case");
        let parsed = parse(&src, &path.display().to_string());
        assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
        let checked = check_program(&parsed.program, &path.display().to_string());
        let pir = lower_program(&parsed.program, &checked);
        let c_src = emit_c11(&pir, None).unwrap_or_else(|e| panic!("{name} emit: {e}"));

        let bin = dir.path().join(name);
        compile_c11_with_options(
            &c_src,
            &bin,
            &BuildOptions {
                sanitize: true,
                opt_level: 1,
                ..BuildOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{name} ASan+UBSan compile: {e}"));

        let native = run_cmd_retry(Command::new(&bin).current_dir(&cases_dir));
        let vm = run_program(
            &parsed.program,
            &VmConfig {
                base_dir: cases_dir.clone(),
                ..VmConfig::default()
            },
        );
        assert_eq!(
            native.status.code().unwrap_or(-1),
            vm.exit_code,
            "{name} exit code mismatch (stderr={})",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&native.stdout),
            vm.stdout,
            "{name} stdout mismatch"
        );
    });
}

#[test]
fn task_17_1_ergonomics_c11_vm_parity_under_asan_ubsan() {
    // Verify Tasks 13.1-13.3 + 17.1 ergonomics (pure raw backticks, interpolated """,
    // nested destructuring, unified .. / ..= slicing, iterable/streamable text, Level 1 enum,
    // unit-typed mem.limit trailing block, Day-1 methods) under ASan+UBSan!
    let ergo = r#"
use `std/mem`
enum Color { Red, Blue }
let c = Color.Red
let arr = [10, 20, 30, 40, 50]
let obj = { k: `ok`, sub: { inner: 42 }, nums: [1, 2, 3, 4] }
let { k, sub: { inner: renamed }, nums: [_, ...tail] } = obj
let [head, ...mid, last] = arr
let raw = `C:\\\\tmp\\\\\\\{not_interp}`
let card = `k="\{k}" id=\{renamed}
tail=\{tail} slice=\{arr[1..=2]} last=\{arr[-1]}`
print(raw)
print(card)
print(arr.map(x => x * 2).filter(x => x >= 60), head, mid, last)
let mut chars_out = ``
for ch in `PRPL` {
    chars_out = `\{chars_out}\{ch}-`
}
print(chars_out, `a b c` |> filter(ch => ch != ` `) |> map(ch => ch.upper()) |> take(2), `abcdef`.chunks(2))
let lim_res = mem.limit(1<MB>) {
    return 1..=4
}
print(lim_res, c is Color.Red)
"#;
    compile_and_run_parity(ergo, true);
}

fn assert_case_sanitized_parity(
    cases_dir: &Path,
    out_dir: &Path,
    name: &str,
    c_src: &str,
    (vm_exit, vm_stdout): (i32, &str),
    opts: &BuildOptions,
    tag: &str,
) {
    let bin = out_dir.join(format!("{name}_{tag}"));
    compile_c11_with_options(c_src, &bin, opts)
        .unwrap_or_else(|e| panic!("{name} {tag} compile: {e}"));
    let mut command = if opts.tsan && cfg!(target_os = "linux") {
        let mut command = Command::new("setarch");
        command.args([std::env::consts::ARCH, "-R", "--"]).arg(&bin);
        command
    } else {
        Command::new(&bin)
    };
    let out = run_cmd_retry(command.current_dir(cases_dir));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("WARNING: ThreadSanitizer"),
        "{name} TSan data race detected:\n{stderr}"
    );
    assert_eq!(
        out.status.code().unwrap_or(-1),
        vm_exit,
        "{name} {tag} exit code mismatch (stderr={stderr})"
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        vm_stdout,
        "{name} {tag} stdout mismatch"
    );
}

#[test]
fn task_6_7_may_wait_defer_cap_generator_mem_limit_parity_under_asan_ubsan_tsan() {
    let (_, tsan_args) = build_compiler_args(
        Path::new("a.c"),
        Path::new("a"),
        &BuildOptions {
            tsan: true,
            ..BuildOptions::default()
        },
    )
    .unwrap();
    assert!(tsan_args.iter().any(|a| a == "-fsanitize=thread"));
    assert!(tsan_args.iter().any(|a| a == "-pthread"));

    let cases_dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/language/conformance/cases");
    let may_wait_cases = [
        "ctl_defer",
        "con_cap_order",
        "con_cap_cancel",
        "con_sum_determinism",
        "str_generators",
        "mem_limit",
        "mem_limit_nested",
        "mem_yield_moves",
    ];
    let dir = tempdir().unwrap();
    let asan_opts = BuildOptions {
        sanitize: true,
        opt_level: 1,
        ..BuildOptions::default()
    };
    let tsan_opts = BuildOptions {
        tsan: true,
        opt_level: 1,
        ..BuildOptions::default()
    };
    run_parallel(may_wait_cases.len(), |i| {
        let name = may_wait_cases[i];
        let path = cases_dir.join(format!("{name}.prpl"));
        let src = fs::read_to_string(&path).expect("read conformance case");
        let parsed = parse(&src, &path.display().to_string());
        assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
        let checked = check_program(&parsed.program, &path.display().to_string());
        let pir = lower_program(&parsed.program, &checked);
        let c_src = emit_c11(&pir, None).unwrap_or_else(|e| panic!("{name} emit: {e}"));

        if name == "str_generators" {
            assert!(c_src.contains("prpl_task_hdr_t"));
            assert!(c_src.contains("switch (f->hdr.state)"));
            assert!(c_src.contains("defer_mask") || c_src.contains("prpl_unwind_count_up"));
        }

        let vm = run_program(
            &parsed.program,
            &VmConfig {
                base_dir: cases_dir.clone(),
                ..VmConfig::default()
            },
        );
        assert_case_sanitized_parity(
            &cases_dir,
            dir.path(),
            name,
            &c_src,
            (vm.exit_code, &vm.stdout),
            &asan_opts,
            "asan",
        );
        assert_case_sanitized_parity(
            &cases_dir,
            dir.path(),
            name,
            &c_src,
            (vm.exit_code, &vm.stdout),
            &tsan_opts,
            "tsan",
        );
    });
}

#[test]
fn task_6_7_defer_unwinds_on_memory_error_and_generator_fault() {
    // Defer unwind on MemoryError inside mem.limit + generator defer unwind on fault
    let mem_defer = r"
use `std/mem`
fn alloc_with_defer(): int {
    defer print(`first-defer`)
    defer print(`second-defer`)
    let xs = for i in 0..500 {
        yield i
    }
    return len(xs)
}
let r = mem.limit(1_000, () => alloc_with_defer())
if r is MemoryError.Full(needed, limit) {
    print(`caught {needed}/{limit}`)
}
";
    compile_and_run_parity(mem_defer, true);

    let gen_defer_fault = r"
fn failing_gen(n: int): yield int {
    defer print(`gen-defer-1`)
    defer print(`gen-defer-2`)
    let mut i = 0
    for i < n {
        if i == 2 {
            assert(false, `gen-boom`)
        }
        yield i
        i += 1
    }
}
for x in failing_gen(5) {
    print(`got {x}`)
}
";
    compile_and_run_parity(gen_defer_fault, true);

    // Multi-yield generator with locals inside while + if (verifies state IDs and frame lifting)
    let multi_yield_gen = r"
fn pairs(n: int): yield int {
    let mut i = 0
    for i < n {
        let doubled = i * 2
        if doubled > 0 {
            let bonus = doubled + 10
            print(`bonus={bonus}`)
        }
        yield doubled
        yield doubled + 1
        i += 1
    }
}
print(pairs(3) |> collect())
";
    compile_and_run_parity(multi_yield_gen, true);
}

fn sha256_file(path: &Path) -> String {
    let bytes = fs::read(path).unwrap();
    let digest = Sha256::digest(&bytes);
    format!("{digest:x}")
}

#[test]
fn composed_accounts_and_union_record_guards_match_the_vm() {
    compile_and_run_parity(
        include_str!("../../../examples/account_types/main.prpl"),
        true,
    );
}

#[test]
fn value_emitter_handles_entrypoint_arguments_with_a_scalar_body() {
    for (params, needs_values) in [("", false), ("args: text[]", true)] {
        let source = format!("fn main({params}): int {{ return 0 }}");
        let parsed = parse(&source, "entry.prpl");
        assert!(parsed.diags.is_empty());
        let pir = lower_program(
            &parsed.program,
            &check_program(&parsed.program, "entry.prpl"),
        );
        assert_eq!(
            prpl_backend_c11::emit_val::needs_value_emitter(&pir, None),
            needs_values
        );
    }
}

#[test]
fn native_document_codecs_validate_nested_lists_aliases_and_defaults() {
    let source = r"use `std/data`
type Reading = { count: int, label: text = `untitled` }
type Batch = { rows: Reading[] }
type Message = { text: text }
type Payload = Reading | Message
let input = read(`good.json`) or exit `read`
let doc = data.parse(input, `json`) or exit `decode`
let batches = doc as Batch[] or exit `validate`
print(`{batches[0].rows[0].label}={batches[0].rows[0].count}`)
let encoded = data.format(batches[0].rows[0].count, `json`) or exit `encode`
print(encoded)
let bad = read(`bad.json`) or exit `read`
let quoted = read(`quoted.json`) or exit `read`
let quoted_doc = data.parse(quoted, `json`) or exit `decode`
let quoted_result = quoted_doc as Batch[]
if quoted_result is ValidationError { print(`quoted {quoted_result.path}`) }
let invalid = data.parse(bad, `json`) or exit `decode`
let result = invalid as Batch[]
if result is ValidationError { print(result.path) }
let miss = [{ unknown: true }] as Payload[]
if miss is ValidationError { print(`{miss.path}: {miss.message}`) }
";
    let parsed = parse(source, "schema.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let pir = lower_program(
        &parsed.program,
        &check_program(&parsed.program, "schema.prpl"),
    );
    let dir = tempdir().unwrap();
    let bin = dir.path().join("schema");
    compile_c11_to_binary(&emit_c11(&pir, None).unwrap(), &bin).unwrap();
    fs::write(dir.path().join("good.json"), r#"[{"rows":[{"count":42}]}]"#).unwrap();
    fs::write(
        dir.path().join("quoted.json"),
        r#"[{"rows":[{"count":"42"}]}]"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("bad.json"),
        r#"[{"rows":[{"count":"bad"}]}]"#,
    )
    .unwrap();
    let native = run_cmd_retry(Command::new(bin).current_dir(dir.path()));
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&native.stdout),
        "untitled=42\n42\nquoted [0].rows[0].count\n[0].rows[0].count\n[0]: no matching union member\n"
    );
}

#[test]
fn value_loop_skips_one_item_and_stops_before_the_end() {
    compile_and_run_parity(
        r"
let values = [11, 22, 33, 44]
let mut n = 0
for {
    n += 1
    if n == 2 { skip }
    if n > 3 { stop }
    print(values[n - 1])
}
print(n)
",
        true,
    );
}

#[test]
fn pooled_list_maps_preserve_order_and_field_captures() {
    let source = r"
type Inputs = { rows: int[], scale: int }
fn scale(x: int, n: int): int { return x * n }
let data: Inputs = { rows: [3, 5, 2, 1, 8, 7], scale: 4 }
for iteration in 0..24 {
    let mapped = for row in data.rows cap 4 { yield scale(row, data.scale) }
    let incremented = for row in mapped cap 3 { yield row + iteration }
    print(incremented)
}
";
    let p = parse(source, "pool.prpl");
    let checked = check_program(&p.program, "pool.prpl");
    let c = emit_c11(&lower_program(&p.program, &checked), None).unwrap();
    // Distinguish the two generated maps from the runtime's generic lane dispatcher.
    assert_eq!(c.matches("prpl_cap_submit(&_capw").count(), 2);
    assert_eq!(c.matches("prpl_cap_submit(&job, prpl_lane_run,").count(), 1);
    assert_eq!(c.matches("static void prpl_cap_submit(").count(), 1);
    assert_eq!(c.matches("prpl_cap_start(").count(), 2);
    compile_and_run_parity(source, true);
}

#[test]
fn unavailable_transports_never_fabricate_success_and_mocks_recover() {
    compile_and_run_parity(
        r"
use `std/http`
use `std/testing`
use `std/db`
let url = `ftp://service.invalid`
let missing = http.get(url)
assert(missing is UnimplementedError)
let rows = db.query(`SELECT 1`)
assert(rows is UnimplementedError)
let bound = db.query_with(`SELECT ?`, [42])
assert(bound is UnimplementedError)
testing.mock_down(url)
let down = http.get(url)
assert(down is HttpError)
testing.mock(url, `created`, 201)
let page = http.get(url) or exit `mock failed`
assert(page.status == 201)
assert(page.body == `created`)
print(page.status, page.body)
",
        true,
    );
}

#[test]
fn retry_observes_early_errors_and_preserves_the_final_attempt() {
    let source = include_str!("../../../tests/language/native_readers/retry_test.prpl");
    let parsed = parse(source, "retry.prpl");
    let run = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(run.exit_code, 0);
    assert_eq!(run.stdout, "retry passed\n");
    compile_and_run_parity(source, true);
}

#[test]
fn signed_products_and_marked_skips_match_the_vm() {
    compile_and_run_parity(
        r"
use `std/mem`
use `std/board`
let rows: Board<int[]> = board.open({ storage: `exclusive` })
let bytes = for i in 0..1537 { yield i % 256 - 128 }
board.put(rows, 0, bytes)
let packed = board.get(rows, 0) or []
print(dot_i8(packed, packed))
print(norm2_i8(packed))
let mut seen = for i in 0..10 { yield false }
for i in [3, 5, 3, -1, 9, 0] {
    if seen[i] { skip }
    seen[i] = true
    print(i)
}
",
        true,
    );
}

#[test]
fn signed_products_reject_length_and_range_errors_on_both_engines() {
    for expr in ["dot_i8([1], [])", "norm2_i8([-129])", "dot_i8([1], [128])"] {
        let source = format!("print({expr})");
        let parsed = parse(&source, "bytes.prpl");
        let vm = run_program(&parsed.program, &VmConfig::default());
        assert_ne!(vm.exit_code, 0);
        assert_eq!(vm.fault.unwrap().code, "F005");
        compile_and_run_parity(&source, true);
    }
}
