//! Compare module bindings and qualified references before committing a spelling plan.

use crate::fixes::source_tokens;
use prpl_diag::{Diagnostic, spelling};
use prpl_syntax::SyntaxKind;
use prpl_syntax::ast::{Item, Pattern, Stmt};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

type Names = BTreeMap<String, String>;

/// Names exposed by each source directory, including unchanged declarations.
#[derive(Default)]
pub struct ModuleBindings(BTreeMap<PathBuf, Names>);

fn declaration(item: &Item) -> Option<&str> {
    match item {
        Item::Export { item, .. } => declaration(item),
        Item::FnDecl(function) => Some(&function.name),
        Item::TypeDecl(ty) => Some(&ty.name),
        Item::EnumDecl(ty) => Some(&ty.name),
        Item::Stmt(Stmt::Let {
            pat: Pattern::Ident(name),
            ..
        }) => Some(name),
        _ => None,
    }
}

fn collision(file: &str, name: &str) -> Box<Diagnostic> {
    Box::new(spelling::name_collision(file, 1, name))
}

impl ModuleBindings {
    /// Register sibling declarations together, including files excluded from correction.
    ///
    /// # Errors
    /// Fails if two declarations would merge or a declaration would disappear.
    pub fn register(
        &mut self,
        dir: &Path,
        file: &str,
        before: &str,
        after: &str,
    ) -> Result<(), Box<Diagnostic>> {
        let original = prpl_syntax::parse(before, file);
        let edited = prpl_syntax::parse(after, file);
        let names = self.0.entry(dir.to_owned()).or_default();
        if original.program.items.len() != edited.program.items.len() {
            return Err(collision(file, file));
        }
        for (old, new) in original.program.items.iter().zip(&edited.program.items) {
            let Some(name) = declaration(old) else {
                continue;
            };
            let next = declaration(new).ok_or_else(|| collision(file, name))?;
            if names
                .iter()
                .any(|(other, target)| (other == name) != (target == next))
            {
                return Err(collision(file, next));
            }
            names.insert(name.to_owned(), next.to_owned());
        }
        Ok(())
    }

    /// Check every use against the original declaration's planned spelling.
    ///
    /// # Errors
    /// Returns a warning for partial renames and unverified external references.
    pub fn verify(
        &self,
        dir: &Path,
        file: &str,
        before: &str,
        after: &str,
        resolve: impl Fn(&Path, &str) -> Option<PathBuf>,
    ) -> Result<(), Box<Diagnostic>> {
        let program = prpl_syntax::parse(before, file).program;
        let mut imports = BTreeMap::new();
        for item in &program.items {
            if let Item::Use { path, alias, .. } = item {
                let alias = prpl_syntax::ast::import_name(path, alias.as_ref());
                imports.insert(alias, resolve(dir, path).and_then(|root| self.0.get(&root)));
            }
        }
        let tokens = |text: &str| {
            source_tokens(text, file)
                .into_iter()
                .filter(|t| !t.kind.is_trivia() && t.kind != SyntaxKind::Eof)
                .collect::<Vec<_>>()
        };
        let original = tokens(before);
        let edited = tokens(after);
        if original.len() != edited.len() {
            return Err(collision(file, file));
        }
        for (i, token) in original
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind == SyntaxKind::Ident)
        {
            let name = &token.text;
            let next = &edited[i].text;
            let qualified = i >= 2 && original[i - 1].kind == SyntaxKind::Dot;
            let expected = if qualified {
                let Some(module) = imports.get(original[i - 2].text.as_str()) else {
                    continue;
                };
                module.and_then(|names| names.get(name)).unwrap_or(name)
            } else if imports.contains_key(name.as_str()) {
                name
            } else {
                self.0
                    .get(dir)
                    .and_then(|names| names.get(name))
                    .unwrap_or(next)
            };
            if next != expected {
                return Err(Box::new(spelling::partial_rename(file, token.line, name)));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_names_cannot_merge_in_one_module() {
        let dir = Path::new("app");
        for old in ["type Alias = int", "enum Alias { One, }", "let Alias = 2"] {
            let mut bindings = ModuleBindings::default();
            bindings.register(dir, "a", old, old).unwrap();
            bindings
                .register(dir, "b", "let count = 0", "let count = 0")
                .unwrap();
            assert!(
                bindings
                    .register(dir, "c", "let other = 1", "let Alias = 1")
                    .is_err(),
                "{old}"
            );
        }
    }

    #[test]
    fn references_follow_their_owner_across_whitespace_changes() {
        let mut bindings = ModuleBindings::default();
        let dir = Path::new("app");
        bindings
            .register(dir, "a", "let coutn = 1", "let count = 1")
            .unwrap();
        let before = "print(coutn)";
        let verify = |after| bindings.verify(dir, "b", before, after, |_, _| None);
        verify("print(  count )").unwrap();
        assert!(verify(before).is_err());
    }
}
