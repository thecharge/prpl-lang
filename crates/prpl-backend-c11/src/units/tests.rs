//! Test the object driver directly, including the boundary between compile and link flags.
use super::{BuildOptions, NativeUnits, PassTracer, compile_units, file_error, link_only};
use crate::native_launch::run_cmd_retry;
use std::{io, process::Command};

#[test]
fn link_flags_and_file_failures_are_distinct() {
    for flag in ["-Wl,--build-id=none", "-no-pie", "-static"] {
        assert!(link_only(flag));
    }
    for flag in ["-Wall", "-fno-pie", "-std=c11"] {
        assert!(!link_only(flag));
    }
    assert_eq!(
        file_error(&io::Error::other("disk full")),
        "write C11 source: disk full"
    );
}

#[cfg(unix)]
#[test]
fn compiler_receives_only_phase_specific_flags() {
    use super::Driver;
    const RECORD: &str = "RECORD";
    let work = tempfile::tempdir().unwrap();
    let record = work.path().join("arguments");
    let script = work.path().join("driver.sh");
    std::fs::write(&script, r#"printf '%s\n' "$@" > "$RECORD""#).unwrap();
    let mut command = Command::new("sh");
    command.env(RECORD, &record);
    let driver = Driver {
        command,
        program: "sh",
        is_linux_musl: false,
        flags: vec![
            script.display().to_string(),
            "-O2".into(),
            "-Wl,--as-needed".into(),
            "-static".into(),
            "-no-pie".into(),
        ],
    };
    for (linking, expected) in [
        (false, "-O2\n-c\ninput\n-o\noutput\n"),
        (
            true,
            "-O2\n-Wl,--as-needed\n-static\n-no-pie\ninput\n-o\noutput\n-lm\n",
        ),
    ] {
        driver
            .run(&["input".into()], std::path::Path::new("output"), linking)
            .unwrap();
        assert_eq!(std::fs::read_to_string(&record).unwrap(), expected);
    }
}

#[test]
fn broken_object_and_link_preserve_previous_program_until_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("result");
    let mut units = NativeUnits {
        entry: "int a(void); int b(void); int main(void) { return a() + b(); }".into(),
        runtime: Vec::new(),
        functions: vec![
            ("a".into(), "int a(void) { return 12; }".into()),
            ("b".into(), "int b(void) { return 30; }".into()),
        ],
    };
    let compile = |units: &NativeUnits| {
        let mut tracer = PassTracer::default();
        compile_units(units, &binary, &BuildOptions::default(), &mut tracer)?;
        let names: Vec<_> = tracer
            .spans()
            .iter()
            .map(|s| s.name.split('.').nth(3).unwrap())
            .collect();
        assert_eq!(names, ["entry", "a", "b"]);
        Ok::<_, String>(())
    };
    compile(&units).unwrap();
    let status = || run_cmd_retry(&mut Command::new(&binary)).status.code();
    assert_eq!(status(), Some(42));
    for broken in ["invalid source", "int missing(void) { return 1; }"] {
        units.functions[1].1 = broken.into();
        assert!(compile(&units).unwrap_err().contains("C11 compile failed"));
        assert_eq!(status(), Some(42));
    }
    units.functions[1].1 = "int b(void) { return 31; }".into();
    compile(&units).unwrap();
    assert_eq!(status(), Some(43));
}

#[test]
fn separate_functions_import_dependencies_and_execute_in_source_order() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/units_tests_separate_functions_import_dependencies_and_execu.prpl"
    ));
    let parsed = prpl_syntax::parse(source, "fees.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "fees.prpl");
    let module = prpl_pir::lower_program(&parsed.program, &checked);
    let (sender, receiver) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        sender.send(super::emit_native_units(&module)).unwrap();
    });
    let units = receiver
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap()
        .unwrap();
    worker.join().unwrap();
    assert!(units.entry.starts_with("#define PRPL_NATIVE_ROOT 1\n"));
    let names: Vec<_> = units
        .functions
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["half", "fee"]);
    assert!(
        units.functions[1]
            .1
            .contains("prpl_ufn_half(int64_t prpl_uv_n);")
    );
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("fees");
    compile_units(
        &units,
        &binary,
        &BuildOptions::default(),
        &mut PassTracer::default(),
    )
    .unwrap();
    let result = run_cmd_retry(&mut Command::new(binary));
    assert!(result.status.success());
    assert_eq!(result.stdout, b"42\n");
    assert!(result.stderr.is_empty());
}

#[test]
fn entry_compile_flags_switches_o3_to_os_and_strips_mllvm_only_for_sharded_o3() {
    let driver = super::Driver {
        command: Command::new("zig"),
        flags: vec![
            "cc".into(),
            "-std=c11".into(),
            "-O3".into(),
            "-mllvm".into(),
            "-inline-threshold=15".into(),
            "-Wl,--gc-sections".into(),
        ],
        program: "zig",
        is_linux_musl: true,
    };
    let o3 = BuildOptions {
        opt_level: 3,
        ..BuildOptions::default()
    };
    let sharded = driver.entry_compile_flags(&o3, true);
    assert!(sharded.contains(&"-Os".to_owned()));
    assert!(!sharded.contains(&"-O3".to_owned()));
    assert!(!sharded.contains(&"-mllvm".to_owned()));
    assert!(!sharded.contains(&"-inline-threshold=15".to_owned()));
    assert!(!sharded.contains(&"-Wl,--gc-sections".to_owned()));

    let unsharded = driver.entry_compile_flags(&o3, false);
    assert!(unsharded.contains(&"-O3".to_owned()));
    assert!(unsharded.contains(&"-mllvm".to_owned()));

    for opts in [
        BuildOptions {
            opt_level: 2,
            ..o3.clone()
        },
        BuildOptions {
            small: true,
            ..o3.clone()
        },
        BuildOptions {
            sanitize: true,
            ..o3.clone()
        },
        BuildOptions { tsan: true, ..o3 },
    ] {
        let flags = driver.entry_compile_flags(&opts, true);
        assert!(flags.contains(&"-O3".to_owned()), "{opts:?}");
        assert!(flags.contains(&"-mllvm".to_owned()), "{opts:?}");
    }
}
