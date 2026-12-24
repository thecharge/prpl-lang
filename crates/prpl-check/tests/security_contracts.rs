//! Check the diagnostic boundary for each policy in isolation.
use prpl_check::compliance::check_compliance_with_policy;
use prpl_pkg::ComplianceConfig;

fn codes(source: &str, level: u8) -> Vec<String> {
    let parsed = prpl_syntax::parse(source, "policy.prpl");
    assert!(parsed.diags.is_empty(), "{source} {:?}", parsed.diags);
    let config = ComplianceConfig {
        max_params: 1,
        ..ComplianceConfig::default()
    };
    check_compliance_with_policy(&parsed.program, &config, level, "policy.prpl")
        .1
        .into_iter()
        .map(|d| d.code)
        .collect()
}

#[test]
fn external_functions_mutation_and_limits_have_independent_controls() {
    let external = "extern fn checksum(seed: u32): u32";
    assert_eq!(codes(external, 3), ["E015"]);
    assert!(
        codes(
            &format!("@allow_unsafe(`call the audited checksum function`)\n{external}"),
            3
        )
        .is_empty()
    );
    assert_eq!(codes("let mut x = 1", 3), ["E018"]);
    assert!(codes("let mut x = 1", 2).is_empty());
    assert!(codes("fn one(x: int): int { return x }", 3).is_empty());
    assert_eq!(
        codes("fn two(x: int, y: int): int { return x + y }", 3),
        ["E017"]
    );
}

#[test]
fn gpu_dispatch_requires_a_pure_annotated_kernel() {
    let kernel = "fn identity(x: int): int { return x }\nprint(gpu.run(identity, 1))";
    assert_eq!(codes(kernel, 2), ["E022"]);
    assert!(codes(&format!("@gpu\n{kernel}"), 2).is_empty());
    assert_eq!(codes("@gpu\nfn wait() { sleep(1) }", 2), ["E022"]);
    assert!(codes("@gpu\nfn magnitude(x: int): int { return abs(x) }", 2).is_empty());
}

#[test]
fn taint_survives_nested_reads_indices_and_partial_writes() {
    for source in [
        r"let mut xs = [`a`]
xs[0] = read(`x`)
db.query(xs[0])",
        r"let xs = [`a`]
db.query(xs[read(`x`)])",
        r"let xs = [read(`x`)]
db.query(xs[0])",
    ] {
        assert_eq!(codes(source, 2), ["E016"], "{source}");
    }
    assert!(codes("let xs = [`a`]\ndb.query(xs[0])", 2).is_empty());
}

#[test]
fn decoded_credentials_are_rejected_after_literal_concatenation() {
    let source = format!(r"print(`s` + `k-{}`)", "a".repeat(20));
    assert_eq!(codes(&source, 2), ["E035"]);
}

#[test]
fn file_content_is_not_a_path_but_atomic_sources_are() {
    for source in [
        r"write(read(`path`), `text`, `atomic`)",
        r"write(`copy`, [read(`path`)], `atomic_lines`)",
        r"write(`copy`, [read(`path`)], env(`MODE`))",
    ] {
        assert_eq!(codes(source, 2), ["E016"], "{source}");
    }
    assert!(codes(r"write(`copy`, read(`data`), `atomic`)", 2).is_empty());
}

#[test]
fn static_rules_still_cover_dead_code() {
    for source in [
        "fn f() { return\n    crypto.md5(`x`)\n}",
        "for i in 0..0 { crypto.md5(`x`) }",
        "for false { `x` |> crypto.md5 }",
    ] {
        assert_eq!(codes(source, 2), ["E036"], "{source}");
    }
    assert_eq!(
        codes("for false { let password = `placeholder-value` }", 2),
        ["E035"]
    );
}
