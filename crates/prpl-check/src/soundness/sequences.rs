//! Track the value leaving each callback or loop, including error alternatives.
//! Expression loops have a separate destination. Statement loops forward yields.
use super::{EvalScope, LocalBindings, SoundTy, SoundnessCtx, expr::widen_list_elem_ty};
use prpl_syntax::ast::Expr;
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Output(RefCell<Option<SoundTy>>);

impl Output {
    pub(super) fn observe(&self, value: SoundTy) {
        let mut current = self.0.borrow_mut();
        *current = Some(match current.take() {
            None => value,
            Some(previous) => join(previous, value),
        });
    }

    pub(super) fn finish(self) -> Option<SoundTy> {
        self.0.into_inner()
    }
}

// Losing an error arm here would turn the collection into an unchecked
// input to sum or mean. Preserve it even for a partly inferred branch.
pub(super) fn join(left: SoundTy, right: SoundTy) -> SoundTy {
    use SoundTy::{Int, List, Null, Optional, Result, Union, Unknown};
    match (left, right) {
        (a, b) if a == b => a,
        (Int(..), Int(..)) => Int(None, None),
        (List(a), List(b)) => List(Box::new(join(*a, *b))),
        (Null, Optional(t)) | (Optional(t), Null) => Optional(t),
        (Null, t) | (t, Null) if !contains_result(&t) => Optional(Box::new(t)),
        (a @ Result(..), b) | (b, a @ Result(..)) if !matches!(b, Union(_)) => Union(vec![a, b]),
        (a, b) if contains_result(&a) || contains_result(&b) => combined_results(a, b),
        (Unknown, _) | (_, Unknown) => Unknown,
        (a, b) => combined_results(a, b),
    }
}

fn combined_results(a: SoundTy, b: SoundTy) -> SoundTy {
    use SoundTy::Union;
    let mut types = Vec::new();
    for alternative in [a, b] {
        let choices = if let Union(parts) = alternative {
            parts
        } else {
            vec![alternative]
        };
        for choice in choices {
            if !types.contains(&choice) {
                types.push(choice);
            }
        }
    }
    Union(types)
}

fn contains_result(value: &SoundTy) -> bool {
    match value {
        SoundTy::Union(values) => values.iter().any(contains_result),
        SoundTy::Result(..) => true,
        _ => false,
    }
}

impl EvalScope<'_> {
    pub(super) fn record_yield(self, value: SoundTy) {
        if let Some(output) = self.yields {
            output.observe(value);
        }
    }

    pub(super) fn forward_yields(self, expr: &Expr, value: SoundTy) {
        if let (Expr::For { .. }, SoundTy::List(item)) = (expr, value) {
            self.record_yield(*item);
        }
    }
}

struct SequenceCall<'a> {
    operation: &'a str,
    values: &'a Expr,
    initial: Option<&'a Expr>,
    callback: &'a Expr,
    method: bool,
}

impl SequenceCall<'_> {
    fn signature(&self, element: &SoundTy, initial: Option<&SoundTy>) -> SoundTy {
        let (params, result) = match initial {
            Some(seed) => (vec![seed.clone(), element.clone()], seed.clone()),
            None if self.operation == "map" => (vec![element.clone()], SoundTy::Unknown),
            None => (vec![element.clone()], SoundTy::Bool),
        };
        SoundTy::Callback(params, Box::new(result))
    }

    fn result(&self, element: SoundTy, func: SoundTy, initial: Option<SoundTy>) -> SoundTy {
        match self.operation {
            "some" | "every" => SoundTy::Bool,
            "reduce" => initial.unwrap_or(SoundTy::Unknown),
            "find" => SoundTy::Optional(Box::new(element)),
            "filter" => SoundTy::List(Box::new(element)),
            _ => SoundTy::List(Box::new(match func {
                SoundTy::Callback(_, value) => widen_list_elem_ty(*value),
                _ => SoundTy::Unknown,
            })),
        }
    }
}

impl SoundnessCtx<'_> {
    fn sequence_call<'a>(
        &self,
        callee: &'a Expr,
        args: &'a [(bool, Expr)],
        env: &LocalBindings,
    ) -> Option<SequenceCall<'a>> {
        match (callee, args) {
            (Expr::Field { value, field, .. }, [(false, f)])
                if matches!(field.as_str(), "map" | "filter" | "some" | "every" | "find")
                    && !self.is_module_or_enum(value, env) =>
            {
                Some(SequenceCall {
                    operation: field,
                    values: value,
                    initial: None,
                    callback: f,
                    method: true,
                })
            }
            (Expr::Field { value, field, .. }, [(false, first), (false, f)])
                if field == "reduce" && !self.is_module_or_enum(value, env) =>
            {
                Some(SequenceCall {
                    operation: field,
                    values: value,
                    initial: Some(first),
                    callback: f,
                    method: true,
                })
            }
            (Expr::Ident { name, .. }, [(false, xs), (false, f)])
                if matches!(name.as_str(), "map" | "filter")
                    && !self.fn_sigs.contains_key(name)
                    && !env.contains_key(name) =>
            {
                Some(SequenceCall {
                    operation: name,
                    values: xs,
                    initial: None,
                    callback: f,
                    method: false,
                })
            }
            _ => None,
        }
    }

    pub(super) fn mapped_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> Option<SoundTy> {
        let call = self.sequence_call(callee, args, env)?;
        let receiver = self.infer_expr(call.values, env, scope);
        let element = match &receiver {
            SoundTy::List(elem) | SoundTy::Array(elem, _) => elem.as_ref().clone(),
            SoundTy::Text if call.operation == "filter" => SoundTy::Text,
            _ => SoundTy::Unknown,
        };
        let initial = call
            .initial
            .map(|x| widen_list_elem_ty(self.infer_expr(x, env, scope)));
        let expected = call.signature(&element, initial.as_ref());
        let func = self.infer_expected(call.callback, Some(&expected), env, scope);
        if call.method {
            let inputs = initial.iter().chain([&func]).cloned().collect::<Vec<_>>();
            let fallback = self.infer_method(&receiver, call.operation, args, &inputs, line);
            if !matches!(receiver, SoundTy::List(_) | SoundTy::Array(_, _)) {
                return Some(fallback);
            }
        } else {
            self.check_builtin_parameters(call.operation, &[receiver, func.clone()], line, false);
        }
        self.sequence_callback(call.operation, line, &func, &expected);
        Some(call.result(element, func, initial))
    }

    fn sequence_callback(
        &mut self,
        operation: &str,
        line: usize,
        actual: &SoundTy,
        expected: &SoundTy,
    ) {
        if operation == "filter"
            && let SoundTy::Callback(inputs, result) = actual
        {
            if inputs.len() != 1 {
                self.diags
                    .push(prpl_diag::expressions::filter_arity(self.file, line));
                return;
            }
            if !super::types::is_type_compatible(result, &SoundTy::Bool, false) {
                self.diags
                    .push(prpl_diag::expressions::filter_type(self.file, line));
                return;
            }
        }
        self.check_argument_type(operation, line, actual, expected, false);
    }
}
