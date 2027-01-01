//! Mutation-killing tests for `compliance::security` (crypto profiles & `os.run` taint).

use prpl_check::check_compliance_and_security;
use prpl_diag::Severity;
use prpl_pkg::ComplianceConfig;
use prpl_syntax::ast::{Block, Expr, FnDecl, Item, Pattern, Program, Stmt, StrPart};

fn ident(name: &str) -> Expr {
    Expr::Ident {
        mut_arg: false,
        span: None,
        name: name.to_owned(),
        line: 1,
    }
}

fn str_lit(s: &str) -> Expr {
    Expr::Str {
        parts: vec![StrPart::Literal(s.to_owned())],
        multiline: false,
        line: 1,
    }
}

fn field(obj: &str, name: &str) -> Expr {
    Expr::Field {
        value: Box::new(ident(obj)),
        field: name.to_owned(),
        span: None,
        line: 1,
    }
}

fn call_expr(callee: Expr, args: Vec<(bool, Expr)>) -> Expr {
    Expr::Call {
        callee: Box::new(callee),
        args,
        line: 1,
    }
}

fn list_expr(items: Vec<(bool, Expr)>) -> Expr {
    Expr::List { items, line: 1 }
}

fn main_prog(stmts: Vec<Stmt>) -> Program {
    Program {
        items: vec![Item::FnDecl(FnDecl {
            doc: vec![],
            decorators: vec![],
            name: "main".to_owned(),
            tparams: vec![],
            params: vec![],
            ret: None,
            body: Block {
                stmts,
                line: 1,
                end_line: 10,
            },
            line: 1,
            end_line: 10,
        })],
    }
}

fn write_manifest(dir: &std::path::Path, crypto_profile: &str) {
    let mut pkg = toml::map::Map::new();
    pkg.insert("name".to_owned(), toml::Value::String("sec_mut".to_owned()));
    pkg.insert(
        "version".to_owned(),
        toml::Value::String("0.1.0".to_owned()),
    );
    let mut sec = toml::map::Map::new();
    sec.insert(
        "crypto_profile".to_owned(),
        toml::Value::String(crypto_profile.to_owned()),
    );
    let mut root = toml::map::Map::new();
    root.insert("package".to_owned(), toml::Value::Table(pkg));
    root.insert("security".to_owned(), toml::Value::Table(sec));
    let rendered = toml::to_string(&toml::Value::Table(root)).expect("serialize manifest");
    std::fs::write(dir.join(prpl_constants::MANIFEST_FILE), rendered).expect("write manifest");
}

fn run_with_profile(
    profile: &str,
    subdir_depth: usize,
    stmts: Vec<Stmt>,
) -> Vec<prpl_diag::Diagnostic> {
    let dir = tempfile::tempdir().expect("tempdir");
    write_manifest(dir.path(), profile);
    let mut target = dir.path().to_path_buf();
    for i in 0..subdir_depth {
        target = target.join(format!("d{i}"));
    }
    std::fs::create_dir_all(&target).expect("mkdirs");
    let entry = target.join("main.prpl");
    let label = entry.to_string_lossy().to_string();
    let (_, diags) =
        check_compliance_and_security(&main_prog(stmts), &ComplianceConfig::default(), &label);
    diags
}

fn run_taint_os(call: Expr) -> Vec<prpl_diag::Diagnostic> {
    let stmts = vec![
        Stmt::Let {
            decorators: vec![],
            is_mut: false,
            pat: Pattern::Ident("t".to_owned()),
            ty: None,
            value: call_expr(ident("read"), vec![(false, str_lit("in.txt"))]),
            line: 2,
        },
        Stmt::Expr {
            expr: call,
            line: 3,
        },
    ];
    let (_, diags) = check_compliance_and_security(
        &main_prog(stmts),
        &ComplianceConfig::for_level(2),
        "taint_os.prpl",
    );
    diags
}

fn has_taint_diag(diags: &[prpl_diag::Diagnostic]) -> bool {
    diags
        .iter()
        .any(|d| d.code == prpl_diag::code::E016 || d.code == prpl_diag::code::W004)
}

#[test]
fn crypto_profile_resolution_boundaries() {
    // Empty path has no parent(): kills L69 `.parent()?` -> `.unwrap()`.
    let (_, diags) =
        check_compliance_and_security(&main_prog(vec![]), &ComplianceConfig::default(), "");
    assert!(diags.is_empty());

    // Manifest in parent directory (depth 1): kills L71 (`is_file()` -> `true`) and L82 (`cur = cur.parent()?`).
    let dsa = Stmt::Expr {
        expr: call_expr(field("crypto", "dsa_sign"), vec![]),
        line: 2,
    };
    let diags_d1 = run_with_profile("pqc-cnsa2", 1, vec![dsa.clone()]);
    assert!(
        diags_d1.iter().any(|d| d.code == prpl_diag::code::E036),
        "expected E036 from parent pkg.toml: {diags_d1:?}"
    );

    // Manifest 8 levels above entry dir exceeds `0..8` loop: kills L70 `0..8` -> `0..=8`.
    let diags_d8 = run_with_profile("pqc-cnsa2", 8, vec![dsa.clone()]);
    assert!(
        diags_d8.is_empty(),
        "depth 8 should not find pkg.toml: {diags_d8:?}"
    );

    // Non-PQC profile must not activate crypto checks: kills L76 `matches!` -> `true`.
    let diags_classical = run_with_profile("classical", 0, vec![dsa]);
    assert!(
        diags_classical.is_empty(),
        "classical profile must not emit E036: {diags_classical:?}"
    );
}

#[test]
fn crypto_profile_allowlist_and_classical_classification() {
    // Allowlisted PQC primitives must bypass classical/banned arg checks (kills L106-111).
    let allowlist_stmts = vec![
        Stmt::Expr {
            expr: call_expr(
                field("pqc", "mlkem1024_keygen"),
                vec![(false, str_lit("dsa"))],
            ),
            line: 2,
        },
        Stmt::Expr {
            expr: call_expr(field("pqc", "mldsa87_sign"), vec![(false, str_lit("dsa"))]),
            line: 3,
        },
        Stmt::Expr {
            expr: call_expr(
                field("pqc", "slh_dsa_256f_sign"),
                vec![(false, str_lit("dsa"))],
            ),
            line: 4,
        },
        Stmt::Expr {
            expr: call_expr(
                field("pqc", "lms_sha256_192_verify"),
                vec![(false, str_lit("dsa"))],
            ),
            line: 5,
        },
        Stmt::Expr {
            expr: call_expr(
                field("pqc", "p384_mlkem1024_keygen"),
                vec![(false, str_lit("p-256"))],
            ),
            line: 6,
        },
        // Benign non-PQC call must pass (kills L192/L199/L206/L207/L208 -> `true`).
        Stmt::Expr {
            expr: call_expr(field("crypto", "sha256"), vec![(false, str_lit("hello"))]),
            line: 7,
        },
    ];
    let ok_diags = run_with_profile("pqc-cnsa2", 0, allowlist_stmts);
    assert!(ok_diags.is_empty(), "allowlist/benign failed: {ok_diags:?}");

    // Banned call name (`dsa_sign`), `p256_keygen`, `secp256r1_sign`, and multi-arg `p-256`:
    // Kills L173/L174, L206 (`false`), L207 (`false`/`&&`), L208 (`any`->`all`).
    let bad_stmts = vec![
        Stmt::Expr {
            expr: call_expr(field("crypto", "dsa_sign"), vec![]),
            line: 2,
        },
        Stmt::Expr {
            expr: call_expr(field("crypto", "p256_keygen"), vec![]),
            line: 3,
        },
        Stmt::Expr {
            expr: call_expr(field("crypto", "secp256r1_sign"), vec![]),
            line: 4,
        },
        Stmt::Expr {
            expr: call_expr(
                field("crypto", "sign"),
                vec![(false, str_lit("msg")), (false, str_lit("p-256"))],
            ),
            line: 5,
        },
    ];
    let bad_diags = run_with_profile("pqc-cnsa2", 0, bad_stmts);
    let e036: Vec<_> = bad_diags
        .iter()
        .filter(|d| d.severity == Severity::Error && d.code == prpl_diag::code::E036)
        .collect();
    assert_eq!(e036.len(), 4, "expected 4 E036 errors: {bad_diags:?}");
}

#[test]
fn os_run_shell_interpreters_and_safe_flags() {
    let run_list = |cmd: &str, args: Vec<Expr>| {
        run_taint_os(call_expr(
            field("os", "run"),
            vec![
                (false, str_lit(cmd)),
                (
                    false,
                    list_expr(args.into_iter().map(|e| (false, e)).collect()),
                ),
            ],
        ))
    };

    // Versioned python interpreters with `-c` must be flagged (kills L452/L453 `starts_with` -> `ends_with`).
    assert!(has_taint_diag(&run_list(
        "python2.7",
        vec![str_lit("-c"), ident("t")]
    )));
    assert!(has_taint_diag(&run_list(
        "python3.11",
        vec![str_lit("-c"), ident("t")]
    )));
    assert!(has_taint_diag(&run_list(
        "bash",
        vec![str_lit("-c"), ident("t")]
    )));

    // Non-shell binary with `-c` is safe (kills L457 `true`, L554 `true`).
    assert!(!has_taint_diag(&run_list(
        "ls",
        vec![str_lit("-c"), ident("t")]
    )));

    // Safe (non-exec-flag) invocations for each interpreter family (kills L478-L502, L564).
    assert!(!has_taint_diag(&run_list(
        "cmd",
        vec![str_lit("dir"), ident("t")]
    )));
    assert!(!has_taint_diag(&run_list(
        "pwsh",
        vec![str_lit("-File"), ident("t")]
    )));
    assert!(!has_taint_diag(&run_list(
        "node",
        vec![str_lit("app.js"), ident("t")]
    )));
    assert!(!has_taint_diag(&run_list(
        "perl",
        vec![str_lit("a.pl"), ident("t")]
    )));
    assert!(!has_taint_diag(&run_list(
        "php",
        vec![str_lit("a.php"), ident("t")]
    )));
    assert!(!has_taint_diag(&run_list(
        "python3",
        vec![str_lit("a.py"), ident("t")]
    )));
    // `-lc` is NOT a python exec flag (kills L488 `is_python_interpreter` -> `false`).
    assert!(!has_taint_diag(&run_list(
        "python3",
        vec![str_lit("-lc"), ident("t")]
    )));
    assert!(!has_taint_diag(&run_list(
        "bash",
        vec![str_lit("a.sh"), ident("t")]
    )));
}

#[test]
fn os_run_env_wrapper_piped_and_multi_arg_cases() {
    // `os.run("env", ["bash", ...t])` with spread after shell name => tainted (kills L510).
    let env_spread = call_expr(
        field("os", "run"),
        vec![
            (false, str_lit("env")),
            (
                false,
                list_expr(vec![(false, str_lit("bash")), (true, ident("t"))]),
            ),
        ],
    );
    assert!(has_taint_diag(&run_taint_os(env_spread)));

    // `os.run("env", ["bash", "script.sh", t])` => safe (kills L517).
    let env_safe_shell = call_expr(
        field("os", "run"),
        vec![
            (false, str_lit("env")),
            (
                false,
                list_expr(vec![
                    (false, str_lit("bash")),
                    (false, str_lit("script.sh")),
                    (false, ident("t")),
                ]),
            ),
        ],
    );
    assert!(!has_taint_diag(&run_taint_os(env_safe_shell)));

    // `os.run("env", ["echo", "-c", t])` => safe (kills L522).
    let env_non_shell = call_expr(
        field("os", "run"),
        vec![
            (false, str_lit("env")),
            (
                false,
                list_expr(vec![
                    (false, str_lit("echo")),
                    (false, str_lit("-c")),
                    (false, ident("t")),
                ]),
            ),
        ],
    );
    assert!(!has_taint_diag(&run_taint_os(env_non_shell)));

    // Piped call `"ok" |> os.run("ls", t)`: `masks.len() != args.len()` => tainted (kills L539).
    let piped = Expr::Pipe {
        left: Box::new(str_lit("ok")),
        right: Box::new(call_expr(
            field("os", "run"),
            vec![(false, str_lit("ls")), (false, ident("t"))],
        )),
        line: 3,
    };
    assert!(has_taint_diag(&run_taint_os(piped)));

    // 3-arg `os.run("bash", "script.sh", t)`: non-list 2nd arg with args.len() == 3 => safe (kills L559).
    let three_arg = call_expr(
        field("os", "run"),
        vec![
            (false, str_lit("bash")),
            (false, str_lit("script.sh")),
            (false, ident("t")),
        ],
    );
    assert!(!has_taint_diag(&run_taint_os(three_arg)));
}
