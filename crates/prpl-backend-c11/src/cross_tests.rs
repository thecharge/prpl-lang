use super::*;

#[test]
fn inline_threshold_and_fast_linker_flag_matrix() {
    let cases = [
        ("zig", 3, false, false),
        ("zig", 2, false, false),
        ("zig", 3, true, false),
        ("zig", 3, false, true),
        ("cc", 3, false, false),
    ];
    for (program, opt_level, any_san, small) in cases {
        let opts = BuildOptions {
            opt_level,
            small,
            sanitize: any_san,
            ..BuildOptions::default()
        };
        let mut args = Vec::new();
        push_opt_and_small_flags(program, &mut args, &opts, any_san);
        let has_inline = args.iter().any(|a| a == "-inline-threshold=15");
        assert!(
            !has_inline,
            "{program} O{opt_level} san={any_san} small={small} should not cap inline threshold"
        );
    }

    let mut zig_args = Vec::new();
    push_fast_linker_flag("zig", false, &mut zig_args);
    assert!(zig_args.is_empty());

    let mut san_args = Vec::new();
    push_fast_linker_flag("cc", true, &mut san_args);
    assert!(san_args.is_empty());

    let mut cc_args = Vec::new();
    push_fast_linker_flag("cc", false, &mut cc_args);
    if cfg!(target_os = "linux")
        && (has_tool("mold", &["--version"]) || has_tool("ld.lld", &["--version"]))
    {
        assert_eq!(cc_args.len(), 2);
        assert!(cc_args[0].starts_with("-fuse-ld="));
        assert_eq!(cc_args[1], "-Wl,-z,keep-text-section-prefix");
    }
}

fn assert_hardening(
    program: &str,
    target: CrossTarget,
    opt_level: u8,
    any_san: bool,
    expected: &[&str],
) {
    let opts = BuildOptions {
        target,
        opt_level,
        sanitize: any_san,
        ..BuildOptions::default()
    };
    let mut args = Vec::new();
    push_hardening_flags(program, &mut args, &opts, any_san);
    let actual: Vec<&str> = args.iter().map(String::as_str).collect();
    assert_eq!(
        actual, expected,
        "{program} {target:?} O{opt_level} san={any_san}"
    );
}

#[test]
fn hardening_flags_matrix_covers_sanitizers_compilers_and_targets() {
    let ssp = "-fstack-protector-strong";
    let init_zero = "-ftrivial-auto-var-init=zero";
    let clash = "-fstack-clash-protection";
    let fort = "-D_FORTIFY_SOURCE=2";
    let relro = "-Wl,-z,relro,-z,now";
    let nx = "-Wl,-z,noexecstack";
    let fpie = "-fPIE";
    let pie = "-pie";

    assert_hardening("zig", CrossTarget::LinuxX86_64, 2, true, &[]);
    assert_hardening(
        "zig",
        CrossTarget::LinuxX86_64,
        2,
        false,
        &[ssp, init_zero, clash, relro, nx, fpie, pie],
    );
    assert_hardening(
        "zig",
        CrossTarget::LinuxArmv7,
        2,
        false,
        &[ssp, init_zero, clash, relro, nx],
    );
    assert_hardening(
        "zig",
        CrossTarget::FreebsdX86_64,
        2,
        false,
        &[ssp, init_zero, relro, nx],
    );
    assert_hardening(
        "zig",
        CrossTarget::WindowsX86_64,
        2,
        false,
        &[ssp, init_zero],
    );

    let mut cc_o1 = vec![ssp];
    if cfg!(target_os = "linux") {
        cc_o1.extend([init_zero, clash]);
    }
    if cfg!(all(target_os = "linux", target_env = "gnu")) {
        cc_o1.push(fort);
    }
    if cfg!(target_os = "linux") {
        cc_o1.extend([relro, nx, fpie, pie]);
    }
    assert_hardening("cc", CrossTarget::HostNative, 1, false, &cc_o1);

    let mut cc_o0 = vec![ssp];
    if cfg!(target_os = "linux") {
        cc_o0.extend([init_zero, clash, relro, nx, fpie, pie]);
    }
    assert_hardening("cc", CrossTarget::HostNative, 0, false, &cc_o0);

    let mut cc_win = vec![ssp];
    if cfg!(target_os = "linux") {
        cc_win.push(init_zero);
    }
    if cfg!(all(target_os = "linux", target_env = "gnu")) {
        cc_win.push(fort);
    }
    if cfg!(target_os = "linux") {
        cc_win.extend([fpie, pie]);
    }
    assert_hardening("cc", CrossTarget::WindowsX86_64, 2, false, &cc_win);

    let (_, default_args) =
        driver_flags(Path::new("unit.c"), &BuildOptions::default()).expect("default driver flags");
    assert!(default_args.iter().any(|a| a == ssp));
}

#[test]
fn push_opt_and_small_flags_matrix_covers_compilers_levels_and_sanitizers() {
    let cases = [
        (
            "zig",
            3,
            false,
            false,
            CrossTarget::LinuxX86_64,
            "-O3",
            true,
            false,
        ),
        (
            "zig",
            2,
            false,
            false,
            CrossTarget::LinuxX86_64,
            "-O2",
            false,
            false,
        ),
        (
            "zig",
            3,
            true,
            false,
            CrossTarget::LinuxX86_64,
            "-Oz",
            false,
            false,
        ),
        (
            "zig",
            3,
            true,
            true,
            CrossTarget::LinuxX86_64,
            "-O3",
            false,
            false,
        ),
        (
            "cc",
            5,
            true,
            false,
            CrossTarget::HostNative,
            "-Os",
            false,
            !cfg!(windows),
        ),
        (
            "cc",
            9,
            false,
            false,
            CrossTarget::HostNative,
            "-O3",
            false,
            !cfg!(windows),
        ),
    ];
    for (prog, opt_level, small, any_san, target, want_opt, want_mllvm, want_pipe) in cases {
        let mut args = Vec::new();
        let opts = BuildOptions {
            target,
            opt_level,
            small,
            ..BuildOptions::default()
        };
        push_opt_and_small_flags(prog, &mut args, &opts, any_san);
        let has = |flag: &str| args.iter().any(|a| a == flag);
        assert_eq!(
            (has(want_opt), has("-mllvm"), has("-pipe")),
            (true, want_mllvm, want_pipe),
            "{prog} O{opt_level} small={small} san={any_san}: {args:?}"
        );
    }
}
