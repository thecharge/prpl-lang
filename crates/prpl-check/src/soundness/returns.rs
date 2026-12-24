//! A returning type test covers only that alternative. An exhaustive sequence
//! must test the same value throughout, without an intervening write.
use super::{LocalBindings, SoundTy, SoundnessCtx};
use crate::checker::block_always_returns;
use prpl_syntax::ast::{Block, ElseBranch, Expr, IsTarget, Stmt};
use std::collections::{BTreeMap, BTreeSet};

impl SoundnessCtx<'_> {
    pub(super) fn check_enum_exhaustiveness(&mut self, block: &Block, env: &LocalBindings) -> bool {
        if crate::checker::block_always_returns(block) {
            return true;
        }
        let mut complete = true;
        // Group top-level `if x is Enum.Variant` checks on enum variables.
        let mut handled: BTreeMap<(String, String), (usize, BTreeSet<String>)> = BTreeMap::new();
        for stmt in &block.stmts {
            if let Stmt::If {
                cond,
                else_branch,
                line,
                ..
            } = stmt
            {
                collect_enum_is_arms(cond, else_branch.as_ref(), *line, env, &mut handled);
            }
        }
        for ((var_name, enum_name), (line, seen)) in handled {
            if let Some(all_variants) = self.enums.get(&enum_name) {
                let missing: Vec<&String> = all_variants.difference(&seen).collect();
                if !missing.is_empty() {
                    complete = false;
                    let miss_list: Vec<&str> = missing.iter().map(|s| s.as_str()).collect();
                    self.diags.push(prpl_diag::soundness::missing_variants(
                        self.file,
                        line,
                        &enum_name,
                        &var_name,
                        &miss_list.join(", "),
                    ));
                }
            }
        }
        complete
    }

    pub(super) fn returns_on_all_paths(&self, body: &Block, env: &LocalBindings) -> bool {
        if block_always_returns(body) {
            return true;
        }
        let mut subject = "";
        let mut covered = BTreeSet::new();
        for stmt in &body.stmts {
            let mut arm = stmt;
            loop {
                let Stmt::If {
                    cond:
                        Expr::Is {
                            expr,
                            target: IsTarget::Named { path, .. },
                            ..
                        },
                    then_block,
                    else_branch,
                    ..
                } = arm
                else {
                    covered.clear();
                    break;
                };
                let (Expr::Ident { name, .. }, [kind, variant]) = (&**expr, &path[..]) else {
                    covered.clear();
                    break;
                };
                if !block_always_returns(then_block)
                    || !matches!(env.get(name), Some(SoundTy::Enum(t)) if t == kind)
                {
                    covered.clear();
                    break;
                }
                if subject != name {
                    subject = name;
                    covered.clear();
                }
                covered.insert(variant);
                if self
                    .enums
                    .get(kind)
                    .is_some_and(|all| all.iter().all(|v| covered.contains(v)))
                {
                    return true;
                }
                match else_branch {
                    Some(ElseBranch::ElseIf(next)) => arm = next,
                    Some(ElseBranch::Block(_)) => {
                        covered.clear();
                        break;
                    }
                    None => break,
                }
            }
        }
        false
    }
}

fn collect_enum_is_arms(
    cond: &Expr,
    else_branch: Option<&ElseBranch>,
    line: usize,
    env: &LocalBindings,
    handled: &mut BTreeMap<(String, String), (usize, BTreeSet<String>)>,
) {
    if let Expr::Is {
        expr,
        target: IsTarget::Named { path, .. },
        ..
    } = cond
        && let Expr::Ident { name: var, .. } = expr.as_ref()
        && let Some(SoundTy::Enum(enum_name)) = env.get(var)
        && path.len() == 2
        && path[0] == *enum_name
    {
        let entry = handled
            .entry((var.clone(), enum_name.clone()))
            .or_insert_with(|| (line, BTreeSet::new()));
        entry.1.insert(path[1].clone());
    }
    if let Some(ElseBranch::ElseIf(inner)) = else_branch
        && let Stmt::If {
            cond: c2,
            else_branch: e2,
            line: l2,
            ..
        } = inner.as_ref()
    {
        collect_enum_is_arms(c2, e2.as_ref(), *l2, env, handled);
    }
}
