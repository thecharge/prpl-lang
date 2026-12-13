use crate::Ty;
use crate::checker::Checker;
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{
    BinOp, Expr, IndexItem, LambdaBody, OrAction, Pattern, RecordFieldInit, StrPart, TypeExpr,
    UnaryOp,
};

impl Checker<'_> {
    pub(crate) fn check_expr(&mut self, expr: &Expr) -> Ty {
        match expr {
            Expr::Int { .. } => Ty::Int,
            Expr::Float { .. } => Ty::Float,
            Expr::Bool { .. } => Ty::Bool,
            Expr::Str { parts, .. } => self.check_str(parts),
            Expr::Ident { name, line } => self.check_ident(name, *line),
            Expr::Unary { op, expr, .. } => self.check_unary(*op, expr),
            Expr::Binary {
                op,
                left,
                right,
                line,
            } => self.check_binary(*op, left, right, *line),
            Expr::Range { start, end, .. } => {
                let _ = self.check_expr(start);
                let _ = self.check_expr(end);
                Ty::List(Box::new(Ty::Int))
            }
            Expr::As { expr, ty, .. } => {
                let _ = self.check_expr(expr);
                Ty::Result(Box::new(self.resolve_type(ty)))
            }
            Expr::Is { expr, .. } => {
                let _ = self.check_expr(expr);
                Ty::Bool
            }
            Expr::Or { left, action, line } => self.check_or(left, action, *line),
            Expr::List { items, .. } => self.check_list(items),
            Expr::Record { fields, .. } => self.check_record(fields),
            Expr::Pipe { left, right, .. } => match right.as_ref() {
                Expr::Call { callee, args, .. } => {
                    let mut piped = Vec::with_capacity(args.len() + 1);
                    piped.push((false, (**left).clone()));
                    piped.extend(args.iter().cloned());
                    self.check_call(callee, &piped)
                }
                other => {
                    let piped = vec![(false, (**left).clone())];
                    self.check_call(other, &piped)
                }
            },
            Expr::Index { value, indices, .. } => self.check_index(value, indices),
            Expr::Lambda { params, body, line } => self.check_lambda(params, body, *line),
            Expr::Call { callee, args, .. } => self.check_call(callee, args),
            Expr::Field { value, field, line } => self.check_field(value, field, *line),
            Expr::For { kind, body, .. } => self.check_for(kind, body, true),
            Expr::Null { .. } => Ty::Unknown,
        }
    }

    fn check_str(&mut self, parts: &[StrPart]) -> Ty {
        for p in parts {
            if let StrPart::Interp(inner) = p {
                let _ = self.check_expr(inner);
            }
        }
        Ty::Text
    }

    fn check_unary(&mut self, op: UnaryOp, expr: &Expr) -> Ty {
        let t = self.check_expr(expr);
        match op {
            UnaryOp::Not => Ty::Bool,
            UnaryOp::Neg => t,
        }
    }

    fn check_list(&mut self, items: &[(bool, Expr)]) -> Ty {
        let mut elem_ty = Ty::Unknown;
        for (_, item) in items {
            let t = self.check_expr(item);
            if elem_ty == Ty::Unknown {
                elem_ty = t;
            }
        }
        Ty::List(Box::new(elem_ty))
    }

    fn check_record(&mut self, fields: &[RecordFieldInit]) -> Ty {
        for f in fields {
            match f {
                RecordFieldInit::Spread(e) | RecordFieldInit::Field { value: e, .. } => {
                    let _ = self.check_expr(e);
                }
            }
        }
        Ty::Unknown
    }

    fn check_index(&mut self, value: &Expr, indices: &[IndexItem]) -> Ty {
        let base_ty = self.check_expr(value);
        for idx in indices {
            match idx {
                IndexItem::Single(e) => {
                    let _ = self.check_expr(e);
                }
                IndexItem::Slice {
                    start, end, step, ..
                } => {
                    if let Some(s) = start {
                        let _ = self.check_expr(s);
                    }
                    if let Some(e) = end {
                        let _ = self.check_expr(e);
                    }
                    if let Some(st) = step {
                        let _ = self.check_expr(st);
                    }
                }
            }
        }
        let has_slice = indices
            .iter()
            .any(|idx| matches!(idx, IndexItem::Slice { .. }));
        match base_ty {
            Ty::List(_) if has_slice => base_ty,
            Ty::List(elem) => *elem,
            Ty::Text => Ty::Text,
            _ => Ty::Unknown,
        }
    }

    fn check_lambda(
        &mut self,
        params: &[(Pattern, Option<TypeExpr>)],
        body: &LambdaBody,
        line: usize,
    ) -> Ty {
        let prev_loop = self.loop_depth;
        let prev_val_loop = self.value_loop_depth;
        self.lambda_depth += 1;
        self.loop_depth = 0;
        self.value_loop_depth = 0;
        self.push_scope();
        for (pat, ty) in params {
            let pty = ty.as_ref().map_or(Ty::Unknown, |t| self.resolve_type(t));
            self.bind_pattern(pat, pty, false, line);
        }
        match body {
            LambdaBody::Expr(e) => {
                let _ = self.check_expr(e);
            }
            LambdaBody::Block(b) => self.check_block(b),
        }
        self.pop_scope();
        self.lambda_depth -= 1;
        self.loop_depth = prev_loop;
        self.value_loop_depth = prev_val_loop;
        Ty::Unknown
    }

    fn check_ident(&mut self, name: &str, line: usize) -> Ty {
        if let Some(b) = self.lookup(name) {
            return b.ty.clone();
        }
        if self.result.functions.contains_key(name) {
            return Ty::Unknown;
        }
        self.result.diags.push(Diagnostic::error(
            "E002",
            self.file,
            line,
            format!("unknown name '{name}'"),
            "No value or function has this name in scope.",
            "Declare it with let or check the spelling.",
        ));
        Ty::Unknown
    }

    fn check_or(&mut self, left: &Expr, action: &OrAction, line: usize) -> Ty {
        let left_ty = self.check_expr(left);
        match action {
            OrAction::Default(def) => {
                let _ = self.check_expr(def);
            }
            OrAction::Exit(Some(msg)) | OrAction::Return(Some(msg)) => {
                let _ = self.check_expr(msg);
            }
            OrAction::Skip | OrAction::Stop if self.loop_depth == 0 && self.lambda_depth == 0 => {
                let kw = if matches!(action, OrAction::Skip) {
                    "skip"
                } else {
                    "stop"
                };
                self.result.diags.push(Diagnostic::error(
                    "E031",
                    self.file,
                    line,
                    format!("or {kw} is outside a loop"),
                    format!("{kw} only works inside for."),
                    "Use or return, or or exit.",
                ));
            }
            _ => {}
        }
        match left_ty {
            Ty::Result(ok) => *ok,
            other => other,
        }
    }

    fn check_binary(&mut self, op: BinOp, left: &Expr, right: &Expr, line: usize) -> Ty {
        let lt = self.check_expr(left);
        let rt = self.check_expr(right);
        if matches!((&lt, &rt), (Ty::Int, Ty::Float) | (Ty::Float, Ty::Int)) && op != BinOp::Pow {
            self.result.diags.push(Diagnostic::error(
                "E010",
                self.file,
                line,
                "int and float cannot mix",
                "PRPL never converts numbers silently.",
                "Convert explicitly with float(n) or int(x).",
            ));
            return Ty::Unknown;
        }
        if op == BinOp::Div && lt == Ty::Int && rt == Ty::Int {
            self.result.diags.push(Diagnostic::error(
                "E009",
                self.file,
                line,
                "int / int is not allowed",
                "Slash division is for float values only.",
                "Use div(a, b) for whole-number division.",
            ));
            return Ty::Unknown;
        }
        match op {
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => Ty::Bool,
            _ => lt,
        }
    }

    fn check_call(&mut self, callee: &Expr, args: &[(bool, Expr)]) -> Ty {
        for (_, a) in args {
            let _ = self.check_expr(a);
        }
        if let Expr::Ident { name, line } = callee {
            if self.enum_variants.contains(name)
                && self.lookup(name).is_none()
                && !self.result.functions.contains_key(name)
            {
                self.result.diags.push(Diagnostic::error(
                    "E002",
                    self.file,
                    *line,
                    format!("{name} is not defined"),
                    "Enum variants must be written with their enum name.",
                    format!("Write EnumName.{name}(...) instead."),
                ));
                return Ty::Unknown;
            }
            return match name.as_str() {
                "print" | "assert" => Ty::Void,
                "read" => Ty::Data,
                "read_lines" | "read_chunks" => Ty::List(Box::new(Ty::Text)),
                "len" | "byte_len" | "div" | "int" | "now_ms" | "now_ns" => Ty::Int,
                "fill" => {
                    let elem = args.get(1).map_or(Ty::Unknown, |(_, a)| self.check_expr(a));
                    Ty::List(Box::new(elem))
                }
                "float" => Ty::Float,
                "text" => Ty::Text,
                "is_ok" | "is_err" => Ty::Bool,
                other => self
                    .result
                    .functions
                    .get(other)
                    .map_or(Ty::Unknown, |s| s.ret.clone()),
            };
        }
        if let Expr::Field { value, field, .. } = callee {
            let base_ty = self.check_expr(value);
            return infer_value_method_ty(&base_ty, field);
        }
        Ty::Unknown
    }

    fn check_field(&mut self, value: &Expr, field: &str, line: usize) -> Ty {
        let base_ty = self.check_expr(value);
        if let Ty::Record(rec_name) = &base_ty
            && let Some(schema) = self.result.records.get(rec_name)
        {
            if let Some(f) = schema.fields.iter().find(|f| f.name == field) {
                return f.ty.clone();
            }
            if matches!(field, "keys" | "values" | "len") {
                return infer_value_attr_ty(&base_ty, field);
            }
            self.result.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                format!("record '{rec_name}' has no field '{field}'"),
                "Only declared fields can be read from a record.",
                "Check the field name in the type declaration.",
            ));
            return Ty::Unknown;
        }
        infer_value_attr_ty(&base_ty, field)
    }
}

fn infer_value_attr_ty(base_ty: &Ty, field: &str) -> Ty {
    match field {
        "len" | "byte_len" | "sign" | "floor" | "ceil" | "round" => Ty::Int,
        "is_empty" | "is_even" | "is_odd" | "is_finite" | "is_nan" => Ty::Bool,
        "chars" | "lines" | "keys" => Ty::List(Box::new(Ty::Text)),
        "values" => Ty::List(Box::new(Ty::Unknown)),
        "abs" => base_ty.clone(),
        "first" | "last" => match base_ty {
            Ty::List(elem) => (**elem).clone(),
            _ => Ty::Unknown,
        },
        _ => Ty::Unknown,
    }
}

fn infer_value_method_ty(base_ty: &Ty, method: &str) -> Ty {
    match method {
        "index_of" | "to_int" | "byte_at" | "byte_len" => Ty::Int,
        "to_float" | "sqrt" => Ty::Float,
        "contains" | "starts_with" | "ends_with" | "some" | "every" | "has" => Ty::Bool,
        "upper" | "lower" | "trim" | "replace" | "join" | "repeat" | "to_text" => Ty::Text,
        "split" | "chars" | "lines" | "chunks" => Ty::List(Box::new(Ty::Text)),
        "slice" | "take" | "drop" | "reverse" | "sort" | "unique" | "filter" | "push"
        | "concat" | "min" | "max" | "clamp" => base_ty.clone(),
        "get" | "find" => match base_ty {
            Ty::List(elem) => (**elem).clone(),
            _ => Ty::Unknown,
        },
        "map" | "chunk" | "flatten" | "enumerate" | "zip" | "entries" => {
            Ty::List(Box::new(Ty::Unknown))
        }
        _ => Ty::Unknown,
    }
}
