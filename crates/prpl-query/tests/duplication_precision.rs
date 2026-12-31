//! Precision and recall regression tests for `analyze_duplication` (`Q006`).

use prpl_query::quality_metrics::analyze_duplication;
use std::path::PathBuf;

fn titan_cli_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/titan_cli")
}

#[test]
fn titan_cli_checkpoints_has_zero_false_positive_clones() {
    let path = titan_cli_dir().join("checkpoints.prpl");
    let src = std::fs::read_to_string(&path).expect("read checkpoints.prpl");
    let report = analyze_duplication(&[("checkpoints.prpl".to_owned(), src)], 4);
    assert!(
        report.clones.is_empty(),
        "expected no false-positive clones in checkpoints.prpl, got: {:?}",
        report.clones
    );
    assert!(
        report.duplication_pct <= f64::EPSILON,
        "expected 0% duplication, got {:.2}%",
        report.duplication_pct
    );
}

#[test]
fn titan_cli_workspace_has_no_runaway_type3_false_positives() {
    let dir = titan_cli_dir();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("read examples/titan_cli") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) == Some("prpl") {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_owned();
            let src = std::fs::read_to_string(&path).expect("read .prpl file");
            files.push((name, src));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let report = analyze_duplication(&files, 4);
    assert!(
        report.duplication_pct < 10.0,
        "expected <10% duplication across examples/titan_cli, got {:.2}% ({} clones: {:?})",
        report.duplication_pct,
        report.clones.len(),
        report.clones
    );
}

#[test]
fn detects_real_type3_near_miss_clone_and_rejects_unrelated_functions() {
    let src = r"
export fn compute_invoice_total(subtotal: int, tax_rate: int, discount: int): int {
    let gross = subtotal * tax_rate
    let tax = gross / 100
    let combined = subtotal + tax
    if combined > 1000 {
        let reduced = combined - discount
        if reduced > 0 {
            return reduced
        }
        return 0
    }
    return combined
}

export fn compute_quote_total(base_amt: int, fee_pct: int, rebate: int): int {
    let raw_fee = base_amt * fee_pct
    let fee = raw_fee / 100
    let total = base_amt + fee
    if total > 1000 {
        let net = total - rebate
        if net > 0 {
            return net + 1
        }
        return 0
    }
    return total
}

export fn format_greeting_banner(name: text, role: text, active: bool): text {
    if !active {
        return `inactive`
    }
    let prefix = `[member]`
    let line = `{prefix} {name} ({role})`
    return line
}
";
    let report = analyze_duplication(&[("billing.prpl".to_owned(), src.to_owned())], 4);
    assert!(
        report.clones.iter().any(|c| {
            c.fn_a == "compute_invoice_total"
                && c.fn_b == "compute_quote_total"
                && c.clone_type == 3
        }),
        "expected Type 3 near-miss clone between compute_invoice_total and compute_quote_total, got: {:?}",
        report.clones
    );
    assert!(
        !report
            .clones
            .iter()
            .any(|c| c.fn_a == "format_greeting_banner" || c.fn_b == "format_greeting_banner"),
        "unrelated format_greeting_banner must not be flagged: {:?}",
        report.clones
    );
}
