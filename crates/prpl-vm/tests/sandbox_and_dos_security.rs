#![forbid(unsafe_code)]
//! Adversarial security tests for `prpl-vm` sandbox isolation, path traversal, and OOM `DoS` guards.

use prpl_vm::{VmConfig, VmOutcome, run_program};

fn run_vm(source: &str, cfg: &VmConfig) -> VmOutcome {
    let parsed = prpl_syntax::parse(source, "sandbox_sec.prpl");
    assert!(parsed.diags.is_empty(), "{source}\n{:?}", parsed.diags);
    run_program(&parsed.program, cfg)
}

fn sandbox_cfg(base: &std::path::Path) -> VmConfig {
    let mut cfg = VmConfig {
        base_dir: base.to_path_buf(),
        sandbox_fs: true,
        ..VmConfig::default()
    };
    cfg.env_vars
        .insert("ALLOWED_VAR".to_owned(), "sandbox_ok".to_owned());
    cfg
}

#[test]
fn sandbox_fs_blocks_all_host_fs_operations() {
    let dir = tempfile::tempdir().expect("tempdir");
    let secret = dir.path().join("secret.txt");
    std::fs::write(&secret, "top_secret").expect("write secret");
    let cfg = sandbox_cfg(dir.path());

    let blocked_ops = [
        "fs.read(`secret.txt`) or `BLOCKED`",
        "fs.write(`pwn.txt`, `x`) or `BLOCKED`",
        "fs.append(`secret.txt`, `x`) or `BLOCKED`",
        "fs.remove(`secret.txt`) or `BLOCKED`",
        "fs.remove_all(`secret.txt`) or `BLOCKED`",
        "fs.rename(`secret.txt`, `moved.txt`) or `BLOCKED`",
        "fs.copy(`secret.txt`, `copy.txt`) or `BLOCKED`",
        "fs.mkdir(`sub`) or `BLOCKED`",
        "fs.mkdir_all(`a/b`) or `BLOCKED`",
        "fs.read_bytes(`secret.txt`) or `BLOCKED`",
        "fs.write_bytes(`bin.dat`, [1, 2]) or `BLOCKED`",
        "fs.symlink(`secret.txt`, `link.txt`) or `BLOCKED`",
        "fs.chmod(`secret.txt`, 420) or `BLOCKED`",
        "fs.canonicalize(`secret.txt`) or `BLOCKED`",
        "fs.temp_file(`safe`) or `BLOCKED`",
        "fs.seek(`secret.txt`, 0, 4) or `BLOCKED`",
        "fs.list_names(`.`) or `BLOCKED`",
        "fs.list_entries(`.`) or `BLOCKED`",
        "fs.stat_entry(`secret.txt`) or `BLOCKED`",
        "fs.exists(`secret.txt`) or `BLOCKED`",
    ];

    for expr in blocked_ops {
        let src = format!("use `std/fs`\nlet r = {expr}\nprint(r)\n");
        let res = run_vm(&src, &cfg);
        assert_eq!(res.exit_code, 0, "expr={expr} fault={:?}", res.fault);
        assert_eq!(
            res.stdout.trim(),
            "BLOCKED",
            "expected sandbox block for {expr}"
        );
    }
    assert!(secret.exists(), "secret.txt must remain untouched");
    assert_eq!(
        std::fs::read_to_string(&secret).expect("read"),
        "top_secret"
    );
}

#[test]
fn sandbox_fs_blocks_os_exec_chdir_exit_and_host_env_all() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = sandbox_cfg(dir.path());

    for expr in [
        "os.run(`echo`, [`pwn`]) or `BLOCKED`",
        "os.run_opts(`echo`, [`pwn`], {}) or `BLOCKED`",
        "os.chdir(`/`) or `BLOCKED`",
        "os.exit(42) or `BLOCKED`",
        "os.cwd() or `BLOCKED`",
    ] {
        let src = format!("use `std/os`\nlet r = {expr}\nprint(r)\n");
        let res = run_vm(&src, &cfg);
        assert_eq!(res.exit_code, 0, "expr={expr} fault={:?}", res.fault);
        assert_eq!(
            res.stdout.trim(),
            "BLOCKED",
            "expected sandbox block for {expr}"
        );
    }

    let env_src =
        "use `std/os`\nlet e = os.env_all()\nprint(e.ALLOWED_VAR)\nprint(e.PATH or `NONE`)\n";
    let res = run_vm(env_src, &cfg);
    assert_eq!(res.exit_code, 0, "fault={:?}", res.fault);
    assert_eq!(res.stdout, "sandbox_ok\nNONE\n");
}

#[test]
fn temp_file_rejects_path_traversal_prefixes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = VmConfig {
        base_dir: dir.path().to_path_buf(),
        ..VmConfig::default()
    };
    for bad in ["../escape", "/etc/evil", "sub/dir", r"win\\escape", ".."] {
        let src = format!("use `std/fs`\nlet r = fs.temp_file(`{bad}`) or `REJECTED`\nprint(r)\n");
        let res = run_vm(&src, &cfg);
        assert_eq!(res.exit_code, 0, "prefix={bad} fault={:?}", res.fault);
        assert_eq!(
            res.stdout.trim(),
            "REJECTED",
            "expected rejection for {bad}"
        );
    }
}

#[test]
fn huge_seek_and_stdin_read_bytes_fail_without_oom() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("tiny.txt"), "abc").expect("write tiny");
    let cfg = VmConfig {
        base_dir: dir.path().to_path_buf(),
        stdin_lines: Some(vec!["hello".to_owned()]),
        ..VmConfig::default()
    };

    let seek_src =
        "use `std/fs`\nlet r = fs.seek(`tiny.txt`, 0, 100000000000) or `CAPPED`\nprint(r)\n";
    let seek_res = run_vm(seek_src, &cfg);
    assert_eq!(seek_res.exit_code, 0, "fault={:?}", seek_res.fault);
    assert_eq!(seek_res.stdout.trim(), "CAPPED");

    let stdin_src =
        "use `std/os`\nlet r = os.stdin_read_bytes(100000000000) or `CAPPED`\nprint(r)\n";
    let stdin_res = run_vm(stdin_src, &cfg);
    assert_eq!(stdin_res.exit_code, 0, "fault={:?}", stdin_res.fault);
    assert_eq!(stdin_res.stdout.trim(), "CAPPED");
}
