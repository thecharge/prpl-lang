//! C calling conventions for PRPL parameters, including writable slots.
use super::{PirExpr, PirFn, PirPrintPart, PirStmt, ValEmitter, c_fn_ident};
use prpl_pir::visit::{self, Visitor};
use std::fmt::Write as _;

// Only omitted arguments need a supplied count. An explicit null is a value.
fn slots(f: &PirFn) -> impl Iterator<Item = (&'static str, String)> + '_ {
    let count = f
        .param_defaults
        .iter()
        .any(Option::is_some)
        .then(|| ("int ", "_argc".to_owned()));
    count.into_iter().chain(
        f.params
            .iter()
            .zip(&f.mut_params)
            .map(|((name, _), writable)| {
                if *writable {
                    ("volatile prpl_val_t *", format!("prpl_p_{name}"))
                } else {
                    ("prpl_val_t ", format!("prpl_v_{name}"))
                }
            }),
    )
}

pub(super) fn mutable_parameters(f: &PirFn) -> String {
    slots(f)
        .map(|(ty, name)| format!("{ty}{name}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn forwarded_arguments(f: &PirFn) -> Vec<String> {
    slots(f).map(|(_, name)| name).collect()
}

enum Part<'a> {
    Text(&'a str),
    Expr(&'a PirExpr),
}

// Only a write through a mutable parameter or an assignment in a nested
// block can change the caller's value during evaluation of a sibling operand.
struct Writes<'a, 'b>(&'a ValEmitter<'b>);

impl Visitor for Writes<'_, '_> {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        if let PirExpr::Call { callee, .. } = expr
            && self.0.mut_functions.contains_key(callee)
        {
            return Err(());
        }
        visit::walk_expr(self, expr)
    }

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        if matches!(stmt, PirStmt::Assign { .. } | PirStmt::AssignTarget { .. }) {
            return Err(());
        }
        visit::walk_stmt(self, stmt)
    }
}

pub(super) fn needs_member_names(schema: &prpl_check::RecordSchema) -> bool {
    schema.fields.iter().any(|field| {
        let name = &field.name;
        !name.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic())
            || name
                .bytes()
                .any(|b| b != b'_' && !b.is_ascii_alphanumeric())
            || matches!(
                name.as_str(),
                "auto"
                    | "break"
                    | "case"
                    | "char"
                    | "const"
                    | "continue"
                    | "default"
                    | "do"
                    | "double"
                    | "else"
                    | "enum"
                    | "extern"
                    | "float"
                    | "for"
                    | "goto"
                    | "if"
                    | "inline"
                    | "int"
                    | "long"
                    | "register"
                    | "restrict"
                    | "return"
                    | "short"
                    | "signed"
                    | "sizeof"
                    | "static"
                    | "struct"
                    | "switch"
                    | "typedef"
                    | "union"
                    | "unsigned"
                    | "void"
                    | "volatile"
                    | "while"
                    | "bool"
                    | "true"
                    | "false"
                    | "NULL"
                    | "stdin"
                    | "stdout"
                    | "stderr"
                    | "errno"
            )
    })
}

pub(super) fn outer_self_push_item<'a>(name: &str, value: &'a PirExpr) -> Option<&'a PirExpr> {
    let PirExpr::MethodCall {
        receiver,
        method,
        args,
        ..
    } = value
    else {
        return None;
    };
    let PirExpr::Var(base, prpl_check::Ty::List(elem)) = receiver.as_ref() else {
        return None;
    };
    let [item] = args.as_slice() else {
        return None;
    };
    let elem_is_scalar = matches!(
        elem.as_ref(),
        prpl_check::Ty::Int | prpl_check::Ty::Float | prpl_check::Ty::Bool
    );
    let item_is_scalar = matches!(
        item,
        PirExpr::Int(_)
            | PirExpr::Float(_)
            | PirExpr::Bool(_)
            | PirExpr::Var(
                _,
                prpl_check::Ty::Int | prpl_check::Ty::Float | prpl_check::Ty::Bool
            )
    );
    if !elem_is_scalar && !item_is_scalar {
        return None;
    }
    (method == "push" && base == name && !matches!(item, PirExpr::Spread(_))).then_some(item)
}

fn root_var_name(expr: &PirExpr) -> Option<&str> {
    match expr {
        PirExpr::Var(name, _) | PirExpr::Field { base: name, .. } => Some(name.as_str()),
        PirExpr::Index { base, .. } => root_var_name(base),
        _ => None,
    }
}

struct WritesVar<'a, 'b> {
    emitter: &'a ValEmitter<'b>,
    target: &'a str,
}

impl Visitor for WritesVar<'_, '_> {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Call { callee, args, .. } => {
                if let Some(mut_fn) = self.emitter.mut_functions.get(callee) {
                    for (arg, &is_mut) in args.iter().zip(mut_fn.mut_params.iter()) {
                        if is_mut && root_var_name(arg).is_none_or(|root| root == self.target) {
                            return Err(());
                        }
                    }
                }
            }
            PirExpr::IndirectCall { .. } => return Err(()),
            PirExpr::Int(_)
            | PirExpr::Word { .. }
            | PirExpr::Float(_)
            | PirExpr::Decimal(_)
            | PirExpr::Bool(_)
            | PirExpr::Null
            | PirExpr::Text(_)
            | PirExpr::Format(_)
            | PirExpr::Var(_, _)
            | PirExpr::List { .. }
            | PirExpr::RecordLit { .. }
            | PirExpr::CheckContract { .. }
            | PirExpr::CheckRecord { .. }
            | PirExpr::Ternary { .. }
            | PirExpr::Range { .. }
            | PirExpr::Field { .. }
            | PirExpr::FieldExpr { .. }
            | PirExpr::ListLen(_)
            | PirExpr::Unary { .. }
            | PirExpr::Binary { .. }
            | PirExpr::MethodCall { .. }
            | PirExpr::Index { .. }
            | PirExpr::Slice { .. }
            | PirExpr::As { .. }
            | PirExpr::Quantity { .. }
            | PirExpr::CheckRange { .. }
            | PirExpr::Is { .. }
            | PirExpr::OrElse { .. }
            | PirExpr::Lambda { .. }
            | PirExpr::Spread(_)
            | PirExpr::ForExpr(_, _) => {}
        }
        visit::walk_expr(self, expr)
    }

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::Assign { name, .. } if name == self.target => return Err(()),
            PirStmt::AssignTarget { target, .. }
                if root_var_name(target).is_none_or(|root| root == self.target) =>
            {
                return Err(());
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
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
        visit::walk_stmt(self, stmt)
    }
}

impl ValEmitter<'_> {
    pub(super) fn may_write(&self, expr: &PirExpr) -> bool {
        Writes(self).expr(expr).is_err()
    }

    pub(super) fn may_write_var(&self, expr: &PirExpr, var: &str) -> bool {
        WritesVar {
            emitter: self,
            target: var,
        }
        .expr(expr)
        .is_err()
    }

    // ISO C leaves operand evaluation order unspecified. Force the earlier
    // value before a later call or fault and preserve its storage on a write.
    pub(super) fn emit_first(
        &mut self,
        out: &mut String,
        pad: &str,
        expr: &PirExpr,
        rest: &[PirExpr],
    ) -> String {
        let value = self.emit_expr(out, expr, pad);
        if rest.is_empty()
            || rest.iter().all(|other| {
                matches!(
                    other,
                    PirExpr::Int(_)
                        | PirExpr::Float(_)
                        | PirExpr::Bool(_)
                        | PirExpr::Null
                        | PirExpr::Text(_)
                ) || (matches!(other, PirExpr::Var(..)) && !self.may_write(expr))
            })
        {
            return value;
        }
        let name = self.fresh("left");
        let save = if let PirExpr::Var(var, _) = expr {
            rest.iter().any(|other| self.may_write_var(other, var))
        } else {
            rest.iter().any(|other| self.may_write(other))
        };
        let snapshot = if save {
            format!("pv_share({value})")
        } else {
            value
        };
        let _ = writeln!(out, "{pad}prpl_val_t {name} = {snapshot};");
        name
    }

    fn sequence(&mut self, out: &mut String, pad: &str, parts: &[Part<'_>]) -> String {
        let array = self.fresh("argv");
        let count = parts.len();
        let _ = writeln!(out, "{pad}prpl_val_t {array}[{count}];");
        let last_write = parts
            .iter()
            .rposition(|p| matches!(p, Part::Expr(e) if self.may_write(e)))
            .unwrap_or(0);
        for (i, part) in parts.iter().enumerate() {
            let item = match part {
                Part::Text(text) => super::text_literal(text),
                Part::Expr(e) => self.emit_expr(out, e, pad),
            };
            if i < last_write {
                let _ = writeln!(out, "{pad}{array}[{i}] = pv_share({item});");
            } else {
                let _ = writeln!(out, "{pad}{array}[{i}] = {item};");
            }
        }
        array
    }

    pub(super) fn emit_arg_list(
        &mut self,
        out: &mut String,
        pad: &str,
        args: &[PirExpr],
    ) -> (String, String) {
        if args.is_empty() {
            return ("0".to_owned(), "NULL".to_owned());
        }
        if args.iter().any(|a| matches!(a, PirExpr::Spread(_))) {
            let lv = self.emit_argument_list(out, pad, args);
            return (
                format!("(int){lv}.as.list->len"),
                format!("pv_list_items({lv}.as.list)"),
            );
        }
        let parts: Vec<_> = args.iter().map(Part::Expr).collect();
        (args.len().to_string(), self.sequence(out, pad, &parts))
    }

    pub(super) fn emit_print_parts(
        &mut self,
        out: &mut String,
        pad: &str,
        parts: &[PirPrintPart],
    ) -> (usize, String) {
        if parts.is_empty() {
            return (0, "NULL".to_owned());
        }
        let inputs: Vec<_> = parts
            .iter()
            .map(|p| match p {
                PirPrintPart::Lit(s) => Part::Text(s),
                PirPrintPart::Expr(e, _) => Part::Expr(e),
            })
            .collect();
        (parts.len(), self.sequence(out, pad, &inputs))
    }

    pub(super) fn bind_arguments(&mut self, out: &mut String, f: &PirFn) {
        let direct = f.mut_params.iter().any(|m| *m);
        if !direct {
            out.push_str("    (void)_env; (void)_argc; (void)_argv;\n");
        }
        for (index, (name, _)) in f.params.iter().enumerate() {
            if direct {
                if f.mut_params[index] {
                    self.mut_ref_vars.insert(name.clone());
                }
            } else if f.has_rest_param && index + 1 == f.params.len() {
                let _ = writeln!(out, "    prpl_val_t prpl_v_{name} = pv_list_new();");
                let _ = writeln!(
                    out,
                    "    for (int _ri = {index}; _ri < _argc; ++_ri) pv_list_push_mut(prpl_v_{name}.as.list, _argv[_ri]);"
                );
            } else {
                let readonly = f
                    .markers
                    .readonly_params
                    .get(index)
                    .copied()
                    .unwrap_or(false);
                if readonly {
                    let _ = writeln!(
                        out,
                        "    prpl_val_t prpl_v_{name} = ({index} < _argc) ? _argv[{index}] : pv_null();"
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "    prpl_val_t prpl_v_{name} = ({index} < _argc) ? pv_share(_argv[{index}]) : pv_null();"
                    );
                }
                let _ = writeln!(out, "    (void)prpl_v_{name};");
            }
            self.local_vars[0].insert(name.clone());
        }
    }

    // Bind one parameter completely before evaluating the next default. For
    // generators this runs only on entry into a fresh traversal.
    pub(crate) fn emit_parameter_setup(&mut self, out: &mut String, f: &PirFn, argc: &str) {
        let checks = self.emit_array_signature(out, f);
        let mut start = 0;
        for (index, (name, _)) in f.params.iter().enumerate() {
            if let Some(default) = &f.param_defaults[index] {
                let _ = writeln!(out, "    if ({argc} <= {index}) {{");
                let value = self.emit_expr(out, default, "        ");
                let _ = writeln!(out, "        {} = {value};", self.var_ref(name));
                out.push_str("    }\n");
            }
            if let Some(check) = checks.get(&index) {
                out.push_str(check);
            }
            let end = f.param_setup_ends[index];
            for stmt in &f.body[start..end] {
                self.emit_stmt(out, stmt, 1, true);
            }
            if end != start || f.param_defaults[index].is_some() || checks.contains_key(&index) {
                if f.is_generator {
                    Self::emit_fault_jump(out, "    ", crate::emit_coro::FAULT_EXIT);
                } else {
                    out.push_str("#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n    if (g_prpl_in_fault) return pv_null();\n#endif\n");
                }
            }
            start = end;
        }
        if f.is_generator {
            self.result_array = None;
        }
    }

    pub(super) fn emit_argument_list(
        &mut self,
        out: &mut String,
        pad: &str,
        args: &[PirExpr],
    ) -> String {
        let list = self.fresh("args");
        let _ = writeln!(out, "{pad}prpl_val_t {list} = pv_list_new();");
        for arg in args {
            let (operation, value) = match arg {
                PirExpr::Spread(inner) => ("pv_list_spread_mut", inner.as_ref()),
                other => ("pv_list_push_mut", other),
            };
            let item = self.emit_expr(out, value, pad);
            let _ = writeln!(out, "{pad}{operation}({list}.as.list, {item});");
        }
        list
    }

    pub(super) fn emit_mut_call(
        &mut self,
        out: &mut String,
        pad: &str,
        f: &PirFn,
        args: &[PirExpr],
    ) -> String {
        let mut rendered = Vec::with_capacity(f.params.len() + 1);
        if f.param_defaults.iter().any(Option::is_some) {
            rendered.push(args.len().to_string());
        }
        for (i, writable) in f.mut_params.iter().enumerate() {
            if f.has_rest_param && i + 1 == f.params.len() {
                rendered.push(self.emit_argument_list(out, pad, args.get(i..).unwrap_or_default()));
            } else if let Some(arg) = args.get(i) {
                if *writable && let PirExpr::Var(name, _) = arg {
                    rendered.push(format!("&({})", self.var_ref(name)));
                } else {
                    // Evaluate each argument before any side effects in the following one.
                    let value = self.emit_expr(out, arg, pad);
                    let temp = self.fresh("arg");
                    let readonly = f.markers.readonly_params.get(i).copied().unwrap_or(false);
                    if readonly {
                        let _ = writeln!(out, "{pad}prpl_val_t {temp} = {value};");
                    } else {
                        let _ = writeln!(out, "{pad}prpl_val_t {temp} = pv_share({value});");
                    }
                    rendered.push(temp);
                }
            } else {
                rendered.push("pv_null()".to_owned());
            }
        }
        format!("prpl_fn_{}({})", c_fn_ident(&f.name), rendered.join(", "))
    }

    pub(super) fn write_scoped_binding(
        &mut self,
        out: &mut String,
        pad: &str,
        name: &str,
        rhs: &str,
        rv: &str,
    ) {
        let var = format!("prpl_v_{name}");
        if !rhs.is_empty() && !rhs.contains(&var) && !rv.contains(&var) {
            if !self.is_declared_in_cur_scope(name) {
                let _ = writeln!(out, "{pad}{}prpl_val_t {var};", self.local_qualifier(name));
            }
            self.declare_var(name);
            let _ = writeln!(out, "{pad}{{\n{rhs}{pad}{var} = {rv};\n{pad}}}");
        } else {
            out.push_str(rhs);
            self.write_binding(out, pad, name, rv);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_check::Ty;

    fn mk_push(recv: PirExpr, method: &str, args: Vec<PirExpr>) -> PirExpr {
        PirExpr::MethodCall {
            receiver: Box::new(recv),
            method: method.to_owned(),
            args,
            ret_ty: Ty::List(Box::new(Ty::Int)),
            line: 1,
        }
    }

    #[test]
    fn outer_self_push_item_matches_only_same_list_single_arg_push() {
        let list_var = PirExpr::Var("xs".to_owned(), Ty::List(Box::new(Ty::Int)));
        let item = PirExpr::Int(42);
        let ok = mk_push(list_var.clone(), "push", vec![item.clone()]);
        assert!(matches!(
            outer_self_push_item("xs", &ok),
            Some(PirExpr::Int(42))
        ));
        assert!(outer_self_push_item("ys", &ok).is_none());
        let wrong_method = mk_push(list_var.clone(), "pop", vec![item.clone()]);
        assert!(outer_self_push_item("xs", &wrong_method).is_none());
        let two_args = mk_push(list_var, "push", vec![item.clone(), item.clone()]);
        assert!(outer_self_push_item("xs", &two_args).is_none());
        let non_list = mk_push(PirExpr::Var("xs".to_owned(), Ty::Int), "push", vec![item]);
        assert!(outer_self_push_item("xs", &non_list).is_none());
        assert!(outer_self_push_item("xs", &PirExpr::Int(1)).is_none());
    }

    #[test]
    fn needs_member_names_flags_keywords_and_non_c_identifiers() {
        let mk_schema = |names: &[&str]| prpl_check::RecordSchema {
            name: "R".to_owned(),
            fields: names
                .iter()
                .map(|n| prpl_check::FieldInfo {
                    name: (*n).to_owned(),
                    ty: Ty::Int,
                    guard_scalar: None,
                    optional: false,
                    min_bound: None,
                    max_bound: None,
                    default_text: None,
                    default_int: None,
                    default_bool: None,
                    default_float_bits: None,
                })
                .collect(),
        };
        assert!(!needs_member_names(&mk_schema(&["x", "count_1", "_id"])));
        assert!(needs_member_names(&mk_schema(&["1bad"])));
        assert!(needs_member_names(&mk_schema(&["a-b"])));
        for kw in [
            "int", "return", "NULL", "true", "false", "struct", "while", "stdin", "stdout",
            "stderr", "errno",
        ] {
            assert!(needs_member_names(&mk_schema(&[kw])), "{kw}");
        }
    }
}
