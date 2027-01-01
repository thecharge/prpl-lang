//! Assign distinct names to simultaneous lexical bindings before emitting PIR.
//! A C initializer can already see its declarator. A suspended generator has
//! only one frame. In either case reusing a shadowed name would lose its value.

use prpl_syntax::ast::{
    Block, Expr, ForKind, Item, ListPatItem, Pattern, Program, RecPatField, Stmt,
};
use prpl_syntax::bindings::collect_pattern_names;
use prpl_syntax::visitor::{
    self, AstVisitor,
    rewrite::{self, AstVisitorMut},
};
use std::collections::{BTreeMap, BTreeSet};

const PREFIX: &str = "__prpl_slot";

#[derive(Default)]
struct Slots {
    reserved: BTreeSet<String>,
    active: BTreeMap<String, String>,
    next: usize,
}

pub(super) fn resolve(program: &mut std::borrow::Cow<'_, Program>) {
    let mut names = Names::default();
    visitor::walk_program(&mut names, program);
    if names.needs_slots {
        let mut slots = Slots {
            reserved: names.reserved,
            ..Slots::default()
        };
        rewrite::walk_program(&mut slots, program.to_mut());
    }
}

// Most inputs need no new slots. Borrow them without cloning the syntax tree.
// The scan may include names from disjoint blocks. Only the scoped pass below
// determines whether a declaration actually shadows another.
#[derive(Default)]
struct Names {
    reserved: BTreeSet<String>,
    bound: BTreeSet<String>,
    needs_slots: bool,
}

impl Names {
    fn pattern(&mut self, pat: &Pattern) {
        let mut names = Vec::new();
        collect_pattern_names(pat, &mut names);
        for name in names {
            if name.starts_with(PREFIX) {
                self.reserved.insert(name.clone());
            }
            if !self.needs_slots {
                self.needs_slots = !self.bound.insert(name);
            }
        }
    }
}

impl AstVisitor for Names {
    fn visit_item(&mut self, item: &Item) {
        match item {
            Item::FnDecl(f) => {
                let outer = self.bound.clone();
                for param in &f.params {
                    self.pattern(&param.pat);
                }
                visitor::walk_item(self, item);
                self.bound = outer;
            }
            Item::TestDecl(test) => {
                if let Some((pat, _)) = &test.for_each {
                    self.pattern(pat);
                }
                visitor::walk_item(self, item);
            }
            _ => visitor::walk_item(self, item),
        }
    }

    fn visit_stmt(&mut self, stmt: &Stmt) {
        if let Stmt::Let { pat, .. } = stmt {
            self.pattern(pat);
        }
        visitor::walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Ident { name, .. } if name.starts_with(PREFIX) => {
                self.reserved.insert(name.clone());
            }
            Expr::For {
                kind: ForKind::Each { pat, .. },
                ..
            } => {
                self.needs_slots |= !matches!(pat, Pattern::Ident(_));
                self.pattern(pat);
            }
            Expr::Lambda { params, .. } => {
                for (p, _) in params {
                    self.pattern(p);
                }
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Record { .. }
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Call { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::For { .. } => {}
        }
        visitor::walk_expr(self, expr);
    }
}

impl Slots {
    fn fresh(&mut self) -> String {
        loop {
            let name = format!("{PREFIX}{}", self.next);
            self.next += 1;
            if !self.reserved.contains(&name) && !self.active.contains_key(&name) {
                return name;
            }
        }
    }

    fn bind(&mut self, name: &mut String) {
        if name == "_" {
            return;
        }
        let source = name.clone();
        if self.active.contains_key(name) {
            *name = self.fresh();
        }
        self.active.insert(source, name.clone());
    }

    fn pattern(&mut self, pat: &mut Pattern) {
        match pat {
            Pattern::Ident(name) => self.bind(name),
            Pattern::Record(fields) => {
                for field in fields {
                    match field {
                        RecPatField::Rest(name) => self.bind(name),
                        RecPatField::Field { pat, default, .. } => self.field(pat, default),
                    }
                }
            }
            Pattern::List(items) => {
                for item in items {
                    match item {
                        ListPatItem::Rest(name) => self.bind(name),
                        ListPatItem::Item { pat, default } => self.field(pat, default),
                    }
                }
            }
        }
    }

    fn field(&mut self, pat: &mut Pattern, default: &mut Option<Expr>) {
        if let Some(value) = default {
            self.visit_expr(value);
        }
        self.pattern(pat);
    }

    fn parameters(&mut self, pat: &Pattern) {
        let mut names = Vec::new();
        collect_pattern_names(pat, &mut names);
        for name in names {
            self.active.insert(name.clone(), name);
        }
    }

    // Every iteration receives a single value. Destructure it using the same
    // PIR operation as a let declaration, including nested patterns and rest.
    fn iteration(&mut self, pat: &mut Pattern, body: &mut Block, line: usize) {
        let outer = self.active.clone();
        if let Pattern::Ident(name) = pat {
            self.bind(name);
        } else {
            let name = self.fresh();
            let original = std::mem::replace(pat, Pattern::Ident(name.clone()));
            body.stmts.insert(
                0,
                Stmt::Let {
                    decorators: Vec::new(),
                    is_mut: false,
                    pat: original,
                    ty: None,
                    value: Expr::Ident {
                        name,
                        line,
                        span: None,
                        mut_arg: false,
                    },
                    line,
                },
            );
        }
        rewrite::walk_block(self, body);
        self.active = outer;
    }
}

impl AstVisitorMut for Slots {
    fn visit_item(&mut self, item: &mut Item) {
        match item {
            Item::FnDecl(f) => {
                let outer = self.active.clone();
                for param in &mut f.params {
                    if let Some(default) = &mut param.default {
                        self.visit_expr(default);
                    }
                    self.parameters(&param.pat);
                }
                self.visit_block(&mut f.body);
                self.active = outer;
            }
            Item::TestDecl(test) if test.for_each.is_some() => {
                let outer = self.active.clone();
                if let Some((pat, iter)) = &mut test.for_each {
                    self.visit_expr(iter);
                    self.parameters(pat);
                }
                self.visit_block(&mut test.body);
                self.active = outer;
            }
            _ => rewrite::walk_item(self, item),
        }
    }

    fn visit_block(&mut self, block: &mut Block) {
        let outer = self.active.clone();
        rewrite::walk_block(self, block);
        self.active = outer;
    }

    fn visit_stmt(&mut self, stmt: &mut Stmt) {
        rewrite::walk_stmt(self, stmt);
        if let Stmt::Let { pat, .. } = stmt {
            self.pattern(pat);
        }
    }

    fn visit_expr(&mut self, expr: &mut Expr) {
        match expr {
            Expr::Ident { name, .. } => {
                if let Some(slot) = self.active.get(name) {
                    name.clone_from(slot);
                }
            }
            Expr::For {
                kind: ForKind::Each { pat, iter, .. },
                body,
                line,
            } => {
                self.visit_expr(iter);
                self.iteration(pat, body, *line);
            }
            Expr::Lambda { params, .. } => {
                let outer = self.active.clone();
                for (pat, _) in params {
                    self.pattern(pat);
                }
                rewrite::walk_expr(self, expr);
                self.active = outer;
            }
            _ => rewrite::walk_expr(self, expr),
        }
    }
}
