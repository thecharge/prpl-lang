//! Statically linked vendored MIT Z3 prover, optional external `z3`/`cvc5`
//! adapter, and ≤20-word plain-English counterexample printer (`Task 7.2`, `S-VER-5`).

use crate::smtlib::{SmtObligation, SmtSort, SmtVarInfo, lower_pir_proofs, lower_program_proofs};
use prpl_pir::PirModule;
use prpl_syntax::ast::Program;
use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::process::{Command, Stdio};
use z3::ast::{BV, Bool, Float};
use z3::{Model, SatResult, Solver};

/// Solver backend used to discharge a `prove` block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SolverKind {
    /// Statically linked vendored MIT Z3 (default; zero host Python or `z3` binary).
    VendoredZ3,
    /// External `z3` binary (`z3 -in -smt2`).
    Z3,
    /// Optional external BSD `cvc5` binary (`cvc5 --lang smt2`).
    Cvc5,
}

/// Outcome of verifying one `prove "..." { ... }` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProveOutcome {
    /// Proof display name.
    pub name: String,
    /// True if all obligations were mathematically proved (UNSAT negation).
    pub proved: bool,
    /// Number of user assertions verified.
    pub obligations: usize,
    /// Solver that produced the verdict.
    pub solver: SolverKind,
    /// Optional plain-English counterexample summary (≤20 words, `S-VER-5`).
    pub counterexample: Option<String>,
    /// Generated SMT-LIB2 script.
    pub smt2: String,
}

enum Z3Check {
    Unsat,
    Sat(Vec<(String, String)>),
    Unknown,
}

/// Verify all `prove` blocks in a lowered `PirModule` using vendored MIT Z3.
pub fn prove_pir_module(pir: &PirModule) -> Vec<ProveOutcome> {
    lower_pir_proofs(pir)
        .iter()
        .map(prove_obligation_with_z3)
        .collect()
}

/// Verify all `prove` blocks in an AST `Program` via PIR + vendored MIT Z3.
pub fn prove_program(program: &Program) -> Vec<ProveOutcome> {
    lower_program_proofs(program)
        .iter()
        .map(prove_obligation_with_z3)
        .collect()
}

/// Discharge one lowered `SmtObligation` using statically linked vendored Z3.
pub fn prove_obligation_with_z3(ob: &SmtObligation) -> ProveOutcome {
    if let Some(ovf_smt) = &ob.overflow_check_smt2 {
        match run_z3_body(ovf_smt, &ob.vars) {
            Ok(Z3Check::Unsat) => {}
            Ok(Z3Check::Sat(bindings)) => {
                let refs: Vec<(&str, String)> = bindings
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.clone()))
                    .collect();
                let cx = format_counterexample("whole-number overflow (F002)", &refs);
                return failed_outcome(ob, SolverKind::VendoredZ3, cx);
            }
            Ok(Z3Check::Unknown) => {
                let cx = format_counterexample("overflow check inconclusive", &[]);
                return failed_outcome(ob, SolverKind::VendoredZ3, cx);
            }
            Err(err) => {
                let cx = format_counterexample(&err, &[]);
                return failed_outcome(ob, SolverKind::VendoredZ3, cx);
            }
        }
    }

    match run_z3_body(&ob.assertion_check_smt2, &ob.vars) {
        Ok(Z3Check::Unsat) => ProveOutcome {
            name: ob.name.clone(),
            proved: true,
            obligations: ob.obligation_count,
            solver: SolverKind::VendoredZ3,
            counterexample: None,
            smt2: ob.smt2.clone(),
        },
        Ok(Z3Check::Sat(bindings)) => {
            let refs: Vec<(&str, String)> = bindings
                .iter()
                .map(|(k, v)| (k.as_str(), v.clone()))
                .collect();
            let cx = format_counterexample("assertion failed", &refs);
            failed_outcome(ob, SolverKind::VendoredZ3, cx)
        }
        Ok(Z3Check::Unknown) => {
            let cx = format_counterexample("solver returned unknown", &[]);
            failed_outcome(ob, SolverKind::VendoredZ3, cx)
        }
        Err(err) => {
            let cx = format_counterexample(&err, &[]);
            failed_outcome(ob, SolverKind::VendoredZ3, cx)
        }
    }
}

/// Discharge one lowered `SmtObligation` using optional external BSD `cvc5`.
pub fn prove_obligation_with_cvc5(ob: &SmtObligation) -> Result<ProveOutcome, String> {
    let logic = if ob.uses_float { "QF_BVFP" } else { "QF_BV" };
    if let Some(ovf_smt) = &ob.overflow_check_smt2 {
        let script = format!("(set-logic {logic})\n{ovf_smt}(check-sat)\n");
        let out = run_external_smt2(SolverKind::Cvc5, &script)?;
        let verdict = out.lines().next().unwrap_or("").trim();
        if verdict == "sat" {
            let cx = format_counterexample("whole-number overflow (F002)", &[]);
            return Ok(failed_outcome(ob, SolverKind::Cvc5, cx));
        }
        if verdict != "unsat" {
            let cx = format_counterexample("cvc5 overflow check inconclusive", &[]);
            return Ok(failed_outcome(ob, SolverKind::Cvc5, cx));
        }
    }
    let script = format!(
        "(set-logic {logic})\n{}(check-sat)\n",
        ob.assertion_check_smt2
    );
    let out = run_external_smt2(SolverKind::Cvc5, &script)?;
    let verdict = out.lines().next().unwrap_or("").trim();
    if verdict == "unsat" {
        Ok(ProveOutcome {
            name: ob.name.clone(),
            proved: true,
            obligations: ob.obligation_count,
            solver: SolverKind::Cvc5,
            counterexample: None,
            smt2: ob.smt2.clone(),
        })
    } else if verdict == "sat" {
        let cx = format_counterexample("assertion failed", &[]);
        Ok(failed_outcome(ob, SolverKind::Cvc5, cx))
    } else {
        let cx = format_counterexample("cvc5 returned unknown", &[]);
        Ok(failed_outcome(ob, SolverKind::Cvc5, cx))
    }
}

/// Format a plain-English counterexample sentence guaranteed to be ≤20 words (`S-VER-5`).
pub fn format_counterexample(reason: &str, bindings: &[(&str, String)]) -> String {
    if bindings.is_empty() {
        return trim_to_20_words(&format!("Counterexample: {reason}."));
    }
    let prefix = format!("Counterexample: {reason} fails with");
    let prefix_words = prefix.split_whitespace().count();
    let mut chosen = Vec::new();
    let mut words = prefix_words;
    for (k, v) in bindings.iter().take(4) {
        let piece = format!("{k} = {v}");
        let piece_words = piece.split_whitespace().count();
        if words + piece_words > 20 {
            break;
        }
        chosen.push(piece);
        words += piece_words;
    }
    if chosen.is_empty() {
        trim_to_20_words(&format!("Counterexample: {reason}."))
    } else {
        format!("{prefix} {}.", chosen.join(", "))
    }
}

/// Run an external SMT-LIB2 solver (`z3` or `cvc5`) if present on `PATH`.
pub fn run_external_smt2(kind: SolverKind, smt2: &str) -> Result<String, String> {
    let (cmd, args): (&str, &[&str]) = match kind {
        SolverKind::Z3 => ("z3", &["-in", "-smt2"]),
        SolverKind::Cvc5 => ("cvc5", &["--lang", "smt2", "--produce-models"]),
        SolverKind::VendoredZ3 => return Err("use prove_obligation_with_z3 directly".to_owned()),
    };
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{cmd} unavailable: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(smt2.as_bytes());
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("{cmd} wait failed: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn failed_outcome(ob: &SmtObligation, solver: SolverKind, cx: String) -> ProveOutcome {
    ProveOutcome {
        name: ob.name.clone(),
        proved: false,
        obligations: ob.obligation_count,
        solver,
        counterexample: Some(cx),
        smt2: ob.smt2.clone(),
    }
}

fn run_z3_body(smt_body: &str, vars: &[SmtVarInfo]) -> Result<Z3Check, String> {
    let solver = Solver::new();
    solver
        .load_smtlib2(smt_body)
        .map_err(|e| format!("smt2 parse failed: {e}"))?;
    match solver.check() {
        SatResult::Unsat => Ok(Z3Check::Unsat),
        SatResult::Unknown => Ok(Z3Check::Unknown),
        SatResult::Sat => {
            let bindings = solver
                .get_model()
                .map_or_else(Vec::new, |m| extract_model_bindings(&m, vars));
            Ok(Z3Check::Sat(bindings))
        }
    }
}

fn extract_model_bindings(model: &Model, vars: &[SmtVarInfo]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for v in vars {
        let rendered = match v.sort {
            SmtSort::Bv64 { signed } => {
                let ast = BV::new_const(v.smt_name.as_str(), 64);
                model.eval(&ast, true).and_then(|ev| ev.as_u64()).map(|u| {
                    if signed {
                        u.cast_signed().to_string()
                    } else {
                        u.to_string()
                    }
                })
            }
            SmtSort::Bool => {
                let ast = Bool::new_const(v.smt_name.as_str());
                model
                    .eval(&ast, true)
                    .and_then(|ev| ev.as_bool())
                    .map(|b| if b { "true" } else { "false" }.to_owned())
            }
            SmtSort::Float64 => {
                let ast = Float::new_const_double(v.smt_name.as_str());
                model
                    .eval(&ast, true)
                    .map(|ev| format_smt_float(&ev.to_string()))
            }
        };
        if let Some(val) = rendered {
            out.push((v.display_name.clone(), val));
        }
    }
    out
}

fn format_smt_float(raw: &str) -> String {
    let s = raw.trim();
    if s.contains("NaN") {
        return "NaN".to_owned();
    }
    if s.contains("+oo") {
        return "+inf".to_owned();
    }
    if s.contains("-oo") {
        return "-inf".to_owned();
    }
    if s.contains("+zero") {
        return "0.0".to_owned();
    }
    if s.contains("-zero") {
        return "-0.0".to_owned();
    }
    if let Some(inner) = s.strip_prefix("(fp ").and_then(|t| t.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split_whitespace().collect();
        if parts.len() == 3
            && let (Some(sign), Some(exp), Some(sig)) = (
                parse_smt_bits(parts[0]),
                parse_smt_bits(parts[1]),
                parse_smt_bits(parts[2]),
            )
        {
            let bits = ((sign & 1) << 63) | ((exp & 0x7ff) << 52) | (sig & 0x000f_ffff_ffff_ffff);
            let f = f64::from_bits(bits);
            return format!("{f:?}");
        }
    }
    s.to_owned()
}

fn parse_smt_bits(tok: &str) -> Option<u64> {
    if let Some(bin) = tok.strip_prefix("#b") {
        u64::from_str_radix(bin, 2).ok()
    } else if let Some(hex) = tok.strip_prefix("#x") {
        u64::from_str_radix(hex, 16).ok()
    } else {
        None
    }
}

fn trim_to_20_words(msg: &str) -> String {
    let words: Vec<&str> = msg.split_whitespace().collect();
    if words.len() <= 20 {
        msg.to_owned()
    } else {
        format!("{}.", words[..19].join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smt_float_and_bits_decoders_handle_all_ieee754_forms() {
        assert_eq!(format_smt_float("(_ NaN 11 53)"), "NaN");
        assert_eq!(format_smt_float("(_ +oo 11 53)"), "+inf");
        assert_eq!(format_smt_float("(_ -oo 11 53)"), "-inf");
        assert_eq!(format_smt_float("(_ +zero 11 53)"), "0.0");
        assert_eq!(format_smt_float("(_ -zero 11 53)"), "-0.0");
        assert_eq!(
            format_smt_float("(fp #b1 #b10000000000 #x4000000000000)"),
            "-2.5"
        );
        assert_eq!(
            format_smt_float("(fp #b0 #b01111111111 #x8000000000000)"),
            "1.5"
        );
        assert_eq!(format_smt_float("custom_tok"), "custom_tok");
        assert_eq!(parse_smt_bits("#b1010"), Some(10));
        assert_eq!(parse_smt_bits("#x00ff"), Some(255));
        assert_eq!(parse_smt_bits("nope"), None);
    }

    #[test]
    fn counterexample_formatter_enforces_exact_20_word_limit() {
        let bindings = vec![
            ("a", "1".to_owned()),
            ("b", "2".to_owned()),
            ("c", "3".to_owned()),
            ("d", "4".to_owned()),
        ];
        // Prefix has 6 words ("Counterexample: r1 r2 r3 fails with"), 4 bindings = 12 words => 18 <= 20.
        let fit = format_counterexample("r1 r2 r3", &bindings);
        assert_eq!(fit.split_whitespace().count(), 18);
        assert!(fit.contains("d = 4"));

        // Prefix has 14 words; only 2 bindings (6 words) fit -> exactly 20 words!
        let exact = format_counterexample(
            "one two three four five six seven eight nine ten eleven",
            &bindings,
        );
        assert_eq!(exact.split_whitespace().count(), 20);
        assert!(exact.contains("b = 2"));
        assert!(!exact.contains("c = 3"));

        // Prefix has 18 words; 0 bindings fit -> falls back to trimmed reason.
        let fallback = format_counterexample("w ".repeat(18).trim(), &bindings);
        assert!(fallback.split_whitespace().count() <= 20);
        assert!(fallback.starts_with("Counterexample: "));
        assert!(fallback.ends_with('.'));

        assert_eq!(trim_to_20_words("short msg"), "short msg");
        let long = trim_to_20_words(&"word ".repeat(25));
        assert_eq!(long.split_whitespace().count(), 19);
        assert!(long.ends_with('.'));
    }

    #[test]
    fn external_smt2_rejects_vendored_kind() {
        let err = run_external_smt2(SolverKind::VendoredZ3, "(check-sat)").unwrap_err();
        assert!(err.contains("prove_obligation_with_z3"));
    }
}
