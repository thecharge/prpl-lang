use crate::Ty;
use crate::checker::Checker;
use prpl_syntax::ast::{
    BinOp, Expr, IndexItem, LambdaBody, OrAction, Pattern, RecordFieldInit, StrPart, TypeExpr,
    UnaryOp,
};
use prpl_syntax::primary::Primary;

impl Checker<'_> {
    pub(crate) fn check_expr(&mut self, expr: &Expr) -> Ty {
        match expr {
            Expr::Unary { op, expr, .. } => self.check_unary(*op, expr),
            Expr::Binary {
                op,
                left,
                right,
                line,
            } => self.check_binary(*op, left, right, *line),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                line,
            } => self.check_ternary(cond, then_expr, else_expr, *line),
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
            Expr::Or {
                left, action, line, ..
            } => self.check_or(left, action, *line),
            Expr::Pipe { left, right, .. } => self.check_pipe(left, right),
            Expr::Index { value, indices, .. } => self.check_index(value, indices),
            Expr::Lambda { params, body, line } => self.check_lambda(params, body, *line),
            Expr::Call { callee, args, .. } => self.check_call(callee, args),
            Expr::Field {
                value,
                field,
                line,
                span,
            } => self.check_field(value, field, *line, *span),
            Expr::For { kind, body, .. } => self.check_for(kind, body, true),
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Record { .. } => {
                let value = expr.primary().expect("primary expression");
                self.check_primary(value, expr.name_span())
            }
        }
    }

    fn check_primary(&mut self, value: Primary<'_>, span: Option<prpl_diag::Span>) -> Ty {
        match value {
            Primary::Int(_, _) | Primary::WideInt(_, _, _) => Ty::Int,
            Primary::Float(_, _) => Ty::Float,
            Primary::Decimal(_) => Ty::Decimal,
            Primary::Bool(_) => Ty::Bool,
            Primary::Text(parts, _) => self.check_str(parts),
            Primary::Name(name, line) => self.check_ident(name, line, span),
            Primary::List(items, _) => self.check_list(items),
            Primary::Record(fields, _) => self.check_record(fields),
            Primary::Null => Ty::Unknown,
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
            UnaryOp::Complement => Ty::Int,
            UnaryOp::Neg => t,
        }
    }

    fn check_ternary(
        &mut self,
        cond: &Expr,
        then_expr: &Expr,
        else_expr: &Expr,
        line: usize,
    ) -> Ty {
        let cond_ty = self.check_expr(cond);
        if cond_ty != Ty::Bool && cond_ty != Ty::Unknown {
            self.result
                .diags
                .push(prpl_diag::statements::condition_type(self.file, line));
        }
        let t = self.check_expr(then_expr);
        let e = self.check_expr(else_expr);
        if t == e { t } else { Ty::Unknown }
    }

    fn check_pipe(&mut self, left: &Expr, right: &Expr) -> Ty {
        match right {
            Expr::Call { callee, args, .. } => {
                let mut piped = Vec::with_capacity(args.len() + 1);
                piped.push((false, left.clone()));
                piped.extend(args.iter().cloned());
                self.check_call(callee, &piped)
            }
            other => {
                let piped = vec![(false, left.clone())];
                self.check_call(other, &piped)
            }
        }
    }

    fn check_list(&mut self, items: &[(bool, Expr)]) -> Ty {
        let mut elem_ty = Ty::Unknown;
        for (spread, item) in items {
            let t = self.check_expr(item);
            if elem_ty == Ty::Unknown {
                elem_ty = match t {
                    Ty::List(element) if *spread => *element,
                    other => other,
                };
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
        for expr in indices.iter().flat_map(IndexItem::expressions) {
            self.check_expr(expr);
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
        let outer_return = self.current_ret.take();
        let outer_generator = std::mem::take(&mut self.in_generator);
        self.lambda_depth += 1;
        self.loop_depth = 0;
        self.value_loop_depth = 0;
        self.push_scope();
        self.check_parameter_names(params.iter().map(|(pat, _)| (pat, line)));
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
        self.current_ret = outer_return;
        self.in_generator = outer_generator;
        self.lambda_depth -= 1;
        self.loop_depth = prev_loop;
        self.value_loop_depth = prev_val_loop;
        Ty::Unknown
    }

    fn check_ident(&mut self, name: &str, line: usize, span: Option<prpl_diag::Span>) -> Ty {
        if let Some(b) = self.lookup(name) {
            return b.ty.clone();
        }
        if self.result.functions.contains_key(name) {
            return Ty::Unknown;
        }
        self.result
            .diags
            .push(prpl_diag::checking::unknown_name(self.file, line, name).with_span(span));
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
                self.result
                    .diags
                    .push(prpl_diag::checking::fallback_outside_loop(
                        self.file, line, kw,
                    ));
            }
            _ => {}
        }
        match left_ty {
            Ty::Result(ok) => *ok,
            other => other,
        }
    }

    pub(crate) fn check_binary(&mut self, op: BinOp, left: &Expr, right: &Expr, line: usize) -> Ty {
        let lt = self.check_expr(left);
        let rt = self.check_expr(right);
        if matches!((&lt, &rt), (Ty::Int, Ty::Float) | (Ty::Float, Ty::Int)) && op != BinOp::Pow {
            self.result
                .diags
                .push(prpl_diag::checking::mixed_numbers(self.file, line));
            return Ty::Unknown;
        }
        if op == BinOp::Div && lt == Ty::Int && rt == Ty::Int {
            self.result
                .diags
                .push(prpl_diag::checking::integer_division(self.file, line));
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
            _ if rt == Ty::Decimal => Ty::Decimal,
            _ => lt,
        }
    }

    fn check_call(&mut self, callee: &Expr, args: &[(bool, Expr)]) -> Ty {
        let mut second = Ty::Unknown;
        for (index, (_, arg)) in args.iter().enumerate() {
            let ty = self.check_expr(arg);
            if index == 1 {
                second = ty;
            }
        }
        if let Expr::Ident { name, line, .. } = callee {
            if let Some(binding) = self.lookup(name) {
                if binding.ty != Ty::Unknown {
                    self.result.diags.push(
                        prpl_diag::expressions::not_callable(self.file, *line, name)
                            .with_span(callee.name_span()),
                    );
                }
                return Ty::Unknown;
            }
            if self.enum_variants.contains(name) && !self.result.functions.contains_key(name) {
                self.result
                    .diags
                    .push(prpl_diag::checking::undefined_variant(
                        self.file, *line, name,
                    ));
                return Ty::Unknown;
            }
            if let Some(sig) = self.result.functions.get(name) {
                return sig.ret.clone();
            }
            if prpl_stdlib::lookup_builtin(name).is_none() {
                self.result.diags.push(
                    prpl_diag::checking::unknown_name(self.file, *line, name)
                        .with_span(callee.name_span()),
                );
                return Ty::Unknown;
            }
            return Self::builtin_call_type(name, second);
        }
        if let Expr::Field { value, field, .. } = callee {
            let base_ty = self.check_expr(value);
            return infer_value_method_ty(&base_ty, field);
        }
        Ty::Unknown
    }

    fn builtin_call_type(name: &str, second: Ty) -> Ty {
        match name {
            "print" | "assert" => Ty::Void,
            "read" => Ty::Data,
            "read_lines" | "read_chunks" => Ty::List(Box::new(Ty::Text)),
            "len" | "byte_len" | "div" | "dot_i8" | "norm2_i8" | "int" | "now_ms" | "now_ns" => {
                Ty::Int
            }
            "fill" => Ty::List(Box::new(second)),
            "float" => Ty::Float,
            "decimal" => Ty::Decimal,
            "text" => Ty::Text,
            "is_ok" | "is_err" => Ty::Bool,
            _ => Ty::Unknown,
        }
    }

    fn check_field(
        &mut self,
        value: &Expr,
        field: &str,
        line: usize,
        span: Option<prpl_diag::Span>,
    ) -> Ty {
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
            self.result.diags.push(crate::missing_record_field(
                self.file, line, rec_name, field, span,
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
    use crate::call_result::{MethodResult, method_result};
    match method_result(method) {
        MethodResult::Int => Ty::Int,
        MethodResult::Float => Ty::Float,
        MethodResult::Bool => Ty::Bool,
        MethodResult::Text => Ty::Text,
        MethodResult::Texts => Ty::List(Box::new(Ty::Text)),
        MethodResult::Sequence | MethodResult::Receiver => base_ty.clone(),
        MethodResult::Element => match base_ty {
            Ty::List(elem) => (**elem).clone(),
            _ => Ty::Unknown,
        },
        MethodResult::List => Ty::List(Box::new(Ty::Unknown)),
        MethodResult::Unknown => Ty::Unknown,
    }
}
