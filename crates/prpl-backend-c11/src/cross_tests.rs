use super::*;

#[test]
fn inline_threshold_and_fast_linker_flag_matrix() {
    let cases = [
        ("zig", 3, false, false, true),
        ("zig", 2, false, false, false),
        ("zig", 3, true, false, false),
        ("zig", 3, false, true, false),
        ("cc", 3, false, false, false),
    ];
    for (program, opt_level, any_san, small, expect_inline) in cases {
        let opts = BuildOptions {
            opt_level,
            small,
            sanitize: any_san,
            ..BuildOptions::default()
        };
        let mut args = Vec::new();
        push_opt_and_small_flags(program, &mut args, &opts, any_san);
        let has_inline = args.iter().any(|a| a == "-inline-threshold=15");
        assert_eq!(
            has_inline, expect_inline,
            "{program} O{opt_level} san={any_san} small={small}"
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
        assert_eq!(cc_args.len(), 1);
        assert!(cc_args[0].starts_with("-fuse-ld="));
    }
}
