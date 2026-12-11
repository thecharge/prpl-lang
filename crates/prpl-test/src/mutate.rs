//! Mutation testing (`prpl mutate`, `E044`) and type-driven fuzzer (`prpl test --fuzz`, `B-TST-2`).

use crate::runner::{SeededRng, TestRunConfig, run_test_source};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Item, TypeExpr};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use serde::{Deserialize, Serialize};

/// One generated source mutant for `prpl mutate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutantRecord {
    /// 1-based mutant ID.
    pub id: usize,
    /// 1-based line number of mutated operator.
    pub line: usize,
    /// Short description of the mutation (`== -> !=`, `+ -> -`, etc.).
    pub description: String,
    /// True if test suite killed this mutant.
    pub killed: bool,
}

/// Aggregate result of `prpl mutate`.
#[derive(Debug, Clone, Default)]
pub struct MutationReport {
    /// All evaluated mutants.
    pub mutants: Vec<MutantRecord>,
    /// Diagnostics (`E044` for missing exclusion reason).
    pub diagnostics: Vec<Diagnostic>,
}

impl MutationReport {
    /// Kill percentage (`0..=100`).
    pub fn kill_score_pct(&self) -> u8 {
        if self.mutants.is_empty() {
            return 100;
        }
        let killed = self.mutants.iter().filter(|m| m.killed).count();
        #[allow(clippy::cast_possible_truncation)]
        let pct = ((killed * 100) / self.mutants.len()).min(100) as u8;
        pct
    }
}

const MUTATION_OPS: &[(&str, &str)] = &[
    (" == ", " != "),
    (" != ", " == "),
    (" >= ", " > "),
    (" <= ", " < "),
    (" + ", " - "),
    (" - ", " + "),
    ("true", "false"),
    ("false", "true"),
];

/// Validate `@mutate(skip: "reason")` exclusions (`E044`) and run deterministic mutation testing.
pub fn run_mutation_suite(file: &str, src: &str, cfg: &TestRunConfig) -> MutationReport {
    let mut report = MutationReport::default();
    let parsed = parse(src, file);
    if !parsed.diags.is_empty() {
        report.diagnostics.extend(parsed.diags);
        return report;
    }

    // Check `@mutate` exclusion reasons (`E044`).
    let mut skipped_lines = Vec::new();
    for (idx, line) in src.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("@mutate") {
            let has_reason = extract_quoted_reason(trimmed).is_some_and(|r| !r.trim().is_empty());
            if has_reason {
                skipped_lines.push(idx + 2);
            } else {
                report.diagnostics.push(Diagnostic::error(
                    "E044",
                    file,
                    idx + 1,
                    "@mutate exclusion requires a non-empty reason",
                    "Every mutation exclusion must explain why the line is excluded.",
                    "Write @mutate(\"reason\") with a plain-English reason.",
                ));
            }
        }
    }
    if !report.diagnostics.is_empty() {
        return report;
    }

    let lines: Vec<&str> = src.lines().collect();
    let mut next_id = 1usize;
    for (idx, line_text) in lines.iter().enumerate() {
        let line_no = idx + 1;
        if skipped_lines.contains(&line_no) || is_test_or_comment_line(line_text) {
            continue;
        }
        for &(from, to) in MUTATION_OPS {
            if let Some(pos) = line_text.find(from) {
                let mut mutated_lines = lines.clone();
                let mut mutated_line = String::with_capacity(line_text.len());
                mutated_line.push_str(&line_text[..pos]);
                mutated_line.push_str(to);
                mutated_line.push_str(&line_text[pos + from.len()..]);
                mutated_lines[idx] = &mutated_line;
                let mutated_src = mutated_lines.join("\n");
                let res = run_test_source(file, &mutated_src, cfg);
                report.mutants.push(MutantRecord {
                    id: next_id,
                    line: line_no,
                    description: format!("{} -> {}", from.trim(), to.trim()),
                    killed: !res.is_ok(),
                });
                next_id += 1;
            }
        }
    }
    report
}

fn is_test_or_comment_line(line: &str) -> bool {
    let t = line.trim();
    t.is_empty()
        || t.starts_with("//")
        || t.starts_with("assert(")
        || t.starts_with("test ")
        || t.starts_with('@')
}

fn extract_quoted_reason(line: &str) -> Option<&str> {
    let start = line.find('"')? + 1;
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

/// Failure found by type-driven fuzzing (`prpl test --fuzz`, `B-TST-2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FuzzCrash {
    /// Target function name.
    pub function: String,
    /// Seed / iteration index.
    pub iteration: usize,
    /// Generated PRPL call expression that triggered the fault.
    pub repro_call: String,
    /// Fault code (`F001`–`F009`).
    pub fault_code: String,
    /// Fault message.
    pub message: String,
}

/// Run type-driven fuzzer over every top-level typed function in `src` (`B-TST-2`).
pub fn run_type_fuzzer(file: &str, src: &str, seed: u64, iterations: usize) -> Vec<FuzzCrash> {
    let parsed = parse(src, file);
    if !parsed.diags.is_empty() {
        return Vec::new();
    }
    let mut rng = SeededRng::new(seed);
    let mut crashes = Vec::new();
    for item in &parsed.program.items {
        let Item::FnDecl(fd) = item else {
            continue;
        };
        if fd.name == "main" || fd.params.is_empty() {
            continue;
        }
        for iter in 0..iterations {
            let args: Vec<String> = fd
                .params
                .iter()
                .map(|p| fuzz_arg_literal(&p.ty, iter, &mut rng))
                .collect();
            let call = format!("{}({})", fd.name, args.join(", "));
            let harness = format!("{src}\nlet _fuzz_out = {call}\n");
            let harness_parsed = parse(&harness, file);
            if !harness_parsed.diags.is_empty() {
                continue;
            }
            let out = run_program(
                &harness_parsed.program,
                &VmConfig {
                    max_steps: 50_000,
                    forbid_io: true,
                    ..VmConfig::default()
                },
            );
            if let Some(f) = out.fault {
                crashes.push(FuzzCrash {
                    function: fd.name.clone(),
                    iteration: iter,
                    repro_call: call,
                    fault_code: f.code.to_owned(),
                    message: f.message,
                });
                break;
            }
        }
    }
    crashes
}

fn fuzz_arg_literal(ty: &TypeExpr, iter: usize, rng: &mut SeededRng) -> String {
    match ty {
        TypeExpr::Named { path, .. } => match path.last().map(String::as_str) {
            Some("int") => match iter {
                0 => "0".to_owned(),
                1 => "-1".to_owned(),
                2 => "1".to_owned(),
                3 => "9223372036854775807".to_owned(),
                _ => ((rng.next_u64() % 200).cast_signed() - 100).to_string(),
            },
            Some("float") => match iter {
                0 => "0.0".to_owned(),
                1 => "-1.0".to_owned(),
                _ => {
                    #[allow(clippy::cast_precision_loss)]
                    let f = ((rng.next_u64() % 1000) as f64) / 10.0;
                    format!("{f:.2}")
                }
            },
            Some("bool") => if iter.is_multiple_of(2) {
                "true"
            } else {
                "false"
            }
            .to_owned(),
            Some("text") => match iter {
                0 => "\"\"".to_owned(),
                1 => "\"hello\"".to_owned(),
                _ => format!("\"s{}\"", rng.next_u64() % 1000),
            },
            _ => "null".to_owned(),
        },
        TypeExpr::Limits { base, .. } => fuzz_arg_literal(base, iter, rng),
        _ => "null".to_owned(),
    }
}
