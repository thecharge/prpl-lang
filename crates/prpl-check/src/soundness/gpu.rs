//! The provider is separate from the kernel's index and buffer arguments.
use super::{LocalBindings, SoundTy, SoundnessCtx};
use prpl_syntax::ast::Expr;

impl SoundnessCtx<'_> {
    /// The kernel operand denotes a declaration. GPU compliance checks its
    /// annotation and the dispatch signature retains its mutable parameters.
    pub(super) fn kernel_slot(&self, callee: &Expr, env: &LocalBindings) -> Option<usize> {
        let Expr::Field { value, field, .. } = callee else {
            return None;
        };
        if !matches!(value.as_ref(), Expr::Ident { name, .. } if name == "gpu" && self.used_std.contains(name))
            || !self.is_module_or_enum(value, env)
        {
            return None;
        }
        match field.as_str() {
            "run" => Some(0),
            "dispatch" => Some(1),
            _ => None,
        }
    }

    /// A launch supplies the first parameter (the item index) itself.
    pub(super) fn check_indirect_modes(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        env: &LocalBindings,
        line: usize,
    ) {
        if let Some(slot) = self.kernel_slot(callee, env)
            && let Some((false, Expr::Ident { name, .. })) = args.get(slot)
            && let Some([kernel]) = self.fn_decls.get(name).map(Vec::as_slice)
            && let Some(inputs) = kernel.params.get(1..)
            && let Some((prefix, values)) = args.split_at_checked(slot + 2)
        {
            let inputs = inputs.to_vec();
            self.check_argument_modes(&[], prefix, env, line);
            self.check_argument_modes(&inputs, values, env, line);
        } else {
            self.check_argument_modes(&[], args, env, line);
        }
    }

    pub(super) fn infer_dispatch(
        &mut self,
        args: &[(bool, Expr)],
        types: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        let call = "gpu.dispatch";
        let Some((false, Expr::Ident { name, .. })) = args.get(1) else {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, call,
            ));
            return SoundTy::Unknown;
        };
        let Some([(params, _)]) = self.fn_sigs.get(name).map(Vec::as_slice) else {
            self.diags
                .push(prpl_diag::compliance::missing_gpu_annotation(
                    self.file, line, name,
                ));
            return SoundTy::Unknown;
        };
        if params.is_empty() || types.len() != params.len() + 2 || args.iter().any(|arg| arg.0) {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, call,
            ));
            return SoundTy::Unknown;
        }
        let parameters = params.clone();
        self.check_argument_type(call, line, &types[0], &SoundTy::Text, false);
        self.check_argument_type(call, line, &types[2], &SoundTy::Int(None, None), false);
        for ((mutable, expected), actual) in parameters.iter().skip(1).zip(&types[3..]) {
            self.check_argument_type(call, line, actual, expected, *mutable);
        }
        SoundTy::Record {
            name: None,
            nominal: false,
            fields: [
                ("requested".to_owned(), SoundTy::Text),
                ("provider".to_owned(), SoundTy::Text),
                ("reason".to_owned(), SoundTy::Text),
                ("count".to_owned(), SoundTy::Int(None, None)),
            ]
            .into(),
        }
    }
}
