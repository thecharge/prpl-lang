//! Source files of linked declarations. Linker names are stable across checking,
//! while two files often have the same line numbers. Overloads keep source order.
use crate::ast::{Item, Pattern, Program, Stmt};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Function,
    Extern,
    Type,
    Enum,
    Constant,
    Test,
    Proof,
    Import,
}

fn key(item: &Item) -> Option<(Kind, &str, usize)> {
    match item {
        Item::FnDecl(d) => Some((Kind::Function, &d.name, d.line)),
        Item::ExternDecl(d) => Some((Kind::Extern, &d.name, d.line)),
        Item::TypeDecl(d) => Some((Kind::Type, &d.name, d.line)),
        Item::EnumDecl(d) => Some((Kind::Enum, &d.name, d.line)),
        Item::TestDecl(d) => Some((Kind::Test, &d.name, d.line)),
        Item::ProveDecl(d) => Some((Kind::Proof, &d.name, d.line)),
        Item::Use { path, line, .. } => Some((Kind::Import, path, *line)),
        Item::Stmt(Stmt::Let {
            pat: Pattern::Ident(name),
            line,
            ..
        }) => Some((Kind::Constant, name, *line)),
        Item::Export { item, .. } => key(item),
        Item::Stmt(_) => None,
    }
}

/// Physical sources of declarations after import rewriting.
#[derive(Default, Clone)]
pub struct Origins {
    files: BTreeMap<String, BTreeMap<(Kind, usize), Vec<String>>>,
}

impl Origins {
    /// Record a rewritten declaration, in the order it will be linked.
    pub fn record(&mut self, item: &Item, source: &str) {
        if let Some((kind, name, line)) = key(item) {
            self.files
                .entry(name.to_owned())
                .or_default()
                .entry((kind, line))
                .or_default()
                .push(source.to_owned());
        }
    }
}

/// A checker pass over one entry file and its optional dependency sources.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    /// Entry path for local and synthetic nodes.
    pub entry: &'a str,
    /// Imported or sibling declarations, if the program went through the linker.
    pub origins: Option<&'a Origins>,
}

impl<'a> Sources<'a> {
    /// Single-file checking requires no map or source rewriting.
    pub const fn single(entry: &'a str) -> Self {
        Self {
            entry,
            origins: None,
        }
    }

    /// Start a fresh pass. Never reconstruct ownership by comparing line numbers alone.
    pub fn items(self, program: &Program) -> impl Iterator<Item = (&Item, &'a str)> {
        let mut offsets = BTreeMap::new();
        program.items.iter().map(move |item| {
            let path = self.origins.and_then(|origins| {
                let (kind, name, line) = key(item)?;
                let choices = origins.files.get(name)?.get(&(kind, line))?;
                let index = if choices.len() == 1 {
                    0
                } else {
                    let pos = offsets.entry((kind, name, line)).or_insert(0);
                    *pos += 1;
                    *pos - 1
                };
                choices.get(index).map(String::as_str)
            });
            (item, path.unwrap_or(self.entry))
        })
    }
}
