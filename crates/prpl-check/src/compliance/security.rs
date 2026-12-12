use super::{callee_dotted_name, unwrap_export};
use prpl_diag::Diagnostic;
use prpl_pkg::ComplianceConfig;
use prpl_syntax::ast::{ElseBranch, Expr, FnDecl, Item, Pattern, Program, Stmt, StrPart};
use std::collections::BTreeMap;

const TAINT_SQL: u8 = 0x01;
const TAINT_SHELL: u8 = 0x02;
const TAINT_FS: u8 = 0x04;
const TAINT_HTML: u8 = 0x08;
const TAINT_ALL: u8 = TAINT_SQL | TAINT_SHELL | TAINT_FS | TAINT_HTML;

struct SecCtx<'a> {
    fn_params: &'a BTreeMap<String, Vec<String>>,
    tainted_params: BTreeMap<String, BTreeMap<String, u8>>,
    fn_returns: BTreeMap<String, u8>,
    cfg: &'a ComplianceConfig,
    file: &'a str,
    diags: Vec<Diagnostic>,
}

pub(super) fn run_security_and_taint_passes(
    program: &Program,
    cfg: &ComplianceConfig,
    file: &str,
) -> Vec<Diagnostic> {
    let fn_param_names = collect_fn_param_names(program);
    let mut sec = SecCtx {
        fn_params: &fn_param_names,
        tainted_params: BTreeMap::new(),
        fn_returns: BTreeMap::new(),
        cfg,
        file,
        diags: Vec::new(),
    };
    run_warmup_pass(program, &mut sec);
    sec.diags.clear();
    run_final_pass(program, &mut sec);
    sec.diags
}

fn collect_fn_param_names(program: &Program) -> BTreeMap<String, Vec<String>> {
    let mut fn_param_names = BTreeMap::new();
    for item in &program.items {
        if let Item::FnDecl(fd) = unwrap_export(item) {
            let names = fd
                .params
                .iter()
                .map(|p| match &p.pat {
                    Pattern::Ident(n) => n.clone(),
                    _ => String::new(),
                })
                .collect();
            fn_param_names.insert(fd.name.clone(), names);
        }
    }
    fn_param_names
}

fn run_warmup_pass(program: &Program, sec: &mut SecCtx<'_>) {
    let mut warm_top = BTreeMap::new();
    for item in &program.items {
        if let Item::Stmt(s) = unwrap_export(item) {
            check_stmt_security(s, &mut warm_top, sec, None);
        }
    }
    for item in &program.items {
        if let Item::FnDecl(f) = unwrap_export(item) {
            let mut seed = sec.tainted_params.get(&f.name).cloned().unwrap_or_default();
            let mut ret_taint = 0u8;
            check_fn_security(f, &mut seed, sec, &mut ret_taint);
            if ret_taint != 0 {
                *sec.fn_returns.entry(f.name.clone()).or_insert(0) |= ret_taint;
            }
        }
    }
}

fn run_final_pass(program: &Program, sec: &mut SecCtx<'_>) {
    let mut top_tainted = BTreeMap::new();
    for item in &program.items {
        if let Item::Stmt(s) = unwrap_export(item) {
            check_stmt_security(s, &mut top_tainted, sec, None);
        }
    }
    for item in &program.items {
        match unwrap_export(item) {
            Item::FnDecl(f) => {
                let mut seed = sec.tainted_params.get(&f.name).cloned().unwrap_or_default();
                let mut ret_taint = 0u8;
                check_fn_security(f, &mut seed, sec, &mut ret_taint);
            }
            Item::TestDecl(t) => {
                let mut local = BTreeMap::new();
                for s in &t.body.stmts {
                    check_stmt_security(s, &mut local, sec, None);
                }
            }
            _ => {}
        }
    }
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

fn check_fn_security(
    fd: &FnDecl,
    tainted: &mut BTreeMap<String, u8>,
    sec: &mut SecCtx<'_>,
    ret_taint: &mut u8,
) {
    for s in &fd.body.stmts {
        check_stmt_security(s, tainted, sec, Some(ret_taint));
    }
}

fn check_stmt_security(
    stmt: &Stmt,
    tainted: &mut BTreeMap<String, u8>,
    sec: &mut SecCtx<'_>,
    mut ret_taint: Option<&mut u8>,
) {
    match stmt {
        Stmt::Let {
            pat, value, line, ..
        } => {
            let mask = eval_expr_security(value, tainted, sec);
            if let Pattern::Ident(name) = pat {
                check_secret_binding(name, value, *line, sec.file, &mut sec.diags);
            }
            bind_pattern_taint(pat, mask, tainted);
        }
        Stmt::Assign { target, value, .. } => {
            let mask = eval_expr_security(value, tainted, sec);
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
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            let _ = eval_expr_security(cond, tainted, sec);
            let mut then_t = tainted.clone();
            for s in &then_block.stmts {
                check_stmt_security(s, &mut then_t, sec, ret_taint.as_deref_mut());
            }
            if let Some(eb) = else_branch {
                let mut else_t = tainted.clone();
                match eb {
                    ElseBranch::Block(b) => {
                        for s in &b.stmts {
                            check_stmt_security(s, &mut else_t, sec, ret_taint.as_deref_mut());
                        }
                    }
                    ElseBranch::ElseIf(inner) => {
                        check_stmt_security(inner, &mut else_t, sec, ret_taint.as_deref_mut());
                    }
                }
                merge_taint_maps(tainted, &else_t);
            }
            merge_taint_maps(tainted, &then_t);
        }
        Stmt::Return {
            value: Some(expr), ..
        } => {
            let mask = eval_expr_security(expr, tainted, sec);
            if let Some(rt) = ret_taint {
                *rt |= mask;
            }
        }
        Stmt::Expr { expr, .. }
        | Stmt::Yield { value: expr, .. }
        | Stmt::Defer { expr, .. }
        | Stmt::Exit {
            message: Some(expr),
            ..
        } => {
            let _ = eval_expr_security(expr, tainted, sec);
        }
        _ => {}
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

fn eval_call_security(
    callee: &Expr,
    args: &[(bool, Expr)],
    line: usize,
    tainted: &mut BTreeMap<String, u8>,
    sec: &mut SecCtx<'_>,
) -> u8 {
    let arg_masks: Vec<u8> = args
        .iter()
        .map(|(_, a)| eval_expr_security(a, tainted, sec))
        .collect();
    let combined_mask = arg_masks.iter().fold(0u8, |acc, &m| acc | m);
    if let Some(name) = callee_dotted_name(callee) {
        if let Some(pnames) = sec.fn_params.get(&name) {
            for (pname, &m) in pnames.iter().zip(arg_masks.iter()) {
                if m != 0 && !pname.is_empty() {
                    *sec.tainted_params
                        .entry(name.clone())
                        .or_default()
                        .entry(pname.clone())
                        .or_insert(0) |= m;
                }
            }
        }
        if is_weak_crypto_call(&name) || has_weak_crypto_arg(&name, args) {
            sec.diags.push(Diagnostic::error(
                "E036",
                sec.file,
                line,
                format!("weak cryptography '{name}' is forbidden"),
                "MD5, SHA-1, DES, RC4, and ECB are broken algorithms.",
                "Use SHA-256, BLAKE3, or AES-GCM instead.",
            ));
        }
        if is_taint_source(&name) {
            return TAINT_ALL;
        }
        let cleared = sanitizer_clear_mask(&name);
        if cleared != 0 {
            return combined_mask & !cleared;
        }
        let sink_req = taint_sink_mask(&name);
        if sink_req != 0 && (combined_mask & sink_req) != 0 && sec.cfg.taint != "off" {
            let diag = Diagnostic::error(
                "E016",
                sec.file,
                line,
                format!("tainted data reaches sensitive sink '{name}'"),
                "External data stays tainted across as validation until sanitized.",
                "Use a sink-specific sanitizer like db.query_with, os.run, fs.safe_path, or html.escape.",
            );
            sec.diags.push(if sec.cfg.taint == "warn" {
                Diagnostic::warning("W001", sec.file, line, diag.message, diag.why, diag.fix)
            } else {
                diag
            });
        }
        let fn_ret = sec.fn_returns.get(&name).copied().unwrap_or(0);
        return combined_mask | fn_ret;
    }
    let callee_mask = eval_expr_security(callee, tainted, sec);
    combined_mask | callee_mask
}

fn eval_expr_security(expr: &Expr, tainted: &mut BTreeMap<String, u8>, sec: &mut SecCtx<'_>) -> u8 {
    match expr {
        Expr::Ident { name, .. } => tainted.get(name).copied().unwrap_or(0),
        Expr::Str { parts, line, .. } => {
            let mut mask = 0u8;
            for p in parts {
                match p {
                    StrPart::Literal(lit) => {
                        check_secret_literal(lit, *line, sec.file, &mut sec.diags);
                    }
                    StrPart::Interp(inner) => mask |= eval_expr_security(inner, tainted, sec),
                }
            }
            mask
        }
        Expr::As { expr: inner, .. }
        | Expr::Is { expr: inner, .. }
        | Expr::Unary { expr: inner, .. }
        | Expr::Field { value: inner, .. } => eval_expr_security(inner, tainted, sec),
        Expr::Or { left, action, .. } => {
            let mut mask = eval_expr_security(left, tainted, sec);
            if let prpl_syntax::ast::OrAction::Default(fb)
            | prpl_syntax::ast::OrAction::Return(Some(fb))
            | prpl_syntax::ast::OrAction::Exit(Some(fb)) = action
            {
                mask |= eval_expr_security(fb, tainted, sec);
            }
            mask
        }
        Expr::Binary {
            left, right, line, ..
        } => {
            if let Some(joined) = const_str_concat(expr) {
                check_secret_literal(&joined, *line, sec.file, &mut sec.diags);
            }
            eval_expr_security(left, tainted, sec) | eval_expr_security(right, tainted, sec)
        }
        Expr::Pipe { left, right, .. }
        | Expr::Range {
            start: left,
            end: right,
            ..
        } => eval_expr_security(left, tainted, sec) | eval_expr_security(right, tainted, sec),
        Expr::Call { callee, args, line } => eval_call_security(callee, args, *line, tainted, sec),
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
            for idx in indices {
                match idx {
                    prpl_syntax::ast::IndexItem::Single(e) => {
                        mask |= eval_expr_security(e, tainted, sec);
                    }
                    prpl_syntax::ast::IndexItem::Slice {
                        start, end, step, ..
                    } => {
                        if let Some(s) = start {
                            mask |= eval_expr_security(s, tainted, sec);
                        }
                        if let Some(e) = end {
                            mask |= eval_expr_security(e, tainted, sec);
                        }
                        if let Some(st) = step {
                            mask |= eval_expr_security(st, tainted, sec);
                        }
                    }
                }
            }
            mask
        }
        Expr::Lambda { body, .. } => match body {
            prpl_syntax::ast::LambdaBody::Expr(e) => eval_expr_security(e, tainted, sec),
            prpl_syntax::ast::LambdaBody::Block(b) => {
                let mut local = tainted.clone();
                let mut ret = 0u8;
                for s in &b.stmts {
                    check_stmt_security(s, &mut local, sec, Some(&mut ret));
                }
                ret
            }
        },
        Expr::For { kind, body, .. } => {
            let mut local = tainted.clone();
            match kind {
                prpl_syntax::ast::ForKind::Each { pat, iter, .. } => {
                    let it_mask = eval_expr_security(iter, &mut local, sec);
                    bind_pattern_taint(pat, it_mask, &mut local);
                }
                prpl_syntax::ast::ForKind::While(cond) => {
                    let _ = eval_expr_security(cond, &mut local, sec);
                }
                prpl_syntax::ast::ForKind::Forever => {}
            }
            for s in &body.stmts {
                check_stmt_security(s, &mut local, sec, None);
            }
            merge_taint_maps(tainted, &local);
            0
        }
        _ => 0,
    }
}

fn check_secret_literal(lit: &str, line: usize, file: &str, diags: &mut Vec<Diagnostic>) {
    let prefixes = [
        "sk_live_",
        "sk_test_",
        "AKIA",
        "ASIA",
        "ghp_",
        "gho_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "AIza",
        concat!("-----BEGIN ", "PRIVATE KEY-----"),
        concat!("-----BEGIN ", "RSA PRIVATE KEY-----"),
        concat!("-----BEGIN ", "EC PRIVATE KEY-----"),
        concat!("-----BEGIN ", "OPENSSH PRIVATE KEY-----"),
    ];
    if prefixes.iter().any(|p| lit.contains(p)) {
        diags.push(Diagnostic::error(
            "E035",
            file,
            line,
            "hardcoded secret detected in source",
            "Secrets cannot appear in code and have no escape hatch.",
            "Load the secret at runtime using env(\"...\").",
        ));
    }
}

fn check_secret_binding(
    name: &str,
    value: &Expr,
    line: usize,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let lower = name.to_ascii_lowercase();
    let looks_secret = ["api_key", "secret", "password", "private_key", "auth_token"]
        .iter()
        .any(|k| lower.contains(k));
    if looks_secret
        && let Some(lit) = const_str_concat(value)
        && lit.len() >= 12
    {
        diags.push(Diagnostic::error(
            "E035",
            file,
            line,
            format!("hardcoded secret assigned to '{name}'"),
            "Secret literals are banned with zero escape hatches.",
            format!("Read '{name}' from env() instead of hardcoding it."),
        ));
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
        "db.query" => TAINT_SQL,
        "os.exec" | "testing.run" => TAINT_SHELL,
        "write" | "fs.write" | "write_csv" | "open" | "create" | "regex.search_file" => TAINT_FS,
        "html.raw" => TAINT_HTML,
        _ => 0,
    }
}

fn is_weak_crypto_call(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "md4",
        "md5",
        "sha1",
        "des",
        "3des",
        "rc4",
        "ecb",
        "aes128ecb",
    ]
    .iter()
    .any(|w| lower == *w || lower.ends_with(&format!(".{w}")))
}

fn has_weak_crypto_arg(name: &str, args: &[(bool, Expr)]) -> bool {
    let lower = name.to_ascii_lowercase();
    if !(lower.contains("crypto") || lower.contains("hash") || lower.contains("cipher")) {
        return false;
    }
    args.iter().any(|(_, a)| {
        const_str_concat(a).is_some_and(|s| {
            let sl = s.to_ascii_lowercase();
            matches!(
                sl.as_str(),
                "md4" | "md5" | "sha1" | "sha-1" | "des" | "3des" | "rc4" | "ecb" | "aes128ecb"
            )
        })
    })
}

pub(super) fn is_io_or_wait_call(name: &str) -> bool {
    matches!(
        name,
        "print" | "read" | "read_lines" | "read_chunks" | "write" | "sleep" | "open" | "create"
    ) || name.starts_with("http.")
        || name.starts_with("db.")
        || name.starts_with("fs.")
        || name.starts_with("os.")
}
