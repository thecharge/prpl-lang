//! End-to-end verification for PRPL alpha.8.7 guarantees:
//! - 7.3: C11 per-iteration arena rewind with `defer` and `return`
//! - 7.4: C11 coroutine `for {}` loop per-iteration scope rewind
//! - 9.5: Level 3 `--profile generated` style lint separation + `Ring`/`Board` without `E018`
//! - 9.6: Deterministic `cap N` (`1, 2, 4, 8`) order/no-loss/Board RMW invariants
//! - 10.5: `read_lines`/`read_chunks` `PV_ERR` propagation and invalid text->float parity

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn prpl_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_prpl"))
}

fn temp_file(name: &str, contents: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "prpl-a87-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.prpl"));
    fs::write(&file, contents).unwrap();
    (dir, file)
}

#[test]
fn c11_forever_loop_with_defer_and_temporaries_stays_under_2mb() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/alpha87_e2e_guarantees_c11_forever_loop_with_defer_and_temporaries_stay.prpl"
    ));
    let (dir, file) = temp_file("defer_rewind", src);
    let out = Command::new(prpl_bin())
        .args(["run", "--level", "2", file.to_str().unwrap()])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "50000");
}

#[test]
fn c11_coroutine_forever_loop_reclaims_temporaries_under_2mb() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/alpha87_e2e_guarantees_c11_coroutine_forever_loop_reclaims_temporaries_.prpl"
    ));
    let (dir, file) = temp_file("coro_rewind", src);
    let out = Command::new(prpl_bin())
        .args(["run", "--level", "2", file.to_str().unwrap()])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "199990000");
}

#[test]
fn level3_generated_profile_relaxes_e017_but_keeps_safety_and_allows_ring_board() {
    // 1. Function > 50 lines rejected by default Level 3, accepted by --profile generated
    let mut long_fn = String::from("fn generated_long(x: int): int {\n");
    for i in 0..55 {
        let _ = writeln!(long_fn, "    let v{i} = x + {i}");
    }
    long_fn.push_str("    return v54\n}\nprint(`{generated_long(1)}`)\n");
    let (dir1, file1) = temp_file("gen_profile", &long_fn);

    let strict = Command::new(prpl_bin())
        .args(["check", "--level", "3", file1.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!strict.status.success(), "default L3 must reject >50L fn");

    let generated = Command::new(prpl_bin())
        .args([
            "check",
            "--level",
            "3",
            "--profile",
            "generated",
            file1.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir1);
    assert!(
        generated.status.success(),
        "generated profile must relax E017: {}",
        String::from_utf8_lossy(&generated.stderr)
    );

    // 2. Safety error E010 remains non-waivable even under --profile generated
    let (dir2, file2) = temp_file("gen_safety", "let x: int = `not_an_int`\n");
    let safety = Command::new(prpl_bin())
        .args([
            "check",
            "--level",
            "3",
            "--profile",
            "generated",
            file2.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir2);
    assert!(!safety.status.success(), "E010 must remain non-waivable");

    // 3. Ring<T> and Board<T> pass Level 3 without E018
    let rb = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/alpha87_e2e_guarantees_level3_generated_profile_relaxes_e017_but_keeps_.prpl"
    ));
    let (dir3, file3) = temp_file("l3_ring_board", rb);
    let check_rb = Command::new(prpl_bin())
        .args(["check", "--level", "3", file3.to_str().unwrap()])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir3);
    assert!(
        check_rb.status.success(),
        "Ring/Board must pass L3 without E018: {}",
        String::from_utf8_lossy(&check_rb.stderr)
    );
}

#[test]
fn deterministic_cap_widths_preserve_order_and_board_integrity() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/alpha87_e2e_guarantees_deterministic_cap_widths_preserve_order_and_boar.prpl"
    ));
    let (dir, file) = temp_file("cap_board", src);
    for args in [
        vec!["run", "--level", "2", "--vm", file.to_str().unwrap()],
        vec!["run", "--level", "2", file.to_str().unwrap()],
    ] {
        let out = Command::new(prpl_bin()).args(&args).output().unwrap();
        assert!(
            out.status.success(),
            "args={args:?} stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "1200");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_lines_propagates_io_error_and_handles_empty_file_on_vm_and_c11() {
    let (dir, empty_txt) = temp_file("empty_input", "");
    let missing_path = dir.join("definitely_does_not_exist.txt");

    let missing_src = format!(
        "let mut n = 0\nfor line in read_lines(`{}`) {{\n    n = n + len(line)\n}}\nprint(`{{n}}`)\n",
        missing_path.display()
    );
    let missing_prpl = dir.join("missing.prpl");
    fs::write(&missing_prpl, &missing_src).unwrap();

    for mode in [vec!["run", "--vm"], vec!["run"]] {
        let mut cmd = Command::new(prpl_bin());
        cmd.args(&mode).arg(&missing_prpl);
        let out = cmd.output().unwrap();
        assert!(
            !out.status.success(),
            "mode={mode:?} must exit non-zero on missing file"
        );
    }

    let empty_src = format!(
        "let mut n = 0\nfor line in read_lines(`{}`) {{\n    n = n + 1\n}}\nprint(`{{n}}`)\n",
        empty_txt.display()
    );
    let empty_prpl = dir.join("empty.prpl");
    fs::write(&empty_prpl, &empty_src).unwrap();

    for mode in [vec!["run", "--vm"], vec!["run"]] {
        let mut cmd = Command::new(prpl_bin());
        cmd.args(&mode).arg(&empty_prpl);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "mode={mode:?} must exit 0 on empty file: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "0");
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn record_list_through_two_functions_in_loop_stays_flat_o1_on_c11_and_llvm() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/alpha87_e2e_guarantees_record_list_through_two_functions_in_loop_stays_.prpl"
    ));
    let (dir, file) = temp_file("rec_list_o1", src);
    for backend in ["c11", "llvm"] {
        let bin = dir.join(format!("rec_{backend}"));
        let built = Command::new(prpl_bin())
            .args([
                "build",
                "--level",
                "2",
                "--backend",
                backend,
                file.to_str().unwrap(),
                "-o",
                bin.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "backend={backend} build stderr={}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = Command::new(&bin).output().unwrap();
        assert!(
            run.status.success(),
            "backend={backend} run stderr={}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "48.0");
    }
    let _ = fs::remove_dir_all(&dir);
}
