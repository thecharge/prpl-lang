//! Check transitive effects before dispatching independent numeric list computations.
use super::{BTreeSet, PirExpr, PirStmt, Ty, ValEmitter};
use prpl_pir::{
    PirModule,
    visit::{Visitor, walk_expr, walk_stmt},
};

struct Reads<'a> {
    module: &'a PirModule,
    active: BTreeSet<String>,
    checked: BTreeSet<(String, BTreeSet<String>)>,
    rings: BTreeSet<String>,
    writable: BTreeSet<String>,
}

impl Reads<'_> {
    fn check_projection(&self, cast: &PirExpr) -> Result<(), ()> {
        match cast {
            PirExpr::As {
                expr,
                target_name,
                type_args,
                limits: None,
                ..
            } if matches!(expr.as_ref(), PirExpr::Var(_, Ty::Text))
                && type_args.is_empty()
                && self.plain_projection(target_name) =>
            {
                Ok(())
            }
            _ => Err(()),
        }
    }

    // User predicates and nested schemas may call functions outside the worker.
    fn plain_projection(&self, name: &str) -> bool {
        self.module.type_checks.get(name).is_some_and(|schema| {
            schema.base == "record"
                && schema.check.is_none()
                && schema.index.is_none()
                && schema.alternatives.is_empty()
                && schema.axes.is_empty()
                && schema.fields.iter().all(|field| {
                    matches!(field.base.as_str(), "int" | "text" | "bool" | "float")
                        && !self.module.type_checks.contains_key(&field.base)
                })
        })
    }

    fn call(&mut self, callee: &str, args: &[PirExpr]) -> Result<(), ()> {
        let Some(f) = self.module.functions.iter().find(|f| f.name == callee) else {
            return match callee {
                "int" | "float" | "sqrt" | "dot_i8" | "norm2_i8" | "abs" | "div" | "len"
                | "fill" | "now_ns" | "read_lines" | "sleep" => Ok(()),
                _ => Err(()),
            };
        };
        Self::validate(f, args.len())?;
        let mut writable = BTreeSet::new();
        for ((name, _), (mutable, arg)) in f.params.iter().zip(f.mut_params.iter().zip(args)) {
            if *mutable {
                self.local(arg)?;
                writable.insert(name.clone());
            }
        }
        let rings: BTreeSet<_> = f
            .params
            .iter()
            .zip(args)
            .filter(|(_, arg)| self.private_ring(arg))
            .map(|((name, _), _)| name.clone())
            .collect();
        let signature = (callee.to_owned(), rings.clone());
        if self.checked.contains(&signature) {
            return Ok(());
        }
        if !self.active.insert(callee.to_owned()) {
            return Err(());
        }
        let parent = std::mem::replace(&mut self.writable, writable);
        let outer = std::mem::replace(&mut self.rings, rings);
        self.block(&f.body)?;
        self.rings = outer;
        self.writable = parent;
        self.active.remove(callee);
        self.checked.insert(signature);
        Ok(())
    }

    fn validate(f: &prpl_pir::PirFn, arity: usize) -> Result<(), ()> {
        if f.is_checkpoint
            || f.is_generator
            || f.is_gpu
            || f.is_isolated
            || f.stage_name.is_some()
            || f.span_name.is_some()
            || !f.decorators.is_empty()
            || arity != f.params.len()
        {
            return Err(());
        }
        Ok(())
    }

    fn private_ring(&self, arg: &PirExpr) -> bool {
        matches!(arg, PirExpr::Var(name, _) if self.rings.contains(name))
    }

    fn bind_local(&mut self, name: &str, value: &PirExpr) -> Result<(), ()> {
        self.expr(value)?;
        self.rings.remove(name);
        if matches!(value, PirExpr::MethodCall { receiver, method, .. }
                    if method == "ring" && matches!(receiver.as_ref(), PirExpr::Var(module, _) if module == "queue"))
        {
            self.rings.insert(name.to_owned());
        }
        self.writable.insert(name.to_owned());
        Ok(())
    }

    fn local_radix_input(&self, args: &[PirExpr]) -> Result<(), ()> {
        let [input @ PirExpr::Var(_, ty)] = args else {
            return Err(());
        };
        let valid_ty = matches!(ty, Ty::Unknown)
            || matches!(ty, Ty::List(elem) if matches!(elem.as_ref(), Ty::Int | Ty::Unknown));
        if !valid_ty {
            return Err(());
        }
        self.local(input)
    }

    fn local(&self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Var(name, _) if self.writable.contains(name) => Ok(()),
            _ => Err(()),
        }
    }
}

impl Visitor for Reads<'_> {
    type Break = ();
    fn block(&mut self, body: &[PirStmt]) -> Result<(), ()> {
        let outer = self.writable.clone();
        let rings = self.rings.clone();
        for stmt in body {
            self.stmt(stmt)?;
        }
        self.writable = outer;
        self.rings = rings;
        Ok(())
    }
    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::LetPattern { names, .. } => {
                // Defaults can have effects. Extracted handles may alias shared inputs.
                walk_stmt(self, stmt)?;
                for name in names {
                    self.rings.remove(name);
                    self.writable.remove(name);
                }
                return Ok(());
            }
            PirStmt::Let { name, value, .. } => {
                return self.bind_local(name, value);
            }
            PirStmt::Assign { name, .. }
                if self.writable.contains(name) && !self.rings.contains(name) => {}
            PirStmt::AssignTarget {
                target: PirExpr::Index { base, .. },
                ..
            } => self.local(base)?,
            PirStmt::If { .. }
            | PirStmt::While { .. }
            | PirStmt::ForRange { .. }
            | PirStmt::ForEach { cap: None, .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Assert { .. }
            | PirStmt::Expr(_)
            | PirStmt::Yield(_)
            | PirStmt::Skip
            | PirStmt::Stop => {}
            _ => return Err(()),
        }
        walk_stmt(self, stmt)
    }
    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Call { callee, args, .. } => self.call(callee, args)?,
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                ..
            } => {
                let PirExpr::Var(name, _) = receiver.as_ref() else {
                    return Err(());
                };
                // Sequential radix reads its input and allocates a fresh result.
                // Keep nested parallel sorts and externally supplied inputs ordered.
                if name == "sort" && matches!(method.as_str(), "radix" | "argsort" | "topk") {
                    return args.first().map_or(Err(()), |first| {
                        self.local_radix_input(std::slice::from_ref(first))
                    });
                }
                if name == "queue"
                    && method == "push"
                    && !args.first().is_some_and(|arg| self.private_ring(arg))
                {
                    return Err(());
                }
                if !matches!(
                    (name.as_str(), method.as_str()),
                    ("board", "get")
                        | ("array", "quantize_sq8")
                        | ("queue", "ring" | "push")
                        | ("regex", "is_match")
                        | (
                            "bits",
                            "and"
                                | "or"
                                | "xor"
                                | "not"
                                | "shl"
                                | "shr"
                                | "wrap_add"
                                | "wrap_sub"
                                | "wrap_mul"
                        )
                        | ("text", "byte_len" | "byte_at")
                        | (_, "contains" | "push" | "split" | "replace" | "slice")
                ) {
                    return Err(());
                }
            }
            PirExpr::As { .. } => self.check_projection(expr)?,
            PirExpr::IndirectCall { .. } | PirExpr::Lambda { .. } => return Err(()),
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
            | PirExpr::Index { .. }
            | PirExpr::Slice { .. }
            | PirExpr::Quantity { .. }
            | PirExpr::CheckRange { .. }
            | PirExpr::Is { .. }
            | PirExpr::OrElse { .. }
            | PirExpr::Spread(_)
            | PirExpr::ForExpr(_, _) => {}
        }
        walk_expr(self, expr)
    }
}

impl ValEmitter<'_> {
    pub(super) fn read_kernel(&self, expr: &PirExpr) -> bool {
        let PirExpr::Call { callee, args, .. } = expr else {
            return false;
        };
        let Some(f) = self.module.functions.iter().find(|f| f.name == *callee) else {
            return false;
        };
        let transferable = match &f.ret {
            Ty::List(ty) => matches!(**ty, Ty::Int | Ty::Float),
            Ty::Record(name) => self.module.records.get(name).is_some_and(|schema| {
                schema
                    .fields
                    .iter()
                    .all(|field| matches!(field.ty, Ty::Int | Ty::Float | Ty::Text | Ty::Bool))
            }),
            _ => false,
        };
        if !transferable
            || f.mut_params.contains(&true)
            || !args
                .iter()
                .all(|arg| matches!(arg, PirExpr::Var(..) | PirExpr::Int(_) | PirExpr::Float(_)))
        {
            return false;
        }
        self.independent_call(callee, args)
    }

    pub(super) fn independent_call(&self, callee: &str, args: &[PirExpr]) -> bool {
        Reads {
            rings: BTreeSet::new(),
            module: self.module,
            active: BTreeSet::new(),
            checked: BTreeSet::new(),
            writable: BTreeSet::new(),
        }
        .call(callee, args)
        .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::lower;
    use super::*;

    fn empty_module() -> prpl_pir::PirModule {
        lower("")
    }

    fn projection_worker() -> PirModule {
        lower(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-c11/read_kernel_projection_worker.prpl"
        )))
    }

    fn eligible(module: &PirModule) -> bool {
        ValEmitter::new(module).read_kernel(&PirExpr::Call {
            line: 1,
            callee: "project".into(),
            args: vec![PirExpr::Var("line".into(), Ty::Text)],
            ret_ty: Ty::List(Box::new(Ty::Int)),
        })
    }

    #[test]
    fn worker_projection_requires_an_unbounded_text_variable_and_no_type_arguments() {
        let module = projection_worker();
        assert!(eligible(&module));
        for (input, args, bounds) in [
            (PirExpr::Text("{}".into()), vec![], None),
            (PirExpr::Var("line".into(), Ty::Int), vec![], None),
            (
                PirExpr::Var("line".into(), Ty::Text),
                vec!["EUR".into()],
                None,
            ),
            (
                PirExpr::Var("line".into(), Ty::Text),
                vec![],
                Some((Some(prpl_pir::PirBound::Int(1)), None, None)),
            ),
        ] {
            let mut changed = module.clone();
            let PirStmt::Let {
                value: PirExpr::OrElse { left, .. },
                ..
            } = &mut changed.functions[0].body[0]
            else {
                panic!("expected a handled record projection");
            };
            let PirExpr::As {
                expr,
                type_args,
                limits,
                ..
            } = left.as_mut()
            else {
                panic!("expected an as expression");
            };
            **expr = input;
            *type_args = args;
            *limits = bounds;
            assert!(!eligible(&changed));
        }
        assert!(eligible(&module));
    }

    #[test]
    fn worker_projection_rejects_each_non_plain_schema_feature() {
        use prpl_syntax::record_contract::{Entry, RecordContract};

        let module = projection_worker();
        assert!(eligible(&module));
        let reject = |case: &str, change: fn(&mut prpl_pir::PirTypeCheck)| {
            let mut changed = module.clone();
            change(changed.type_checks.get_mut("Event").unwrap());
            assert!(!eligible(&changed), "{case}");
        };
        reject("scalar", |s| s.base = "text".into());
        reject("predicate", |s| {
            s.check = Some(("row".into(), Box::new(PirExpr::Bool(true)), "check".into()));
        });
        reject("open dictionary", |s| {
            s.index = Some(std::sync::Arc::new(RecordContract {
                fields: std::collections::BTreeMap::new(),
                index: vec![Entry::Int],
                required: vec![],
            }));
        });
        reject("union", |s| s.alternatives.push("Other".into()));
        reject("array", |s| {
            s.axes.push(prpl_syntax::ast::ArrayDim::Fixed(2));
        });
        reject("non-scalar field", |s| s.fields[0].base = "int[]".into());

        let mut changed = module.clone();
        let event = changed.type_checks.remove("Event").unwrap();
        assert!(!eligible(&changed));
        changed.type_checks.insert("Event".into(), event.clone());
        changed.type_checks.insert("int".into(), event);
        assert!(!eligible(&changed), "field type has its own validator");
        changed.type_checks.remove("int");
        assert!(eligible(&changed));
    }

    #[test]
    fn closures_and_indirect_calls_require_ordered_execution() {
        let module = projection_worker();
        for effect in [
            PirExpr::Lambda {
                params: vec![],
                body: vec![PirStmt::Return(Some(PirExpr::Int(1)))],
                ret_ty: Ty::Int,
            },
            PirExpr::IndirectCall {
                callee: Box::new(PirExpr::Var("callback".into(), Ty::Unknown)),
                args: vec![],
                ret_ty: Ty::Int,
            },
        ] {
            let mut changed = module.clone();
            changed.functions[0].body.insert(0, PirStmt::Expr(effect));
            assert!(!eligible(&changed));
        }
        assert!(eligible(&module));
    }

    fn radix_call(arg: PirExpr) -> PirExpr {
        PirExpr::MethodCall {
            receiver: Box::new(PirExpr::Var("sort".into(), Ty::Unknown)),
            method: "radix".into(),
            args: vec![arg],
            ret_ty: Ty::List(Box::new(Ty::Int)),
            line: 1,
        }
    }

    fn check_expr(writable: &[&str], expr: &PirExpr) -> bool {
        let module = empty_module();
        Reads {
            rings: BTreeSet::new(),
            module: &module,
            active: BTreeSet::new(),
            checked: BTreeSet::new(),
            writable: writable.iter().map(|s| (*s).to_owned()).collect(),
        }
        .expr(expr)
        .is_ok()
    }

    #[test]
    fn radix_requires_local_int_list_var() {
        let int_list = Ty::List(Box::new(Ty::Int));
        let float_list = Ty::List(Box::new(Ty::Float));

        // Non-variable argument must be rejected.
        let lit_arg = PirExpr::List {
            items: vec![(false, PirExpr::Int(1))],
            elem_ty: Ty::Int,
        };
        assert!(!check_expr(&[], &radix_call(lit_arg)));

        // Non-integer list element must be rejected.
        assert!(!check_expr(
            &["xs"],
            &radix_call(PirExpr::Var("xs".into(), float_list))
        ));

        // External parameter (not in writable locals) must be rejected.
        assert!(!check_expr(
            &[],
            &radix_call(PirExpr::Var("ext".into(), int_list.clone()))
        ));

        // Local integer list variable is accepted.
        assert!(check_expr(
            &["xs"],
            &radix_call(PirExpr::Var("xs".into(), int_list.clone()))
        ));

        // Non-sort receiver calling radix must be rejected.
        let other_radix = PirExpr::MethodCall {
            receiver: Box::new(PirExpr::Var("other".into(), Ty::Unknown)),
            method: "radix".into(),
            args: vec![PirExpr::Var("xs".into(), int_list)],
            ret_ty: Ty::List(Box::new(Ty::Int)),
            line: 1,
        };
        assert!(!check_expr(&["xs"], &other_radix));

        // Non-radix allowlisted method must not fall into the sort.radix guard.
        let bits_call = PirExpr::MethodCall {
            receiver: Box::new(PirExpr::Var("bits".into(), Ty::Unknown)),
            method: "and".into(),
            args: vec![PirExpr::Int(3), PirExpr::Int(1)],
            ret_ty: Ty::Int,
            line: 1,
        };
        assert!(check_expr(&[], &bits_call));
    }
}
