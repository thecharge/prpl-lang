//! Direct ISO C11 synchronous code emitter (records, CSV loaders, functions,
//! schemata mutation hooks, statements, defers, and expressions).

use crate::{c_type, escape_c_str};
use prpl_check::{FieldInfo, RecordSchema, Ty};
use prpl_pir::{PirExpr, PirFn, PirPrintPart, PirStmt};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use std::fmt::Write as _;

pub(crate) fn emit_record_struct(
    out: &mut String,
    schema: &RecordSchema,
    packed: bool,
    align: Option<usize>,
) {
    let prefix = if packed {
        format!(
            "typedef struct __attribute__((packed)) prpl_rec_{} {{",
            schema.name
        )
    } else {
        format!("typedef struct prpl_rec_{} {{", schema.name)
    };
    let _ = writeln!(out, "{prefix}");
    for (idx, f) in schema.fields.iter().enumerate() {
        if idx == 0
            && let Some(al) = align
        {
            let _ = writeln!(out, "    _Alignas({al}) {} {};", c_type(&f.ty), f.name);
        } else {
            let _ = writeln!(out, "    {} {};", c_type(&f.ty), f.name);
        }
    }
    let _ = writeln!(out, "}} prpl_rec_{};\n", schema.name);

    let _ = writeln!(
        out,
        "typedef struct prpl_list_{0} {{\n    prpl_rec_{0} *items;\n    int64_t len;\n    int64_t cap;\n}} prpl_list_{0};\n",
        schema.name
    );
}

pub(crate) fn emit_csv_loader(out: &mut String, schema: &RecordSchema) {
    let name = &schema.name;
    let field_count = schema.fields.len();
    let _ = writeln!(
        out,
        "static bool prpl_load_csv_{name}(const char *path, prpl_list_{name} *out) {{"
    );
    out.push_str(
        "    out->items = NULL; out->len = 0; out->cap = 0;\n\
         #ifdef PRPL_WASM_NO_FS\n\
         \x20   (void)path; return false;\n\
         #else\n\
         \x20   FILE *fp = fopen(path, \"r\");\n\
         \x20   if (!fp) return false;\n\
         \x20   char buf[4096];\n\
         \x20   if (!fgets(buf, (int)sizeof(buf), fp)) { fclose(fp); return false; }\n\
         \x20   prpl_chomp(buf);\n",
    );
    let _ = writeln!(out, "    int col_idx[{field_count}];");
    let _ = writeln!(
        out,
        "    for (int i = 0; i < {field_count}; ++i) col_idx[i] = -1;"
    );
    out.push_str("    int c = 0;\n    char *tok = buf;\n");
    out.push_str("    if (!strncmp(tok, \"\\xef\\xbb\\xbf\", 3)) tok += 3;\n    while (tok) {\n");
    out.push_str("        char *comma = strchr(tok, ',');\n        if (comma) *comma = '\\0';\n");
    for (idx, f) in schema.fields.iter().enumerate() {
        let _ = writeln!(
            out,
            "        if (strcmp(tok, \"{}\") == 0) col_idx[{idx}] = c;",
            f.name
        );
    }
    out.push_str("        tok = comma ? comma + 1 : NULL;\n        c++;\n    }\n");

    out.push_str(
        "    while (fgets(buf, (int)sizeof(buf), fp)) {\n\
         \x20       prpl_chomp(buf);\n\
         \x20       if (buf[0] == '\\0') continue;\n\
         \x20       const char *cols[64];\n\
         \x20       int ncol = 0;\n\
         \x20       char *p = buf;\n\
         \x20       while (p && ncol < 64) {\n\
         \x20           char *comma = strchr(p, ',');\n\
         \x20           if (comma) *comma = '\\0';\n\
         \x20           cols[ncol++] = p;\n\
         \x20           p = comma ? comma + 1 : NULL;\n\
         \x20       }\n",
    );
    let _ = writeln!(out, "        prpl_rec_{name} row;");
    for (idx, f) in schema.fields.iter().enumerate() {
        emit_csv_field_parse(out, idx, f);
    }
    let _ = writeln!(
        out,
        "        if (out->len == out->cap) {{\n\
         \x20           int64_t ncap = out->cap == 0 ? 16 : out->cap * 2;\n\
         \x20           prpl_rec_{name} *nitems = (prpl_rec_{name} *)realloc(out->items, (size_t)ncap * sizeof(prpl_rec_{name}));\n\
         \x20           if (!nitems) {{ fclose(fp); return false; }}\n\
         \x20           out->items = nitems;\n\
         \x20           out->cap = ncap;\n\
         \x20       }}\n\
         \x20       out->items[out->len++] = row;\n\
         \x20   }}\n\
         \x20   fclose(fp);\n\
         \x20   return true;\n\
         #endif\n}}\n"
    );
}

fn emit_csv_field_parse(out: &mut String, idx: usize, f: &FieldInfo) {
    let fname = &f.name;
    match f.ty {
        Ty::Text => {
            if let Some(def) = &f.default_text {
                let esc = escape_c_str(def);
                let _ = writeln!(
                    out,
                    "        const char *raw_{idx} = (col_idx[{idx}] >= 0 && col_idx[{idx}] < ncol && cols[col_idx[{idx}]][0] != '\\0') ? cols[col_idx[{idx}]] : \"{esc}\";"
                );
            } else {
                let _ = writeln!(
                    out,
                    "        if (col_idx[{idx}] < 0 || col_idx[{idx}] >= ncol) {{ fclose(fp); return false; }}\n\
                     \x20       const char *raw_{idx} = cols[col_idx[{idx}]];"
                );
            }
            if let Some(lo) = f.min_bound {
                let _ = writeln!(
                    out,
                    "        if ((int64_t)prpl_utf8_len(raw_{idx}) < {lo}) {{ fclose(fp); return false; }}"
                );
            }
            if let Some(hi) = f.max_bound {
                let _ = writeln!(
                    out,
                    "        if ((int64_t)prpl_utf8_len(raw_{idx}) > {hi}) {{ fclose(fp); return false; }}"
                );
            }
            let _ = writeln!(out, "        row.{fname} = prpl_strdup(raw_{idx});");
        }
        Ty::Int => {
            if let Some(def) = f.default_int {
                let _ = writeln!(
                    out,
                    "        int64_t val_{idx} = {def};\n\
                     \x20       if (col_idx[{idx}] >= 0 && col_idx[{idx}] < ncol && cols[col_idx[{idx}]][0] != '\\0') {{\n\
                     \x20           char *endp = NULL;\n\
                     \x20           val_{idx} = strtoll(cols[col_idx[{idx}]], &endp, 10);\n\
                     \x20           if (!endp || *endp != '\\0') {{ fclose(fp); return false; }}\n\
                     \x20       }}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "        if (col_idx[{idx}] < 0 || col_idx[{idx}] >= ncol) {{ fclose(fp); return false; }}\n\
                     \x20       char *endp_{idx} = NULL;\n\
                     \x20       int64_t val_{idx} = strtoll(cols[col_idx[{idx}]], &endp_{idx}, 10);\n\
                     \x20       if (!endp_{idx} || *endp_{idx} != '\\0' || cols[col_idx[{idx}]][0] == '\\0') {{ fclose(fp); return false; }}"
                );
            }
            if let Some(lo) = f.min_bound {
                let _ = writeln!(
                    out,
                    "        if (val_{idx} < {lo}) {{ fclose(fp); return false; }}"
                );
            }
            if let Some(hi) = f.max_bound {
                let _ = writeln!(
                    out,
                    "        if (val_{idx} > {hi}) {{ fclose(fp); return false; }}"
                );
            }
            let _ = writeln!(out, "        row.{fname} = val_{idx};");
        }
        Ty::Float | Ty::Bool => emit_csv_scalar_parse(out, idx, f),
        _ => {
            let _ = writeln!(out, "        row.{fname} = 0;");
        }
    }
}

fn emit_csv_scalar_parse(out: &mut String, idx: usize, f: &FieldInfo) {
    let fname = &f.name;
    match f.ty {
        Ty::Float => {
            let _ = writeln!(
                out,
                "        if (col_idx[{idx}] < 0 || col_idx[{idx}] >= ncol) {{ fclose(fp); return false; }}\n\
                 \x20       char *endp_{idx} = NULL;\n\
                 \x20       double val_{idx} = strtod(cols[col_idx[{idx}]], &endp_{idx});\n\
                 \x20       if (!endp_{idx} || *endp_{idx} != '\\0' || cols[col_idx[{idx}]][0] == '\\0') {{ fclose(fp); return false; }}\n\
                 \x20       row.{fname} = val_{idx};"
            );
        }
        Ty::Bool => {
            let _ = writeln!(
                out,
                "        if (col_idx[{idx}] < 0 || col_idx[{idx}] >= ncol) {{ fclose(fp); return false; }}\n\
                 \x20       const char *bs_{idx} = cols[col_idx[{idx}]];\n\
                 \x20       row.{fname} = (strcmp(bs_{idx}, \"true\") == 0 || strcmp(bs_{idx}, \"1\") == 0);"
            );
        }
        _ => {}
    }
}

pub(crate) fn emit_fn_decl(out: &mut String, func: &PirFn) {
    emit_fn_header(out, func);
    let _ = writeln!(out, "    size_t _prpl_cd = prpl_call_enter(1);");
    emit_block_with_defers(out, &func.body, 1, &func.ret);
    out.push_str("    g_prpl_call_depth = _prpl_cd;\n}\n\n");
}

/// Share one exact C signature between declarations and all scalar definitions.
pub(crate) fn fn_signature(func: &PirFn) -> String {
    let ret = c_type(&func.ret);
    let params = if func.params.is_empty() {
        "void".to_owned()
    } else {
        func.params
            .iter()
            .map(|(n, t)| format!("{} prpl_v_{n}", c_type(t)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("static {ret} prpl_fn_{}({params})", func.name)
}

fn emit_fn_header(out: &mut String, func: &PirFn) {
    let _ = writeln!(out, "{} {{", fn_signature(func));
    for (name, _) in &func.params {
        let _ = writeln!(out, "    (void)prpl_v_{name};");
    }
}

pub(crate) fn emit_fn_decl_schemata(out: &mut String, func: &PirFn, mutant_id: &mut u32) {
    emit_fn_header(out, func);
    for stmt in &func.body {
        emit_stmt_schemata(out, stmt, 1, mutant_id);
    }
    out.push_str("}\n\n");
}

fn emit_stmt_schemata(out: &mut String, stmt: &PirStmt, indent: usize, mutant_id: &mut u32) {
    let pad = "    ".repeat(indent);
    match stmt {
        PirStmt::Return(Some(e)) => {
            let _ = writeln!(out, "{pad}return {};", emit_expr_schemata(e, mutant_id));
        }
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            let _ = writeln!(out, "{pad}if ({}) {{", emit_expr_schemata(cond, mutant_id));
            for s in then_body {
                emit_stmt_schemata(out, s, indent + 1, mutant_id);
            }
            if else_body.is_empty() {
                let _ = writeln!(out, "{pad}}}");
            } else {
                let _ = writeln!(out, "{pad}}} else {{");
                for s in else_body {
                    emit_stmt_schemata(out, s, indent + 1, mutant_id);
                }
                let _ = writeln!(out, "{pad}}}");
            }
        }
        other => emit_stmt(out, other, indent),
    }
}

fn emit_expr_schemata(expr: &PirExpr, mutant_id: &mut u32) -> String {
    if let PirExpr::Binary {
        op,
        left,
        right,
        ty,
        line,
    } = expr
    {
        let l = emit_expr_schemata(left, mutant_id);
        let r = emit_expr_schemata(right, mutant_id);
        let id = *mutant_id;
        *mutant_id += 1;
        if *ty == Ty::Int {
            return match op {
                BinOp::Add => format!(
                    "(prpl_active_mutant_id() == {id} ? prpl_sub_i64({l}, {r}, {line}) : prpl_add_i64({l}, {r}, {line}))"
                ),
                BinOp::Sub => format!(
                    "(prpl_active_mutant_id() == {id} ? prpl_add_i64({l}, {r}, {line}) : prpl_sub_i64({l}, {r}, {line}))"
                ),
                _ => emit_expr(expr),
            };
        }
        if *op == BinOp::Eq {
            return format!(
                "(prpl_active_mutant_id() == {id} ? (({l}) != ({r})) : (({l}) == ({r})))"
            );
        }
    }
    emit_expr(expr)
}

pub(crate) fn emit_block_with_defers(
    out: &mut String,
    stmts: &[PirStmt],
    indent: usize,
    ret_ty: &Ty,
) {
    emit_block_with_outer_defers(out, stmts, indent, ret_ty, &[]);
}

fn emit_block_with_outer_defers(
    out: &mut String,
    stmts: &[PirStmt],
    indent: usize,
    ret_ty: &Ty,
    outer_defers: &[&PirExpr],
) {
    let mut defers: Vec<&PirExpr> = outer_defers.to_vec();
    let mut local_defers: Vec<&PirExpr> = Vec::new();
    let pad = "    ".repeat(indent);
    for stmt in stmts {
        match stmt {
            PirStmt::Defer(e) => {
                defers.push(e);
                local_defers.push(e);
            }
            PirStmt::Return(val) => {
                if let Some(e) = val {
                    if defers.is_empty()
                        && let PirExpr::Call { callee, args, .. } = e
                        && !crate::emit_val::helpers::is_known_c11_builtin(callee)
                        && callee != "print"
                    {
                        let mut tmps = Vec::with_capacity(args.len());
                        for (idx, arg) in args.iter().enumerate() {
                            let t = format!("_tco_{idx}");
                            let _ = writeln!(out, "{pad}__auto_type {t} = ({});", emit_expr(arg));
                            tmps.push(t);
                        }
                        let _ = writeln!(out, "{pad}g_prpl_call_depth = _prpl_cd;");
                        let _ = writeln!(out, "{pad}return prpl_fn_{callee}({});", tmps.join(", "));
                    } else {
                        let _ = writeln!(
                            out,
                            "{pad}{} _prpl_ret = ({});",
                            c_type(ret_ty),
                            emit_expr(e)
                        );
                        emit_defer_calls(out, &pad, &defers);
                        let _ = writeln!(out, "{pad}g_prpl_call_depth = _prpl_cd;");
                        let _ = writeln!(out, "{pad}return _prpl_ret;");
                    }
                } else {
                    emit_defer_calls(out, &pad, &defers);
                    let _ = writeln!(out, "{pad}g_prpl_call_depth = _prpl_cd;");
                    let _ = writeln!(out, "{pad}return;");
                }
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => emit_if_with_defers(
                out,
                &pad,
                cond,
                (then_body, else_body),
                indent,
                DeferCtx {
                    ret_ty,
                    outer_defers: &defers,
                },
            ),
            other => emit_stmt(out, other, indent),
        }
    }
    if !stmts.iter().any(|s| matches!(s, PirStmt::Return(_))) {
        emit_defer_calls(out, &pad, &local_defers);
    }
}

fn emit_defer_calls(out: &mut String, pad: &str, defers: &[&PirExpr]) {
    for expr in defers.iter().rev() {
        if let PirExpr::Call { callee, args, .. } = expr
            && callee == "print"
            && let Some(PirExpr::Text(s)) = args.first()
        {
            let _ = writeln!(out, "{pad}puts(\"{}\");", escape_c_str(s));
        } else {
            let _ = writeln!(out, "{pad}(void)({});", emit_expr(expr));
        }
    }
}

fn emit_stmt(out: &mut String, stmt: &PirStmt, indent: usize) {
    let pad = "    ".repeat(indent);
    match stmt {
        PirStmt::Let {
            name, ty, value, ..
        } => {
            if name == "_" {
                let _ = writeln!(out, "{pad}(void)({});", emit_expr(value));
            } else {
                let _ = writeln!(
                    out,
                    "{pad}{} prpl_v_{name} = {};",
                    c_type(ty),
                    emit_expr(value)
                );
            }
        }
        PirStmt::LoadCsv {
            var_name,
            record_name,
            path,
            exit_msg,
        } => emit_load_csv(out, &pad, var_name, record_name, path, exit_msg),
        PirStmt::Assign {
            name,
            op,
            value,
            ty,
            line,
        } => emit_assign(out, &pad, name, *op, value, ty, *line),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => emit_if(out, &pad, cond, then_body, else_body, indent),
        PirStmt::ForRange {
            var,
            start,
            end,
            inclusive,
            body,
        }
        | PirStmt::CapFor {
            var,
            start,
            end,
            inclusive,
            body,
            ..
        } => emit_for_range(out, &pad, var, (start, end, *inclusive), body, indent),
        PirStmt::ForRecordList {
            var,
            record_name,
            list_var,
            body,
        } => emit_for_record_list(out, &pad, var, record_name, list_var, body, indent),
        PirStmt::While { cond, body } => {
            let _ = writeln!(out, "{pad}while ((bool)({})) {{", emit_expr(cond));
            emit_block_with_defers(out, body, indent + 1, &Ty::Int);
            let _ = writeln!(out, "{pad}}}");
        }
        PirStmt::Forever { body } => {
            let _ = writeln!(out, "{pad}for (;;) {{");
            emit_block_with_defers(out, body, indent + 1, &Ty::Int);
            let _ = writeln!(out, "{pad}}}");
        }
        PirStmt::Skip => {
            let _ = writeln!(out, "{pad}continue;");
        }
        PirStmt::Stop => {
            let _ = writeln!(out, "{pad}break;");
        }
        PirStmt::MemLimit { body, .. } => {
            let _ = writeln!(out, "{pad}{{");
            emit_block_with_defers(out, body, indent + 1, &Ty::Int);
            let _ = writeln!(out, "{pad}}}");
        }
        PirStmt::Defer(_) | PirStmt::Yield(_) => {}
        other => emit_control_stmt(out, &pad, other),
    }
}

fn emit_control_stmt(out: &mut String, pad: &str, stmt: &PirStmt) {
    match stmt {
        PirStmt::Return(val) => {
            if let Some(e) = val {
                let _ = writeln!(out, "{pad}return {};", emit_expr(e));
            } else {
                let _ = writeln!(out, "{pad}return;");
            }
        }
        PirStmt::Print(parts) => emit_print(out, pad, parts),
        PirStmt::Assert {
            cond,
            message,
            line,
        } => {
            let PirExpr::Text(message) = message else {
                unreachable!("dynamic assertions use the value emitter")
            };
            let _ = writeln!(
                out,
                "{pad}if (!({})) prpl_fault(PRPL_CODE_F001, \"{}\", {line});",
                emit_expr(cond),
                escape_c_str(message)
            );
        }
        PirStmt::Exit(msg) => {
            if let Some(m) = msg {
                let _ = writeln!(out, "{pad}fprintf(stderr, \"%s\\n\", {});", emit_expr(m));
                let _ = writeln!(out, "{pad}exit(1);");
            } else {
                let _ = writeln!(out, "{pad}exit(0);");
            }
        }
        PirStmt::Expr(e) => {
            let _ = writeln!(out, "{pad}(void)({});", emit_expr(e));
        }
        PirStmt::Let { .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::Assign { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::If { .. }
        | PirStmt::ForRange { .. }
        | PirStmt::ForRecordList { .. }
        | PirStmt::ForEach { .. }
        | PirStmt::While { .. }
        | PirStmt::Forever { .. }
        | PirStmt::CapFor { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Defer(_)
        | PirStmt::Yield(_)
        | PirStmt::MemLimit { .. } => {}
    }
}

fn emit_load_csv(
    out: &mut String,
    pad: &str,
    var_name: &str,
    record_name: &str,
    path: &str,
    exit_msg: &str,
) {
    let _ = writeln!(out, "{pad}prpl_list_{record_name} prpl_v_{var_name};");
    let _ = writeln!(
        out,
        "{pad}if (!prpl_load_csv_{record_name}(\"{}\", &prpl_v_{var_name})) {{",
        escape_c_str(path)
    );
    let _ = writeln!(
        out,
        "{pad}    fprintf(stderr, \"%s\\n\", \"{}\");",
        escape_c_str(exit_msg)
    );
    let _ = writeln!(out, "{pad}    exit(1);");
    let _ = writeln!(out, "{pad}}}");
}

fn emit_assign(
    out: &mut String,
    pad: &str,
    name: &str,
    op: AssignOp,
    value: &PirExpr,
    ty: &Ty,
    line: usize,
) {
    emit_scalar_assignment(
        out,
        pad,
        &format!("prpl_v_{name}"),
        op,
        &emit_expr(value),
        !matches!(ty, Ty::Float),
        line,
    );
}

pub(crate) fn emit_scalar_assignment(
    out: &mut String,
    pad: &str,
    dest: &str,
    op: AssignOp,
    rhs: &str,
    integer: bool,
    line: usize,
) {
    if let Some(binary) = op.binary() {
        if integer && let Some(expr) = checked_binary_i64(binary, dest, rhs, line) {
            let _ = writeln!(out, "{pad}{dest} = {expr};");
            return;
        }
        if let Some(symbol) = c_infix_symbol(binary) {
            let _ = writeln!(out, "{pad}{dest} {symbol}= {rhs};");
            return;
        }
    }
    let _ = writeln!(out, "{pad}{dest} = {rhs};");
}

#[derive(Clone, Copy)]
struct DeferCtx<'a> {
    ret_ty: &'a Ty,
    outer_defers: &'a [&'a PirExpr],
}

fn emit_if_with_defers(
    out: &mut String,
    pad: &str,
    cond: &PirExpr,
    (then_body, else_body): (&[PirStmt], &[PirStmt]),
    indent: usize,
    ctx: DeferCtx<'_>,
) {
    let _ = writeln!(out, "{pad}if ((bool)({})) {{", emit_expr(cond));
    emit_block_with_outer_defers(out, then_body, indent + 1, ctx.ret_ty, ctx.outer_defers);
    if else_body.is_empty() {
        let _ = writeln!(out, "{pad}}}");
    } else {
        let _ = writeln!(out, "{pad}}} else {{");
        emit_block_with_outer_defers(out, else_body, indent + 1, ctx.ret_ty, ctx.outer_defers);
        let _ = writeln!(out, "{pad}}}");
    }
}

fn emit_if(
    out: &mut String,
    pad: &str,
    cond: &PirExpr,
    then_body: &[PirStmt],
    else_body: &[PirStmt],
    indent: usize,
) {
    emit_if_with_defers(
        out,
        pad,
        cond,
        (then_body, else_body),
        indent,
        DeferCtx {
            ret_ty: &Ty::Int,
            outer_defers: &[],
        },
    );
}

fn emit_for_range(
    out: &mut String,
    pad: &str,
    var: &str,
    (start, end, inclusive): (&PirExpr, &PirExpr, bool),
    body: &[PirStmt],
    indent: usize,
) {
    let head = crate::range::header(
        &format!("prpl_v_{var}"),
        &emit_expr(start),
        &emit_expr(end),
        inclusive,
        "",
    );
    let _ = writeln!(out, "{pad}{head}");
    for s in body {
        emit_stmt(out, s, indent + 1);
    }
    let _ = writeln!(out, "{pad}}}");
}

fn emit_for_record_list(
    out: &mut String,
    pad: &str,
    var: &str,
    record_name: &str,
    list_var: &str,
    body: &[PirStmt],
    indent: usize,
) {
    let _ = writeln!(
        out,
        "{pad}for (int64_t prpl_i_{var} = 0; prpl_i_{var} < prpl_v_{list_var}.len; ++prpl_i_{var}) {{"
    );
    let _ = writeln!(
        out,
        "{pad}    prpl_rec_{record_name} prpl_v_{var} = prpl_v_{list_var}.items[prpl_i_{var}];"
    );
    for s in body {
        emit_stmt(out, s, indent + 1);
    }
    let _ = writeln!(out, "{pad}}}");
}

fn emit_print(out: &mut String, pad: &str, parts: &[PirPrintPart]) {
    for part in parts {
        match part {
            PirPrintPart::Lit(s) => {
                let _ = writeln!(out, "{pad}fputs(\"{}\", stdout);", escape_c_str(s));
            }
            PirPrintPart::Expr(e, ty) => match ty {
                Ty::Text => {
                    let _ = writeln!(out, "{pad}fputs({}, stdout);", emit_expr(e));
                }
                Ty::Float => {
                    let _ = writeln!(out, "{pad}printf(\"%g\", {});", emit_expr(e));
                }
                Ty::Bool => {
                    let _ = writeln!(
                        out,
                        "{pad}fputs(({}) ? \"true\" : \"false\", stdout);",
                        emit_expr(e)
                    );
                }
                _ => {
                    let _ = writeln!(
                        out,
                        "{pad}printf(\"%\" PRId64, (int64_t)({}));",
                        emit_expr(e)
                    );
                }
            },
        }
    }
    let _ = writeln!(out, "{pad}putchar('\\n');");
}

pub(crate) fn emit_expr(expr: &PirExpr) -> String {
    emit_expr_with_prefix(expr, "prpl_v_")
}

pub(crate) fn emit_expr_with_prefix(expr: &PirExpr, var_prefix: &str) -> String {
    match expr {
        PirExpr::Word { .. } => unreachable!("wide integers require the value emitter"),
        PirExpr::Int(v) => crate::emit_val_ext::integer_literal(*v),
        PirExpr::Float(v) | PirExpr::Quantity { value: v, .. } => format!("{v:?}"),
        PirExpr::Decimal(_) => "0.0".to_owned(),
        PirExpr::Bool(b) => b.to_string(),
        PirExpr::Text(s) => format!("\"{}\"", escape_c_str(s)),
        PirExpr::Unary { op, expr, line } => emit_unary_with_prefix(*op, expr, var_prefix, *line),
        PirExpr::Binary {
            op,
            left,
            right,
            ty,
            line,
        } => emit_binary_expr(*op, left, right, ty, *line, var_prefix),
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => format!(
            "(({}) ? ({}) : ({}))",
            emit_expr_with_prefix(cond, var_prefix),
            emit_expr_with_prefix(then_expr, var_prefix),
            emit_expr_with_prefix(else_expr, var_prefix)
        ),
        PirExpr::Call {
            callee, args, line, ..
        } => emit_call_expr(callee, args, var_prefix, *line),
        PirExpr::MethodCall {
            method: callee,
            args,
            ..
        } => emit_call_expr(callee, args, var_prefix, 0),
        PirExpr::OrElse { left: expr, .. }
        | PirExpr::As { expr, .. }
        | PirExpr::CheckRange { expr, .. } => emit_expr_with_prefix(expr, var_prefix),
        PirExpr::Is { expr, .. } => format!("(({}) != 0)", emit_expr_with_prefix(expr, var_prefix)),
        PirExpr::Var(..)
        | PirExpr::Field { .. }
        | PirExpr::ListLen(_)
        | PirExpr::Index { .. }
        | PirExpr::FieldExpr { .. } => emit_access_expr(expr, var_prefix),
        PirExpr::Null
        | PirExpr::Format(_)
        | PirExpr::List { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::Range { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Slice { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread(_)
        | PirExpr::ForExpr(..) => "INT64_C(0)".to_owned(),
    }
}

fn emit_access_expr(expr: &PirExpr, var_prefix: &str) -> String {
    match expr {
        PirExpr::Var(name, _) => format!("{var_prefix}{name}"),
        PirExpr::Field { base, field, .. } => format!("{var_prefix}{base}.{field}"),
        PirExpr::ListLen(list_var) => format!("{var_prefix}{list_var}.len"),
        PirExpr::Index {
            base, index, line, ..
        } => format!(
            "{}.items[prpl_check_idx({}, {}.len, {line})]",
            emit_expr_with_prefix(base, var_prefix),
            emit_expr_with_prefix(index, var_prefix),
            emit_expr_with_prefix(base, var_prefix)
        ),

        PirExpr::FieldExpr { base, field, .. } => {
            format!("({}).{field}", emit_expr_with_prefix(base, var_prefix))
        }
        _ => unreachable!(),
    }
}

fn emit_binary_expr(
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    ty: &Ty,
    line: usize,
    var_prefix: &str,
) -> String {
    let l = emit_expr_with_prefix(left, var_prefix);
    let r = emit_expr_with_prefix(right, var_prefix);
    if left.is_text() || right.is_text() {
        // Standalone scalar fragments can only compare C strings. Full PRPL
        // text operations use the length-aware value emitter.
        return match op {
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let cmp = c_infix_symbol(op).expect("comparison");
                format!("(strcmp({l}, {r}) {cmp} 0)")
            }
            _ => unreachable!("text operation requires the value emitter"),
        };
    }
    let is_float = *ty == Ty::Float
        || matches!(
            left,
            PirExpr::Float(_) | PirExpr::Var(_, Ty::Float) | PirExpr::Field { ty: Ty::Float, .. }
        )
        || matches!(
            right,
            PirExpr::Float(_) | PirExpr::Var(_, Ty::Float) | PirExpr::Field { ty: Ty::Float, .. }
        );
    let is_int = !is_float
        && (*ty == Ty::Int
            || matches!(
                left,
                PirExpr::Int(_) | PirExpr::Var(_, Ty::Int) | PirExpr::Field { ty: Ty::Int, .. }
            )
            || matches!(
                right,
                PirExpr::Int(_) | PirExpr::Var(_, Ty::Int) | PirExpr::Field { ty: Ty::Int, .. }
            ));
    if (is_int || matches!(op, BinOp::Bit(_)))
        && let Some(expr) = checked_binary_i64(op, &l, &r, line)
    {
        return expr;
    }
    if op == BinOp::Rem {
        return format!(
            "(((double)({r}) == 0.0) ? (prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, {line}), 0.0) : fmod((double)({l}), (double)({r})))"
        );
    }
    let Some(sym) = c_infix_symbol(op) else {
        return format!("pow((double)({l}), (double)({r}))");
    };
    format!("(({l}) {sym} ({r}))")
}

pub(crate) fn bit_symbol(bit: prpl_syntax::bitwise::BitOp) -> &'static str {
    use prpl_syntax::bitwise::BitOp;
    match bit {
        BitOp::And => "PRPL_AND",
        BitOp::Or => "PRPL_OR",
        BitOp::Xor => "PRPL_XOR",
        BitOp::Shl | BitOp::LimitedLeft(_) => "PRPL_SHL",
        BitOp::Shr | BitOp::LimitedRight(_) => "PRPL_SHR",
        BitOp::Ushr | BitOp::LimitedLogical(_) => "PRPL_USHR",
    }
}

pub(crate) fn checked_binary_i64(op: BinOp, l: &str, r: &str, line: usize) -> Option<String> {
    let name = match op {
        BinOp::Add => "prpl_add_i64",
        BinOp::Sub => "prpl_sub_i64",
        BinOp::Mul => "prpl_mul_i64",
        BinOp::Div => "prpl_div_i64",
        BinOp::Rem => "prpl_rem_i64",
        BinOp::Pow => "prpl_pow_i64",
        BinOp::Bit(bit) => {
            return Some(format!(
                "prpl_bit_i64({l}, {r}, {}, {}, {line})",
                bit_symbol(bit),
                bit.limit()
            ));
        }
        _ => return None,
    };
    Some(format!("{name}({l}, {r}, {line})"))
}

pub(crate) const fn c_infix_symbol(op: BinOp) -> Option<&'static str> {
    Some(match op {
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::And => "&&",
        BinOp::Or => "||",
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        BinOp::Pow | BinOp::Bit(_) => return None,
    })
}

fn emit_call_expr(callee: &str, args: &[PirExpr], var_prefix: &str, line: usize) -> String {
    if callee == "div" && args.len() == 2 {
        return format!(
            "prpl_div_i64({}, {}, {line})",
            emit_expr_with_prefix(&args[0], var_prefix),
            emit_expr_with_prefix(&args[1], var_prefix)
        );
    }
    if callee == "abs" && args.len() == 1 {
        return format!(
            "prpl_abs_i64({}, {line})",
            emit_expr_with_prefix(&args[0], var_prefix)
        );
    }
    if callee == "print"
        && let Some(PirExpr::Text(s)) = args.first()
    {
        return format!("puts(\"{}\")", escape_c_str(s));
    }
    let rendered = args
        .iter()
        .map(|a| emit_expr_with_prefix(a, var_prefix))
        .collect::<Vec<_>>()
        .join(", ");
    format!("prpl_fn_{callee}({rendered})")
}

fn emit_unary_with_prefix(op: UnaryOp, expr: &PirExpr, var_prefix: &str, line: usize) -> String {
    match op {
        UnaryOp::Neg => {
            let inner = emit_expr_with_prefix(expr, var_prefix);
            if matches!(
                expr,
                PirExpr::Float(_)
                    | PirExpr::Quantity { .. }
                    | PirExpr::Var(_, Ty::Float)
                    | PirExpr::Binary { ty: Ty::Float, .. }
            ) {
                format!("(-({inner}))")
            } else {
                format!("prpl_neg_i64(({inner}), {line})")
            }
        }
        UnaryOp::Not => format!("(!({}))", emit_expr_with_prefix(expr, var_prefix)),
        UnaryOp::Complement => format!(
            "prpl_pattern(~(uint64_t)({}))",
            emit_expr_with_prefix(expr, var_prefix)
        ),
    }
}

#[cfg(test)]
mod tests;

#[test]
fn checked_arithmetic_uses_operand_and_result_types() {
    let a = PirExpr::Var("a".into(), Ty::Unknown);
    let b = PirExpr::Var("b".into(), Ty::Unknown);
    for (lhs, rhs, ty, checked) in [
        (&a, &b, Ty::Int, true),
        (&PirExpr::Int(7), &b, Ty::Unknown, true),
        (&a, &PirExpr::Int(5), Ty::Unknown, true),
        (&a, &b, Ty::Float, false),
    ] {
        let c = emit_binary_expr(BinOp::Add, lhs, rhs, &ty, 0, "");
        assert_eq!(c.starts_with("prpl_add_i64("), checked, "{c}");
    }
}
