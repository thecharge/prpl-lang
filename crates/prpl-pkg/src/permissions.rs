//! Apply catalog permissions to free calls in each package before linking.
use prpl_config::manifest::{Capabilities, RuntimeSettings};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Expr, Item, Program};
use prpl_syntax::{AstVisitor, walk_expr, walk_program};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

struct Operation {
    name: String,
    capability: Option<&'static str>,
    line: usize,
    span: Option<prpl_diag::Span>,
}

impl Operation {
    fn denied(&self, file: &str, grants: Option<&Capabilities>) -> Option<Diagnostic> {
        let Some(grants) = grants else {
            return Some(prpl_diag::imports::freestanding_builtin(
                file, self.line, &self.name,
            ));
        };
        let cap = self.capability?;
        if grants.permits(cap) {
            return None;
        }
        let Some(span) = self.span else {
            return Some(prpl_diag::imports::builtin_capability(
                file, self.line, cap, &self.name,
            ));
        };
        Some(
            prpl_diag::imports::module_capability(file, self.line, cap, &self.name)
                .with_span(Some(span)),
        )
    }

    fn denied_with_blocker(
        &self,
        file: &str,
        grants: &Capabilities,
        own_grants: &Capabilities,
        dep_name: &str,
        blocker: Option<&str>,
    ) -> Option<Diagnostic> {
        let cap = self.capability?;
        if grants.permits(cap) {
            return None;
        }
        if own_grants.permits(cap)
            && let Some(parent) = blocker
        {
            return Some(
                prpl_diag::imports::parent_restricted_capability(
                    file, self.line, cap, &self.name, parent, dep_name,
                )
                .with_span(self.span),
            );
        }
        self.denied(file, Some(grants))
    }
}

fn imports(program: &Program) -> impl Iterator<Item = Operation> + '_ {
    program.items.iter().filter_map(|item| {
        let item = match item {
            Item::Export { item, .. } => item.as_ref(),
            item => item,
        };
        if let Item::ExternDecl(decl) = item {
            return Some(Operation {
                name: decl.name.clone(),
                capability: Some("ffi"),
                line: decl.line,
                span: None,
            });
        }
        let Item::Use {
            path,
            path_span,
            line,
            ..
        } = item
        else {
            return None;
        };
        let cap = prpl_stdlib::lookup_std_module(path)?.capability?;
        Some(Operation {
            name: path.clone(),
            capability: Some(cap),
            line: *line,
            span: Some(*path_span),
        })
    })
}

/// Check standard modules and foreign declarations before linking.
pub fn check_imports(program: &Program, grants: &Capabilities, file: &str) -> Vec<Diagnostic> {
    imports(program)
        .filter_map(|op| op.denied(file, Some(grants)))
        .collect()
}

struct Calls<'a> {
    shadowed: BTreeSet<&'a str>,
    operations: Vec<Operation>,
}

impl AstVisitor for Calls<'_> {
    fn visit_expr(&mut self, expr: &Expr) {
        // A pipe ending in a call is visited normally. A bare stage is
        // itself a call and otherwise has no Call node in this tree.
        if let Expr::Call { callee, .. } | Expr::Pipe { right: callee, .. } = expr
            && let Expr::Ident { name, line, .. } = callee.as_ref()
            && !self.shadowed.contains(name.as_str())
            && let Some(spec) = prpl_stdlib::lookup_builtin(name)
            && (spec.capability.is_some() || matches!(name.as_str(), "close" | "read_line"))
        {
            self.operations.push(Operation {
                name: name.clone(),
                capability: spec.capability,
                line: *line,
                span: None,
            });
        }
        walk_expr(self, expr);
    }
}

fn function_name(item: &Item) -> Option<&str> {
    match item {
        Item::FnDecl(decl) => Some(&decl.name),
        Item::Export { item, .. } => function_name(item),
        _ => None,
    }
}

fn operations(program: &Program) -> Vec<Operation> {
    let mut calls = Calls {
        shadowed: program.items.iter().filter_map(function_name).collect(),
        operations: Vec::new(),
    };
    walk_program(&mut calls, program);
    calls.operations
}

/// Check free calls at their declaration site. Freestanding targets pass no host policy.
pub fn check(program: &Program, grants: Option<&Capabilities>, file: &str) -> Vec<Diagnostic> {
    operations(program)
        .into_iter()
        .filter_map(|op| op.denied(file, grants))
        .collect()
}

/// Resolved package identities, including multiple paths to one linked module.
pub struct Import {
    /// The file containing this use declaration.
    pub source: PathBuf,
    /// Path as declared, independent of the local alias.
    pub path: String,
    /// Resolved source directory.
    pub target: PathBuf,
}

#[derive(Default)]
struct Policy {
    name: String,
    grants: Option<Capabilities>,
    restrictions: BTreeMap<String, Capabilities>,
    sources: Vec<(String, Vec<Operation>)>,
    children: Vec<(PathBuf, Option<Capabilities>)>,
}

const ALL_CAPABILITIES: [&str; 8] = [
    "fs:read", "fs:write", "net", "exec", "env", "ffi", "gpu", "stage",
];

/// Collect the requested operations once. Decide them after every path to
/// every package is known, including imports that reused a cached module.
#[derive(Default)]
pub struct Policies(BTreeMap<PathBuf, Policy>);

impl Policies {
    /// Establish the package's own ceiling and declared dependency limits.
    pub fn register(&mut self, owner: &Path, settings: &RuntimeSettings) {
        let policy = self.0.entry(owner.to_owned()).or_default();
        policy.name = settings
            .package
            .as_ref()
            .and_then(|p| p.name.clone())
            .or_else(|| {
                owner
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_else(|| "root".to_owned());
        policy.grants = Some(settings.capabilities.clone());
        policy.restrictions = settings
            .dependencies
            .iter()
            .filter_map(|(name, spec)| Some((name.clone(), spec.detailed().capabilities?)))
            .collect();
    }

    /// Retain the locations and catalog requirements without retaining the AST.
    pub fn collect(&mut self, owner: &Path, program: &Program, file: &str) {
        let needed: Vec<_> = imports(program).chain(operations(program)).collect();
        if !needed.is_empty() {
            self.0
                .entry(owner.to_owned())
                .or_default()
                .sources
                .push((file.to_owned(), needed));
        }
    }

    /// Use the resolved target identity even for subdirectories or renamed imports.
    pub fn connect(&mut self, from: &Path, path: &str, to: &Path) {
        if from == to {
            return;
        }
        let parent = self.0.entry(from.to_owned()).or_default();
        let name = path.split_once('/').map_or(path, |(package, _)| package);
        let limit = parent.restrictions.get(name).cloned();
        parent.children.push((to.to_owned(), limit));
    }

    /// The worklist only removes permissions. It reaches a fixed point even
    /// on invalid cyclic input, with no dependence on the traversal order.
    pub fn finish(self) -> Vec<Diagnostic> {
        let mut effective: BTreeMap<&PathBuf, Capabilities> = self
            .0
            .iter()
            .filter_map(|(owner, p)| Some((owner, p.grants.clone()?)))
            .collect();
        let mut blockers: BTreeMap<(&PathBuf, &'static str), &PathBuf> = BTreeMap::new();
        let mut pending: VecDeque<&PathBuf> = effective.keys().copied().collect();
        while let Some(owner) = pending.pop_front() {
            let grants = effective[owner].clone();
            for (child, restriction) in &self.0[owner].children {
                let Some(current) = effective.get_mut(child) else {
                    continue;
                };
                let mut next = current.intersection(&grants);
                if let Some(cap) = restriction {
                    next = next.intersection(cap);
                }
                if next != *current {
                    record_blockers(&mut blockers, owner, child, current, &next);
                    *current = next;
                    pending.push_back(child);
                }
            }
        }
        self.collect_denials(&effective, &blockers)
    }

    fn collect_denials(
        &self,
        effective: &BTreeMap<&PathBuf, Capabilities>,
        blockers: &BTreeMap<(&PathBuf, &'static str), &PathBuf>,
    ) -> Vec<Diagnostic> {
        let mut errors = Vec::new();
        for (owner, grants) in effective {
            let policy = &self.0[*owner];
            let own_grants = policy.grants.as_ref().unwrap_or(grants);
            for (file, uses) in &policy.sources {
                for op in uses {
                    let blocker_name = op
                        .capability
                        .and_then(|cap| blockers.get(&(owner, cap)))
                        .and_then(|b| self.0.get(*b))
                        .map(|p| p.name.as_str());
                    if let Some(diag) =
                        op.denied_with_blocker(file, grants, own_grants, &policy.name, blocker_name)
                    {
                        errors.push(diag);
                    }
                }
            }
        }
        errors
    }
}

fn record_blockers<'a>(
    blockers: &mut BTreeMap<(&'a PathBuf, &'static str), &'a PathBuf>,
    owner: &'a PathBuf,
    child: &'a PathBuf,
    before: &Capabilities,
    after: &Capabilities,
) {
    for cap in ALL_CAPABILITIES {
        if before.permits(cap) && !after.permits(cap) {
            let root_blocker = blockers.get(&(owner, cap)).copied().unwrap_or(owner);
            blockers.entry((child, cap)).or_insert(root_blocker);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn freestanding_errors(source: &str) -> Vec<String> {
        let file = "freestanding.prpl";
        let parsed = prpl_syntax::parse(source, file);
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        check(&parsed.program, None, file)
            .into_iter()
            .map(|error| error.code)
            .collect()
    }

    #[test]
    fn freestanding_rejects_host_calls_but_allows_local_functions() {
        for call in [r"env(`HOME`)", "read_line()"] {
            assert_eq!(freestanding_errors(call), ["E015"]);
        }
        for prefix in ["", "export "] {
            let source = format!("{prefix}fn read_line(): text {{ return `local` }}\nread_line()");
            assert!(freestanding_errors(&source).is_empty());
            assert_eq!(
                freestanding_errors(&format!("{source}\nenv(`HOME`)")),
                ["E015"]
            );
        }
    }
}
