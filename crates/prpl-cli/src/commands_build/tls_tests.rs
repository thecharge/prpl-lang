use super::*;

const FIXTURE_VALID: &str = include_str!("../../../../assets/prpl/mut_group_c/valid_fn.prpl");
const STD_HTTP: &str = "std/http";
const STD_NET: &str = "std/net";

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn empty_pir() -> PirModule {
    let prog = prpl_syntax::ast::Program { items: vec![] };
    let checked = prpl_check::check_program(&prog, "empty.prpl");
    prpl_pir::lower_program(&prog, &checked)
}

fn sample_fn_pir() -> PirModule {
    let parsed = prpl_syntax::parse(FIXTURE_VALID, "valid_fn.prpl");
    let checked = prpl_check::check_program(&parsed.program, "valid_fn.prpl");
    prpl_pir::lower_program(&parsed.program, &checked)
}

#[test]
fn fips_validation_and_tls_provider_parsing() {
    assert!(validate_fips_options(&[], TlsProvider::None).is_ok());
    assert_eq!(
        validate_fips_options(&svec(&["--fips"]), TlsProvider::None),
        Err(3)
    );
    assert_eq!(
        validate_fips_options(&svec(&["--fips"]), TlsProvider::StaticMbedTls),
        Err(3)
    );
    assert!(validate_fips_options(&svec(&["--fips"]), TlsProvider::DynamicOpenSsl).is_ok());
    assert!(
        validate_fips_options(
            &svec(&["--fips", "--profile", "pqc-cnsa2"]),
            TlsProvider::DynamicOpenSsl
        )
        .is_ok()
    );
    assert_eq!(
        validate_fips_options(
            &svec(&["--fips", "--profile", "embedded"]),
            TlsProvider::DynamicOpenSsl
        ),
        Err(3)
    );
    assert_eq!(parse_tls_provider(&svec(&["--tls"])), Err(3));
    assert_eq!(parse_tls_provider(&svec(&["--tls", "bogus"])), Err(3));
    assert_eq!(
        parse_tls_provider(&svec(&["--tls", "none"])),
        Ok(TlsProvider::None)
    );
}

#[test]
fn unconditional_tls_finder_methods_strings_and_branches() {
    let finder = UnconditionalTlsFinder {
        http_bindings: vec!["http"],
        net_bindings: vec!["net"],
        has_db: true,
    };
    let sample_ty = sample_fn_pir().functions[0].ret.clone();
    let http_var = PirExpr::Var("http".into(), sample_ty.clone());
    let net_var = PirExpr::Var("net".into(), sample_ty.clone());
    let other_var = PirExpr::Var("other".into(), sample_ty.clone());

    assert!(!finder.is_tls_method(&PirExpr::Int(1), "serve_tls"));
    assert!(finder.is_tls_method(&http_var, "serve_tls"));
    assert!(!finder.is_tls_method(&other_var, "serve_tls"));
    assert!(finder.is_tls_method(&net_var, "tls_connect"));
    assert!(!finder.is_tls_method(&net_var, "connect_tls"));
    assert!(!finder.is_tls_method(&other_var, "tls_connect"));

    assert!(finder.str_requires_tls("https://example.invalid"));
    assert!(finder.str_requires_tls("postgres://h/d?sslmode=require"));
    assert!(finder.str_requires_tls("postgres://h/d?sslmode=verify-ca"));
    assert!(finder.str_requires_tls("postgres://h/d?sslmode=verify-full"));
    assert!(!finder.str_requires_tls("http://plain.invalid"));

    let no_net = UnconditionalTlsFinder {
        http_bindings: vec![],
        net_bindings: vec![],
        has_db: false,
    };
    assert!(!no_net.str_requires_tls("https://example.invalid"));
    assert!(!no_net.str_requires_tls("sslmode=require"));
}

#[test]
fn module_requires_tls_unconditionally_handles_if_format_and_main() {
    let sample_ty = sample_fn_pir().functions[0].ret.clone();
    // Conditional if-branch TLS must NOT count as unconditional.
    let mut cond_mod = empty_pir();
    cond_mod.imports.push((STD_HTTP.into(), "http".into()));
    cond_mod.main_stmts.push(PirStmt::If {
        cond: PirExpr::Bool(false),
        then_body: vec![PirStmt::Expr(PirExpr::Text("https://branch".into()))],
        else_body: vec![],
    });
    assert!(!module_requires_tls_unconditionally(&cond_mod));

    // Format literal in main_stmts counts as unconditional.
    let mut fmt_mod = empty_pir();
    fmt_mod.imports.push((STD_HTTP.into(), "http".into()));
    fmt_mod
        .main_stmts
        .push(PirStmt::Expr(PirExpr::Format(vec![PirPrintPart::Lit(
            "https://fmt".into(),
        )])));
    assert!(module_requires_tls_unconditionally(&fmt_mod));

    // TLS inside fn main() counts as unconditional.
    let mut fn_main_mod = sample_fn_pir();
    fn_main_mod.imports.push((STD_NET.into(), "net".into()));
    fn_main_mod.functions[0].name = "main".into();
    fn_main_mod.functions[0].body = vec![PirStmt::Expr(PirExpr::MethodCall {
        line: 1,
        receiver: Box::new(PirExpr::Var("net".into(), sample_ty.clone())),
        method: "tls_connect".into(),
        args: vec![],
        ret_ty: sample_ty,
    })];
    assert!(module_requires_tls_unconditionally(&fn_main_mod));
}

#[test]
fn select_tls_resolve_build_options_and_receipt() {
    let pir = empty_pir();
    assert_eq!(
        promote_gnu_host(CrossTarget::HostNative, true),
        CrossTarget::HostNative
    );
    assert_eq!(
        promote_gnu_host(CrossTarget::LinuxX86_64, false),
        CrossTarget::LinuxX86_64
    );

    let (tgt_musl, prov_musl, req_musl) =
        select_tls_and_target(&pir, CrossTarget::LinuxX86_64, &[]).expect("musl");
    assert_eq!(tgt_musl, CrossTarget::LinuxX86_64);
    assert_eq!(prov_musl, TlsProvider::None);
    assert!(!req_musl);

    let opt_dbg =
        resolve_build_options(&pir, CrossTarget::HostNative, &svec(&["--debug"])).expect("debug");
    assert_eq!(opt_dbg.opt_level, 0);

    let opt_no = resolve_build_options(&pir, CrossTarget::HostNative, &svec(&["--no-optimize"]))
        .expect("no-opt");
    assert_eq!(opt_no.opt_level, 2);

    let opt_rel = resolve_build_options(&pir, CrossTarget::HostNative, &[]).expect("release");
    assert_eq!(opt_rel.opt_level, 3);

    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("demo_bin");
    let mut no_emit = opt_rel.clone();
    no_emit.emit_capabilities = false;
    ensure_capabilities_receipt(&bin, &no_emit).expect("no emit ok");
    assert!(!capabilities_receipt_path(&bin).exists());

    ensure_capabilities_receipt(&bin, &opt_rel).expect("emit ok");
    assert!(capabilities_receipt_path(&bin).exists());
    ensure_capabilities_receipt(&bin, &opt_rel).expect("idempotent ok");
}
