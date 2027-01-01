//! Statically linked vendored MIT Z3 prover, optional external `z3`/`cvc5`
//! adapter, and ≤20-word plain-English counterexample printer (`Task 7.2`, `S-VER-5`).

use crate::smtlib::{SmtObligation, SmtSort, SmtVarInfo, lower_pir_proofs};
use prpl_pir::PirModule;
use prpl_syntax::ast::Program;
use serde::{Deserialize, Serialize};
use std::io::{Read as _, Write as _};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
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

/// A solver result distinguishes evidence about a prefix from a complete proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProofStatus {
    /// All obligations hold on reachable paths and all loops finish within the bound.
    Proved,
    /// A concrete failure was reached.
    Counterexample,
    /// More iterations are possible after the checked prefix.
    Bounded,
    /// There is no input in the given domain.
    Unreachable,
    /// No user assertion can be checked.
    Empty,
    /// An unsupported expression or an inconclusive solver response.
    Unknown,
}

/// Outcome of verifying one `prove "..." { ... }` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProveOutcome {
    /// Authoritative status, including incomplete checks.
    pub status: ProofStatus,
    /// One-based source location for reporting the result.
    pub line: usize,
    /// Proof display name.
    pub name: String,
    /// True if all obligations were mathematically proved (UNSAT negation).
    pub proved: bool,
    /// Number of user assertions verified.
    pub obligations: usize,
    /// Solver that produced the verdict.
    pub solver: SolverKind,
    /// A counterexample on failure, or the reason the proof is inconclusive.
    pub counterexample: Option<String>,
    /// Generated SMT-LIB2 script.
    pub smt2: String,
}

enum Verdict {
    Unsat,
    Sat(Vec<(String, String)>),
    Unknown,
}

/// Verify all `prove` blocks in a lowered `PirModule` using vendored MIT Z3.
pub fn prove_pir_module(pir: &PirModule) -> Vec<ProveOutcome> {
    let mut results: Vec<_> = lower_pir_proofs(pir)
        .iter()
        .map(prove_obligation_with_z3)
        .collect();
    for function in &pir.functions {
        for (index, verdict) in crate::verify_fn_contracts(function).into_iter().enumerate() {
            let (status, counterexample) = match verdict {
                crate::ValidationResult::Proven => (ProofStatus::Proved, None),
                crate::ValidationResult::Counterexample(values) => {
                    (ProofStatus::Counterexample, Some(format!("{values:?}")))
                }
                crate::ValidationResult::Unsupported(reason) => {
                    (ProofStatus::Unknown, Some(reason))
                }
            };
            results.push(ProveOutcome {
                name: format!("@verify {} #{}", function.name, index + 1),
                status,
                line: 0,
                obligations: 1,
                solver: SolverKind::VendoredZ3,
                proved: status == ProofStatus::Proved,
                counterexample,
                smt2: String::new(),
            });
        }
    }
    results
}

/// Verify all proof blocks and function contracts via PIR and vendored Z3.
pub fn prove_program(program: &Program) -> Vec<ProveOutcome> {
    let checked = prpl_check::check_program(program, "<prove>");
    prove_pir_module(&prpl_pir::lower_program(program, &checked))
}

static SMT_CACHE: OnceLock<Mutex<prpl_query::QueryDb>> = OnceLock::new();

/// Discharge each reachable fault and the assertion with vendored Z3 (with red-green `prpl-query` caching).
pub fn prove_obligation_with_z3(ob: &SmtObligation) -> ProveOutcome {
    let setting = std::env::var(prpl_constants::env::NO_CACHE).ok();
    prove_z3_cached(ob, setting.as_deref(), &SMT_CACHE, |body| {
        run_z3_body(body, &ob.vars)
    })
}

fn prove_z3_cached(
    ob: &SmtObligation,
    setting: Option<&str>,
    cache: &OnceLock<Mutex<prpl_query::QueryDb>>,
    check: impl Fn(&str) -> Result<Verdict, String>,
) -> ProveOutcome {
    let no_cache = setting == Some("1");
    let solve = || {
        discharge(ob, SolverKind::VendoredZ3, &check).unwrap_or_else(|error| {
            outcome(
                ob,
                SolverKind::VendoredZ3,
                ProofStatus::Unknown,
                Some(error),
            )
        })
    };
    if no_cache || ob.smt2.is_empty() {
        return solve();
    }
    // The standalone query omits model display names and individual discharge queries.
    // Bind both the proof and its diagnostics to the complete lowered obligation.
    let Ok(input) = serde_json::to_vec(ob) else {
        return solve();
    };
    let key = prpl_query::QueryDb::digest_bytes(&input);
    let db_lock = cache
        .get_or_init(|| Mutex::new(prpl_query::QueryDb::new(prpl_query::current_exe_sha256())));
    let started = std::time::Instant::now();
    if let Ok(mut db) = db_lock.lock() {
        let (bytes, _) = prpl_query::pipeline::eval_smt_obligation(
            &mut db,
            &ob.name,
            &key,
            "vendored-z3",
            u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX),
            || serde_json::to_vec(&solve()).unwrap_or_default(),
        );
        if let Ok(cached) = serde_json::from_slice::<ProveOutcome>(&bytes) {
            return cached;
        }
    }
    solve()
}

/// Check the same queries with the external cvc5 solver.
pub fn prove_obligation_with_cvc5(ob: &SmtObligation) -> Result<ProveOutcome, String> {
    let logic = if ob.uses_float { "QF_BVFP" } else { "QF_BV" };
    discharge(ob, SolverKind::Cvc5, |body| {
        let script = format!("(set-logic {logic})\n{body}(check-sat)\n");
        let text = run_external_smt2(SolverKind::Cvc5, &script)?;
        Ok(match text.trim() {
            "unsat" => Verdict::Unsat,
            "sat" => Verdict::Sat(Vec::new()),
            _ => Verdict::Unknown,
        })
    })
}

/// A missing guard denotes a syntactically unrestricted domain.
fn reachable(
    body: Option<&str>,
    check: &mut impl FnMut(&str) -> Result<Verdict, String>,
) -> Result<Option<bool>, String> {
    let Some(body) = body else {
        return Ok(Some(true));
    };
    Ok(match check(body)? {
        Verdict::Sat(_) => Some(true),
        Verdict::Unsat => Some(false),
        Verdict::Unknown => None,
    })
}

fn discharge(
    ob: &SmtObligation,
    solver: SolverKind,
    mut check: impl FnMut(&str) -> Result<Verdict, String>,
) -> Result<ProveOutcome, String> {
    let report = |status, detail| outcome(ob, solver, status, Some(detail));
    let unknown = || {
        report(
            ProofStatus::Unknown,
            prpl_diag::error_text!(solver_unknown).to_owned(),
        )
    };
    let empty = || {
        report(
            ProofStatus::Empty,
            prpl_diag::error_text!(solver_empty).to_owned(),
        )
    };
    if let Some(reason) = ob.unsupported {
        return Ok(report(ProofStatus::Unknown, reason.to_owned()));
    }
    if ob.obligation_count == 0 {
        return Ok(empty());
    }
    match reachable(ob.assumptions_check_smt2.as_deref(), &mut check)? {
        Some(false) => {
            return Ok(report(
                ProofStatus::Unreachable,
                prpl_diag::error_text!(solver_unreachable).to_owned(),
            ));
        }
        None => return Ok(unknown()),
        Some(true) => {}
    }
    if let Some((status, detail)) = check_failures(ob, &mut check)? {
        return Ok(report(status, detail));
    }
    if let Some(more) = &ob.bound_check_smt2 {
        match check(more)? {
            Verdict::Sat(_) => {
                return Ok(report(
                    ProofStatus::Bounded,
                    format!(prpl_diag::error_text!(solver_bounded), ob.unroll_bound),
                ));
            }
            Verdict::Unknown => return Ok(unknown()),
            Verdict::Unsat => {}
        }
    }
    Ok(
        match reachable(ob.reachability_smt2.as_deref(), &mut check)? {
            Some(false) => empty(),
            None => unknown(),
            Some(true) => outcome(ob, solver, ProofStatus::Proved, None),
        },
    )
}

fn check_failures(
    ob: &SmtObligation,
    mut check: impl FnMut(&str) -> Result<Verdict, String>,
) -> Result<Option<(ProofStatus, String)>, String> {
    let queries = [
        (
            ob.zero_check_smt2.as_deref(),
            prpl_diag::error_text!(solver_zero),
        ),
        (
            ob.overflow_check_smt2.as_deref(),
            prpl_diag::error_text!(solver_overflow),
        ),
        (
            Some(ob.assertion_check_smt2.as_str()),
            prpl_diag::error_text!(solver_assertion),
        ),
    ];
    for (body, reason) in queries {
        let Some(body) = body else { continue };
        let cx = match check(body)? {
            Verdict::Unsat => continue,
            Verdict::Sat(bindings) => {
                let refs: Vec<_> = bindings
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.clone()))
                    .collect();
                format_counterexample(reason, &refs)
            }
            Verdict::Unknown => {
                return Ok(Some((
                    ProofStatus::Unknown,
                    prpl_diag::error_text!(solver_unknown).to_owned(),
                )));
            }
        };
        return Ok(Some((ProofStatus::Counterexample, cx)));
    }
    Ok(None)
}

/// Format a plain-English counterexample sentence guaranteed to be ≤20 words (`S-VER-5`).
pub fn format_counterexample(reason: &str, bindings: &[(&str, String)]) -> String {
    if bindings.is_empty() {
        return trim_to_20_words(&format!("Counterexample: {reason}."));
    }
    let prefix = format!("Counterexample: {reason} for input");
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

const EXTERNAL_SOLVER_TIMEOUT: Duration = Duration::from_secs(30);

fn wait_child_with_timeout(
    child: &mut std::process::Child,
    cmd: &str,
    timeout: Duration,
) -> Result<std::process::ExitStatus, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        prpl_diag::error_text!(solver_wait),
                        cmd,
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(format!(prpl_diag::error_text!(solver_wait), cmd, e)),
        }
    }
}

/// Run an external SMT-LIB2 solver (`z3` or `cvc5`) if present on `PATH`.
pub fn run_external_smt2(kind: SolverKind, smt2: &str) -> Result<String, String> {
    let (cmd, args): (&str, &[&str]) = match kind {
        SolverKind::Z3 => ("z3", &["-in", "-smt2"]),
        SolverKind::Cvc5 => ("cvc5", &["--lang", "smt2", "--produce-models"]),
        SolverKind::VendoredZ3 => return Err(prpl_diag::error_text!(solver_api).to_owned()),
    };
    let mut child = prpl_backend::toolchain::command(cmd)
        .map_err(|e| format!(prpl_diag::error_text!(solver_unavailable), cmd, e))?
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!(prpl_diag::error_text!(solver_unavailable), cmd, e))?;
    let mut stdin = child.stdin.take().expect("piped solver input");
    let mut stdout = child.stdout.take().expect("piped solver output");
    let mut stderr = child.stderr.take().expect("piped solver stderr");

    let (sent, stdout_res, status_res) = std::thread::scope(|s| {
        let writer = s.spawn(move || {
            let res = stdin.write_all(smt2.as_bytes());
            drop(stdin);
            res
        });
        let reader = s.spawn(move || {
            let mut buf = Vec::new();
            stdout.read_to_end(&mut buf).map(|_| buf)
        });
        let err_reader = s.spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf);
        });
        let status = wait_child_with_timeout(&mut child, cmd, EXTERNAL_SOLVER_TIMEOUT);
        let sent = writer
            .join()
            .unwrap_or_else(|_| Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe)));
        let out = reader
            .join()
            .unwrap_or_else(|_| Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe)));
        let _ = err_reader.join();
        (sent, out, status)
    });
    let status = status_res?;
    if !status.success() {
        return Err(format!(prpl_diag::error_text!(solver_failed), cmd, status));
    }
    sent.map_err(|e| format!(prpl_diag::error_text!(solver_input), cmd, e))?;
    let out = stdout_res.map_err(|e| format!(prpl_diag::error_text!(solver_wait), cmd, e))?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn outcome(
    ob: &SmtObligation,
    solver: SolverKind,
    status: ProofStatus,
    detail: Option<String>,
) -> ProveOutcome {
    ProveOutcome {
        status,
        line: ob.line,
        name: ob.name.clone(),
        proved: status == ProofStatus::Proved,
        obligations: ob.obligation_count,
        solver,
        counterexample: detail,
        smt2: ob.smt2.clone(),
    }
}

fn select_z3_logic(smt_body: &str) -> Option<&'static str> {
    let uses_fp = smt_body.contains("Float64") || smt_body.contains("fp.");
    let uses_arrays = smt_body.contains("(Array ") || smt_body.contains("select ");
    if uses_arrays {
        None
    } else if uses_fp {
        Some("QF_BVFP")
    } else {
        Some("QF_BV")
    }
}

fn run_z3_body(smt_body: &str, vars: &[SmtVarInfo]) -> Result<Verdict, String> {
    let solver = match select_z3_logic(smt_body) {
        Some(logic) => Solver::new_for_logic(logic).unwrap_or_default(),
        None => Solver::new(),
    };
    solver
        .load_smtlib2(smt_body)
        .map_err(|e| format!(prpl_diag::error_text!(parse_smt), e))?;
    match solver.check() {
        SatResult::Unsat => Ok(Verdict::Unsat),
        SatResult::Unknown => Ok(Verdict::Unknown),
        SatResult::Sat => {
            let bindings = solver
                .get_model()
                .map_or_else(Vec::new, |m| extract_model_bindings(&m, vars));
            Ok(Verdict::Sat(bindings))
        }
    }
}

fn extract_model_bindings(model: &Model, vars: &[SmtVarInfo]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for v in vars {
        let rendered = match v.sort {
            SmtSort::Bv64 { signed } => {
                let width = v.narrow.map_or(64, crate::inputs::width);
                let ast = BV::new_const(v.smt_name.as_str(), width);
                model.eval(&ast, true).and_then(|ev| ev.as_u64()).map(|u| {
                    if let Some(bits) = v.narrow {
                        bits.normalize(u.cast_signed()).to_string()
                    } else if signed {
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
    fn proof_cache_observes_hits_bypass_edits_and_missing_scripts() {
        let parsed = prpl_syntax::parse("prove `cache policy` { assert(true) }", "cache.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let proofs = crate::lower_program_proofs(&parsed.program);
        let first = &proofs[0];
        let db = OnceLock::from(Mutex::new(prpl_query::QueryDb::new("test-compiler")));
        let calls = std::cell::Cell::new(0);
        let prove = |ob: &SmtObligation, setting: Option<&str>, total| {
            let result = prove_z3_cached(ob, setting, &db, |body| {
                calls.set(calls.get() + 1);
                run_z3_body(body, &ob.vars)
            });
            assert_eq!(calls.get(), total);
            result
        };

        let expected = prove(first, None, 1);
        assert!(expected.proved);
        for setting in [None, Some(""), Some("0")] {
            assert_eq!(prove(first, setting, 1), expected);
        }

        // A disabled cache must neither read a hit nor replace it on a miss.
        assert_eq!(prove(first, Some("1"), 2), expected);
        let mut edited = first.clone();
        edited.assertion_check_smt2 = "(assert true)\n".into();
        let failure = prove(&edited, Some("1"), 3);
        assert_eq!(failure.status, ProofStatus::Counterexample);
        assert_eq!(prove(first, None, 3), expected);

        // A changed discharge body must invalidate the verdict even with the same script.
        assert_eq!(prove(&edited, None, 4), failure);
        assert_eq!(prove(first, None, 5), expected);
        let mut missing = first.clone();
        missing.smt2.clear();
        for count in [6, 7] {
            assert!(prove(&missing, None, count).proved);
        }
        assert_eq!(prove(first, None, 7), expected);
    }

    #[test]
    fn cache_tracks_renamed_inputs() {
        const CASE: &str = prpl_constants::env::TEST_PROOF_CACHE_SETTING;
        if let Ok(case) = std::env::var(CASE) {
            // Each worker has its own process cache and reads the real environment.
            assert!(SMT_CACHE.get().is_none());
            let mut previous = None;
            for binding in ["sender", "receiver", "sender"] {
                let source = format!(
                    "prove `renamed input` {{\nlet {binding}: int = any()\nassert({binding} != 739)\n}}"
                );
                let parsed = prpl_syntax::parse(&source, "rename.prpl");
                assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
                let outcomes = prove_program(&parsed.program);
                assert_eq!(SMT_CACHE.get().is_some(), case != "1");
                assert_eq!(outcomes.len(), 1);
                let result = &outcomes[0];
                assert_eq!(result.status, ProofStatus::Counterexample);
                assert!(!result.proved);
                let detail = result.counterexample.as_deref().unwrap();
                assert!(detail.contains(&format!("{binding} = 739")), "{detail}");
                // Lowered solver symbols depend on input order, not source names.
                let key = (&result.name, result.line, &result.smt2);
                if let Some((name, line, script)) = &previous {
                    assert_eq!(key, (name, *line, script));
                }
                previous = Some((result.name.clone(), result.line, result.smt2.clone()));
            }
            return;
        }
        for setting in [None, Some(""), Some("0"), Some("1")] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .args(["--exact", "solver::tests::cache_tracks_renamed_inputs"])
                .env(CASE, setting.unwrap_or("unset"))
                .env_remove(prpl_constants::env::NO_CACHE);
            if let Some(value) = setting {
                child.env(prpl_constants::env::NO_CACHE, value);
            }
            let output = child.output().unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                "{setting:?}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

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
        // Prefix has 6 words ("Counterexample: r1 r2 r3 for input"), 4 bindings = 12 words => 18 <= 20.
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

    #[test]
    fn run_z3_body_selects_bv_bvfp_and_array_logics() {
        let bv = "(declare-const x (_ BitVec 64))\n(assert (not (= x x)))\n";
        assert!(matches!(run_z3_body(bv, &[]), Ok(Verdict::Unsat)));
        let fp = "(declare-const f Float64)\n(assert (not (= f f)))\n";
        assert!(run_z3_body(fp, &[]).is_ok());
        let arr =
            "(declare-const a (Array Int Int))\n(assert (not (= (select a 0) (select a 0))))\n";
        assert!(matches!(run_z3_body(arr, &[]), Ok(Verdict::Unsat)));
    }
}

#[cfg(test)]
#[path = "solver_tests.rs"]
mod solver_tests;
