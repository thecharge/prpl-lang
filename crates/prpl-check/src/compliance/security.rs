mod flow;
mod static_rules;

use super::{callee_dotted_name, unwrap_export};
use prpl_diag::Diagnostic;
use prpl_pkg::ComplianceConfig;
use prpl_syntax::ast::{Expr, Item, LambdaBody, Pattern, Program, StrPart};
use prpl_syntax::origins::Sources;
use std::collections::{BTreeMap, BTreeSet};

const TAINT_SQL: u8 = 0x01;
const TAINT_SHELL: u8 = 0x02;
const TAINT_FS: u8 = 0x04;
const TAINT_HTML: u8 = 0x08;
const TAINT_ALL: u8 = TAINT_SQL | TAINT_SHELL | TAINT_FS | TAINT_HTML;

type Masks = BTreeMap<String, u8>;

struct Inputs {
    count: usize,
    rest: BTreeSet<usize>,
    exact: bool,
}

struct SecCtx<'a> {
    changed: bool,
    functions: BTreeMap<String, Inputs>,
    tainted_params: BTreeMap<String, Vec<u8>>,
    early_return: u8,
    fn_returns: BTreeMap<String, u8>,
    cfg: &'a ComplianceConfig,
    file: &'a str,
    diags: Vec<Diagnostic>,
}

pub(super) fn run_security_and_taint_passes(
    program: &Program,
    cfg: &ComplianceConfig,
    sources: Sources<'_>,
) -> Vec<Diagnostic> {
    let mut sec = SecCtx {
        functions: inputs(program),
        early_return: 0,
        changed: false,
        tainted_params: BTreeMap::new(),
        fn_returns: BTreeMap::new(),
        cfg,
        file: sources.entry,
        diags: Vec::new(),
    };
    // Function summaries are finite sets of source masks. Propagate them
    // through forward calls and recursive groups until no new bit is added.
    loop {
        sec.changed = false;
        sec.diags.clear();
        run_pass(program, sources, &mut sec);
        if !sec.changed {
            break;
        }
    }
    static_rules::check(program, sources, &mut sec.diags);
    if let Some(profile) = resolve_crypto_profile(sources.entry) {
        check_crypto_profile_sources(program, sources, &profile, &mut sec.diags);
    }
    sec.diags
}

fn resolve_crypto_profile(entry: &str) -> Option<String> {
    let mut cur = std::path::Path::new(entry).parent()?;
    for _ in 0..8 {
        if cur.join("pkg.toml").is_file() {
            if let Ok(manifest) = prpl_pkg::load_manifest(cur)
                && let Some(prof) = manifest.security.crypto_profile
            {
                let norm = prof.trim().to_ascii_lowercase();
                if matches!(norm.as_str(), "pqc-hybrid" | "pqc-cnsa2") {
                    return Some(norm);
                }
            }
            break;
        }
        cur = cur.parent()?;
    }
    None
}

fn check_crypto_profile_sources(
    program: &Program,
    sources: Sources<'_>,
    profile: &str,
    diags: &mut Vec<Diagnostic>,
) {
    use prpl_syntax::visitor::{self, AstVisitor};
    struct CryptoProfileVisitor<'a> {
        file: &'a str,
        profile: &'a str,
        diags: &'a mut Vec<Diagnostic>,
    }
    impl CryptoProfileVisitor<'_> {
        fn check_call(&mut self, callee: &Expr, args: &[(bool, Expr)], line: usize) {
            let Some(name) = callee_dotted_name(callee) else {
                return;
            };
            let lower = name.to_ascii_lowercase();
            // Always allow PQC hybrid and CNSA 2.0 primitives.
            if lower.contains("mlkem1024")
                || lower.contains("mldsa87")
                || lower.contains("slh_dsa_256f")
                || lower.contains("lms_sha256_192")
                || lower.contains("x25519_mlkem768")
                || lower.contains("p384_mlkem1024")
            {
                return;
            }
            if is_usg_2026_disallowed(&lower, args) {
                self.diags
                    .push(prpl_diag::compliance::cnsa2_forbidden_algorithm(
                        self.file,
                        line,
                        &name,
                        "std/pqc::mlkem1024_* or std/pqc::mldsa87_*",
                    ));
                return;
            }
            if let Some((alg, deadline, repl)) = classify_classical_pk(&lower, args) {
                if self.profile == "pqc-cnsa2" {
                    self.diags
                        .push(prpl_diag::compliance::cnsa2_forbidden_algorithm(
                            self.file, line, alg, repl,
                        ));
                } else if self.profile == "pqc-hybrid" {
                    self.diags
                        .push(prpl_diag::compliance::pqc_hybrid_deprecation(
                            self.file, line, alg, deadline, repl,
                        ));
                }
            }
        }
    }
    impl AstVisitor for CryptoProfileVisitor<'_> {
        fn visit_expr(&mut self, expr: &Expr) {
            if let Expr::Call { callee, args, line } = expr {
                self.check_call(callee, args, *line);
            } else if let Expr::Pipe { right, line, .. } = expr
                && !matches!(right.as_ref(), Expr::Call { .. })
            {
                self.check_call(right, &[], *line);
            }
            visitor::walk_expr(self, expr);
        }
    }
    for (item, file) in sources.items(program) {
        CryptoProfileVisitor {
            file,
            profile,
            diags,
        }
        .visit_item(item);
    }
}

fn is_usg_2026_disallowed(lower_name: &str, args: &[(bool, Expr)]) -> bool {
    let banned_call = [
        "dsa_sign",
        "dsa_verify",
        "dh1024",
        "dh2048",
        "ffdhe2048",
        "bls12_381",
        "bn254",
    ]
    .iter()
    .any(|k| lower_name.contains(k));
    if banned_call {
        return true;
    }
    args.iter().any(|(_, a)| {
        const_str_concat(a).is_some_and(|s| {
            let sl = s.to_ascii_lowercase();
            matches!(
                sl.as_str(),
                "dsa" | "dh1024" | "dh2048" | "ffdhe2048" | "modp2048" | "bls12-381" | "bn254"
            )
        })
    })
}

fn classify_classical_pk(
    lower_name: &str,
    args: &[(bool, Expr)],
) -> Option<(&'static str, &'static str, &'static str)> {
    if lower_name.contains("ed25519") {
        return Some((
            "Ed25519",
            "NIST/USG Dec 31, 2027",
            "std/pqc::mldsa87_sign/verify or hybrid Ed25519+ML-DSA-87",
        ));
    }
    if lower_name.contains("x25519") {
        return Some((
            "X25519",
            "NIST/USG Dec 31, 2028",
            "std/pqc::x25519_mlkem768_* or std/pqc::mlkem1024_*",
        ));
    }
    if lower_name.contains("p256")
        || lower_name.contains("secp256r1")
        || args.iter().any(|(_, a)| {
            const_str_concat(a).is_some_and(|s| {
                matches!(
                    s.to_ascii_lowercase().as_str(),
                    "p-256" | "p256" | "secp256r1" | "ecdsa-p256"
                )
            })
        })
    {
        return Some((
            "P-256",
            "NIST/USG Dec 31, 2028",
            "std/pqc::mlkem1024_* or std/pqc::mldsa87_*",
        ));
    }
    None
}

fn inputs(program: &Program) -> BTreeMap<String, Inputs> {
    let mut functions = BTreeMap::new();
    for item in &program.items {
        if let Item::FnDecl(fd) = unwrap_export(item) {
            let count = fd.params.len();
            let rest: BTreeSet<usize> = fd
                .params
                .iter()
                .position(|p| p.is_rest)
                .into_iter()
                .collect();
            let exact = fd.tparams.is_empty()
                && fd.params.iter().all(|p| {
                    !p.is_mut
                        && !p.optional
                        && p.default.is_none()
                        && !p.is_rest
                        && matches!(p.pat, Pattern::Ident(_))
                });
            functions
                .entry(fd.name.clone())
                .and_modify(|f: &mut Inputs| {
                    f.count = f.count.max(count);
                    f.rest.extend(&rest);
                    f.exact = false;
                })
                .or_insert(Inputs { count, rest, exact });
        }
    }
    functions
}

fn run_pass<'a>(program: &Program, sources: Sources<'a>, sec: &mut SecCtx<'a>) {
    let mut top = Masks::new();
    for (item, file) in sources.items(program) {
        sec.file = file;
        if let Item::Stmt(s) = unwrap_export(item) {
            flow::statement(s, &mut top, sec, &mut flow::Exits::default());
        }
    }
    for (item, file) in sources.items(program) {
        sec.file = file;
        sec.early_return = 0;
        let mut exits = flow::Exits::default();
        match unwrap_export(item) {
            Item::FnDecl(f) => {
                let mut seed = top.clone();
                for (i, param) in f.params.iter().enumerate() {
                    let mut mask = sec
                        .tainted_params
                        .get(&f.name)
                        .and_then(|m| m.get(i))
                        .copied()
                        .unwrap_or_default();
                    if let Some(value) = &param.default {
                        mask |= eval_expr_security(value, &mut seed, sec);
                    }
                    bind_pattern_taint(&param.pat, mask, &mut seed);
                }
                flow::block(&f.body, &mut seed, sec, &mut exits);
                let result = sec.fn_returns.entry(f.name.clone()).or_default();
                sec.changed |= add_mask(result, exits.returned | exits.yielded | sec.early_return);
            }
            Item::TestDecl(t) => {
                flow::block(&t.body, &mut top.clone(), sec, &mut exits);
            }
            _ => {}
        }
    }
}

fn add_mask(target: &mut u8, mask: u8) -> bool {
    let before = *target;
    *target |= mask;
    *target != before
}

fn bind_pattern_taint(pat: &Pattern, mask: u8, tainted: &mut BTreeMap<String, u8>) {
    match pat {
        Pattern::Ident(name) => {
            if mask != 0 {
                tainted.insert(name.clone(), mask);
            } else {
                tainted.remove(name);
            }
        }
        Pattern::List(items) => {
            for item in items {
                match item {
                    prpl_syntax::ast::ListPatItem::Item { pat, .. } => {
                        bind_pattern_taint(pat, mask, tainted);
                    }
                    prpl_syntax::ast::ListPatItem::Rest(name) => {
                        if mask != 0 {
                            tainted.insert(name.clone(), mask);
                        } else {
                            tainted.remove(name);
                        }
                    }
                }
            }
        }
        Pattern::Record(fields) => {
            for f in fields {
                match f {
                    prpl_syntax::ast::RecPatField::Field { pat, .. } => {
                        bind_pattern_taint(pat, mask, tainted);
                    }
                    prpl_syntax::ast::RecPatField::Rest(name) => {
                        if mask != 0 {
                            tainted.insert(name.clone(), mask);
                        } else {
                            tainted.remove(name);
                        }
                    }
                }
            }
        }
    }
}

fn target_root_ident(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Ident { name, .. } => Some(name.as_str()),
        Expr::Field { value, .. } | Expr::Index { value, .. } => target_root_ident(value),
        _ => None,
    }
}

fn merge_taint_maps(dst: &mut BTreeMap<String, u8>, src: &BTreeMap<String, u8>) {
    for (k, &v) in src {
        if v != 0 {
            *dst.entry(k.clone()).or_insert(0) |= v;
        }
    }
}

fn assign_taint(tainted: &mut BTreeMap<String, u8>, target: &Expr, mask: u8) {
    if let Expr::Ident { name, .. } = target {
        if mask != 0 {
            tainted.insert(name.clone(), mask);
        } else {
            tainted.remove(name);
        }
    } else if let Some(root) = target_root_ident(target)
        && mask != 0
    {
        *tainted.entry(root.to_owned()).or_insert(0) |= mask;
    }
}

fn const_str_concat(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Str { parts, .. } => {
            let mut out = String::new();
            for p in parts {
                match p {
                    StrPart::Literal(s) => out.push_str(s),
                    StrPart::Interp(_) => return None,
                }
            }
            Some(out)
        }
        Expr::Binary {
            op: prpl_syntax::ast::BinOp::Add,
            left,
            right,
            ..
        } => Some(format!(
            "{}{}",
            const_str_concat(left)?,
            const_str_concat(right)?
        )),
        _ => None,
    }
}

// S-SEC-3 protects file paths. File contents retain their taint but are not paths.
// A dynamic mode could select atomic_lines, which also reads paths from argument two.
fn sink_arguments(name: &str, args: &[(bool, Expr)], masks: &[u8], combined: u8) -> u8 {
    if name == "db.query_with" {
        // Only the statement is executable. Bound data may carry external input.
        // Supports both 2-arg `(sql, params)` and 3-arg `(handle, sql, params)` forms.
        return match masks.len() {
            2 => masks[0],
            3.. => masks[1],
            _ => 0,
        };
    }
    if matches!(name, "os.run" | "os.run_opts") {
        return os_run_shell_sink_mask(args, masks);
    }
    if matches!(
        name,
        "fs.write" | "fs.write_bytes" | "fs.append" | "fs.chmod"
    ) {
        return masks.first().copied().unwrap_or_default();
    }
    if name == "write" && !masks.is_empty() {
        let mode = args
            .get(2 - (masks.len() - args.len()))
            .and_then(|(_, expr)| const_str_concat(expr));
        if masks.len() == 2
            || matches!(
                mode.as_deref(),
                Some(prpl_constants::ATOMIC_WRITE | prpl_constants::REMOVE_WRITE)
            )
        {
            return masks[0];
        }
    }
    combined
}

fn shell_basename(cmd: &str) -> String {
    let base = cmd
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(cmd)
        .trim()
        .to_ascii_lowercase();
    base.strip_suffix(".exe").unwrap_or(&base).to_owned()
}

fn is_python_interpreter(base: &str) -> bool {
    matches!(base, "python" | "python2" | "python3")
        || base.starts_with("python2.")
        || base.starts_with("python3.")
}

fn is_shell_interpreter(base: &str) -> bool {
    matches!(
        base,
        "sh" | "bash"
            | "dash"
            | "zsh"
            | "ksh"
            | "fish"
            | "cmd"
            | "powershell"
            | "pwsh"
            | "node"
            | "nodejs"
            | "perl"
            | "ruby"
            | "php"
    ) || is_python_interpreter(base)
}

fn is_shell_exec_flag(shell: &str, arg: &str) -> bool {
    let lower = arg.trim().to_ascii_lowercase();
    match shell {
        "cmd" => matches!(lower.as_str(), "/c" | "/k"),
        "powershell" | "pwsh" => {
            matches!(
                lower.as_str(),
                "-c" | "-command" | "-encodedcommand" | "-enc"
            )
        }
        "node" | "nodejs" => matches!(lower.as_str(), "-e" | "--eval" | "-p" | "--print"),
        "perl" | "ruby" => lower == "-e",
        "php" => lower == "-r",
        s if is_python_interpreter(s) => lower == "-c",
        _ => {
            lower == "-c"
                || lower == "-lc"
                || (lower.starts_with('-')
                    && !lower.starts_with("--")
                    && lower.len() >= 2
                    && lower[1..].bytes().all(|b| b.is_ascii_alphabetic())
                    && lower.ends_with('c'))
        }
    }
}

fn list_has_shell_exec_flag(shell: &str, items: &[(bool, Expr)]) -> bool {
    items.iter().any(|(spread, expr)| {
        *spread || const_str_concat(expr).is_some_and(|s| is_shell_exec_flag(shell, &s))
    })
}

fn env_list_invokes_shell(items: &[(bool, Expr)]) -> bool {
    let mut found_shell: Option<String> = None;
    for (spread, expr) in items {
        if *spread {
            return found_shell.is_some();
        }
        let Some(lit) = const_str_concat(expr) else {
            continue;
        };
        if let Some(shell) = &found_shell {
            if is_shell_exec_flag(shell, &lit) {
                return true;
            }
        } else {
            let base = shell_basename(&lit);
            if is_shell_interpreter(&base) {
                found_shell = Some(base);
            }
        }
    }
    false
}

fn os_run_shell_sink_mask(args: &[(bool, Expr)], masks: &[u8]) -> u8 {
    let cmd_taint = masks.first().copied().unwrap_or_default();
    let arg_taint = masks
        .get(1..)
        .map_or(0u8, |rest| rest.iter().fold(0u8, |acc, &m| acc | m));
    if arg_taint == 0 {
        return cmd_taint;
    }
    // Piped call (`cmd |> os.run(...)`) or non-literal command variable cannot be proven non-shell.
    if masks.len() != args.len() {
        return cmd_taint | arg_taint;
    }
    let Some(cmd) = args.first().and_then(|(_, e)| const_str_concat(e)) else {
        return cmd_taint | arg_taint;
    };
    let base = shell_basename(&cmd);
    if base == "env" {
        return match args.get(1).map(|(_, e)| e) {
            Some(Expr::List { items, .. }) if env_list_invokes_shell(items) => {
                cmd_taint | arg_taint
            }
            _ => cmd_taint,
        };
    }
    if !is_shell_interpreter(&base) {
        return cmd_taint;
    }
    let exec_flag_hit = match args.get(1).map(|(_, e)| e) {
        Some(Expr::List { items, .. }) => list_has_shell_exec_flag(&base, items),
        Some(_) if args.len() == 2 => true,
        _ => args[1..]
            .iter()
            .any(|(_, e)| const_str_concat(e).is_some_and(|s| is_shell_exec_flag(&base, &s))),
    };
    if exec_flag_hit {
        cmd_taint | arg_taint
    } else {
        cmd_taint
    }
}

// Only complete, unambiguous calls can use the inferred result on its own.
// For spreads and overloads an actual can reach several formal parameters.
fn propagate_inputs(name: &str, masks: &[u8], spread: bool, sec: &mut SecCtx<'_>) -> bool {
    let Some(inputs) = sec.functions.get(name) else {
        return false;
    };
    let exact = inputs.exact && masks.len() == inputs.count && !spread;
    let slots = sec
        .tainted_params
        .entry(name.to_owned())
        .or_insert_with(|| vec![0; inputs.count]);
    for (i, slot) in slots.iter_mut().enumerate() {
        let mask = if spread {
            masks.iter().fold(0, |acc, v| acc | v)
        } else if inputs.rest.contains(&i) {
            masks
                .get(i..)
                .unwrap_or_default()
                .iter()
                .fold(0, |acc, v| acc | v)
        } else {
            masks.get(i).copied().unwrap_or_default()
        };
        sec.changed |= add_mask(slot, mask);
    }
    exact
}

fn eval_call_security(
    callee: &Expr,
    args: &[(bool, Expr)],
    piped: Option<u8>,
    line: usize,
    tainted: &mut Masks,
    sec: &mut SecCtx<'_>,
) -> u8 {
    // A dotted name can also be a method on a value. Include its receiver
    // even if we can spell the whole path as a static string.
    let receiver = eval_expr_security(callee, tainted, sec);
    let mut combined_mask = receiver | piped.unwrap_or_default();
    let mut arg_masks = Vec::with_capacity(args.len() + 1);
    arg_masks.extend(piped);
    for (_, arg) in args {
        let mask = if let Expr::Lambda { params, body, .. } = arg {
            eval_lambda(params, body, combined_mask, tainted, sec)
        } else {
            eval_expr_security(arg, tainted, sec)
        };
        arg_masks.push(mask);
        combined_mask |= mask;
    }
    if let Some(name) = callee_dotted_name(callee) {
        let exact = propagate_inputs(&name, &arg_masks, args.iter().any(|(s, _)| *s), sec);
        let sink_req = taint_sink_mask(&name);
        if sink_req != 0
            && (sink_arguments(&name, args, &arg_masks, combined_mask) & sink_req) != 0
            && sec.cfg.taint != "off"
        {
            sec.diags.push(prpl_diag::security::tainted_sink(
                sec.file,
                line,
                &name,
                sec.cfg.taint == "warn",
            ));
        }
        if is_taint_source(&name) {
            return TAINT_ALL;
        }
        let fn_ret = sec.fn_returns.get(&name).copied().unwrap_or(0);
        if exact {
            return receiver | fn_ret;
        }
        return (combined_mask & !sanitizer_clear_mask(&name)) | fn_ret;
    }
    combined_mask
}

fn eval_lambda(
    params: &[(Pattern, Option<prpl_syntax::ast::TypeExpr>)],
    body: &LambdaBody,
    input: u8,
    tainted: &Masks,
    sec: &mut SecCtx<'_>,
) -> u8 {
    let mut local = tainted.clone();
    for (pat, _) in params {
        bind_pattern_taint(pat, input, &mut local);
    }
    let outer = std::mem::take(&mut sec.early_return);
    let result = match body {
        LambdaBody::Expr(expr) => eval_expr_security(expr, &mut local, sec),
        LambdaBody::Block(b) => {
            let mut exits = flow::Exits::default();
            flow::block(b, &mut local, sec, &mut exits);
            exits.returned | exits.yielded
        }
    };
    result | std::mem::replace(&mut sec.early_return, outer)
}

fn eval_expr_security(expr: &Expr, tainted: &mut BTreeMap<String, u8>, sec: &mut SecCtx<'_>) -> u8 {
    match expr {
        Expr::Ident { name, .. } => tainted.get(name).copied().unwrap_or(0),
        Expr::Str { parts, .. } => parts.iter().fold(0, |mask, part| match part {
            StrPart::Literal(_) => mask,
            StrPart::Interp(inner) => mask | eval_expr_security(inner, tainted, sec),
        }),
        Expr::As { expr: inner, .. }
        | Expr::Is { expr: inner, .. }
        | Expr::Unary { expr: inner, .. }
        | Expr::Field { value: inner, .. } => eval_expr_security(inner, tainted, sec),
        Expr::Or { left, action, .. } => {
            use prpl_syntax::ast::OrAction;
            let mask = eval_expr_security(left, tainted, sec);
            match action {
                OrAction::Default(fb) => {
                    let mut other = tainted.clone();
                    let default = eval_expr_security(fb, &mut other, sec);
                    merge_taint_maps(tainted, &other);
                    return mask | default;
                }
                OrAction::Return(Some(fb)) => {
                    let value = eval_expr_security(fb, &mut tainted.clone(), sec);
                    sec.early_return |= value;
                }
                OrAction::Exit(Some(fb)) => {
                    eval_expr_security(fb, &mut tainted.clone(), sec);
                }
                _ => {}
            }
            mask
        }
        Expr::Pipe { left, right, line } => {
            let input = eval_expr_security(left, tainted, sec);
            match right.as_ref() {
                Expr::Call { callee, args, line } => {
                    eval_call_security(callee, args, Some(input), *line, tainted, sec)
                }
                stage => eval_call_security(stage, &[], Some(input), *line, tainted, sec),
            }
        }
        Expr::Binary { left, right, .. }
        | Expr::Range {
            start: left,
            end: right,
            ..
        } => eval_expr_security(left, tainted, sec) | eval_expr_security(right, tainted, sec),
        Expr::Call { callee, args, line } => {
            eval_call_security(callee, args, None, *line, tainted, sec)
        }
        Expr::Int { .. } | Expr::Float { .. } | Expr::Bool { .. } | Expr::Null { .. } => 0,
        other => eval_compound_expr_security(other, tainted, sec),
    }
}

fn eval_compound_expr_security(
    expr: &Expr,
    tainted: &mut BTreeMap<String, u8>,
    sec: &mut SecCtx<'_>,
) -> u8 {
    match expr {
        Expr::List { items, .. } => items.iter().fold(0u8, |acc, (_, it)| {
            acc | eval_expr_security(it, tainted, sec)
        }),
        Expr::Record { fields, .. } => fields.iter().fold(0u8, |acc, f| match f {
            prpl_syntax::ast::RecordFieldInit::Spread(e)
            | prpl_syntax::ast::RecordFieldInit::Field { value: e, .. } => {
                acc | eval_expr_security(e, tainted, sec)
            }
        }),
        Expr::Index { value, indices, .. } => {
            let mut mask = eval_expr_security(value, tainted, sec);
            for operand in indices
                .iter()
                .flat_map(prpl_syntax::ast::IndexItem::expressions)
            {
                mask |= eval_expr_security(operand, tainted, sec);
            }
            mask
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            eval_expr_security(cond, tainted, sec);
            let mut other = tainted.clone();
            let mask = eval_expr_security(then_expr, tainted, sec)
                | eval_expr_security(else_expr, &mut other, sec);
            merge_taint_maps(tainted, &other);
            mask
        }
        Expr::Lambda { params, body, .. } => eval_lambda(params, body, 0, tainted, sec),
        Expr::For { kind, body, .. } => {
            let exits = flow::iteration(kind, body, tainted, sec);
            sec.early_return |= exits.returned;
            exits.yielded
        }
        _ => 0,
    }
}

pub(super) fn is_taint_source(name: &str) -> bool {
    matches!(
        name,
        "http.get"
            | "http.post"
            | "read"
            | "read_line"
            | "read_lines"
            | "read_chunks"
            | "regex.search_file"
            | "regex.search_files"
            | "env"
    )
}

fn sanitizer_clear_mask(name: &str) -> u8 {
    match name {
        "db.query_with" => TAINT_SQL,
        "os.run" => TAINT_SHELL,
        "fs.safe_path" => TAINT_FS,
        "html.escape" => TAINT_HTML,
        _ => 0,
    }
}

pub(super) fn is_taint_sink(name: &str) -> bool {
    taint_sink_mask(name) != 0
}

fn taint_sink_mask(name: &str) -> u8 {
    match name {
        "db.query" | "db.query_with" => TAINT_SQL,
        "os.exec" | "os.run" | "os.run_opts" | "testing.run" => TAINT_SHELL,
        "write" | "read" | "write_csv" | "open" | "create" | "fs.write" | "fs.write_bytes"
        | "fs.append" | "fs.remove" | "fs.remove_all" | "fs.rename" | "fs.copy" | "fs.mkdir"
        | "fs.mkdir_all" | "fs.read" | "fs.read_bytes" | "fs.symlink" | "fs.chmod" => TAINT_FS,
        "html.raw" => TAINT_HTML,
        _ => 0,
    }
}

pub(super) fn is_io_or_wait_call(name: &str) -> bool {
    matches!(
        name,
        "print"
            | "read"
            | "read_line"
            | "write_csv"
            | "close"
            | "read_lines"
            | "read_chunks"
            | "write"
            | "sleep"
            | "open"
            | "create"
    ) || name.starts_with("http.")
        || name.starts_with("db.")
        || name.starts_with("fs.")
        || name.starts_with("os.")
}
