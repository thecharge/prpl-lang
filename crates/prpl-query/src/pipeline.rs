//! Compiler-native PRPL AST indexing and incremental query passes over `QueryDb`.
//!
//! Uses `prpl_syntax::{lex, parse, AstVisitor}` directly (zero regexes or string heuristics).

use crate::graph::HyperGraph;
use crate::red_green::{QueryDb, QueryStatus};
use crate::vector_embed::{NodeVectorRecord, embed_function_struct, embed_mut_site};
use prpl_constants::graph::{EDGE_IDX_MUT_SITE, VEC_KIND_FN_STRUCT};
use prpl_syntax::ast::{BinOp, Decorator, Expr, Item, Stmt};
use prpl_syntax::{
    AstVisitor, SyntaxKind, lex, parse, walk_expr, walk_item, walk_program, walk_stmt,
};

/// Canonical compilation cache matrix key binding every codegen/runtime axis.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct CacheMatrixKey {
    /// Target triple (e.g., `native-linux-musl`, `aarch64-linux-musl`).
    pub target_triple: String,
    /// Optimization level (`0`..=`3`).
    pub opt_level: u8,
    /// Memory engine (`tree`, `slab`, `heap`, `fixed_slab`).
    pub mem_engine: String,
    /// Backend identifier (`c11`, `llvm`, `wasm-lite`, `gpu`).
    pub backend: String,
    /// `AddressSanitizer` + `UBSan` enabled.
    pub sanitize: bool,
    /// `ThreadSanitizer` enabled.
    pub tsan: bool,
    /// Small binary mode (`-Os`).
    pub small: bool,
    /// Deterministic build flags enabled.
    pub deterministic: bool,
    /// Active compiler binary SHA-256 digest.
    pub compiler_sha: String,
}

impl CacheMatrixKey {
    /// Compute a canonical SHA-256 digest over all matrix axes and `content`.
    #[must_use]
    pub fn digest(&self, content: &str) -> String {
        let mut payload = Vec::with_capacity(content.len() + 256);
        payload.extend_from_slice(b"prpl-matrix-v1:");
        for part in [
            self.compiler_sha.as_str(),
            self.target_triple.as_str(),
            self.mem_engine.as_str(),
            self.backend.as_str(),
        ] {
            payload.extend_from_slice(part.as_bytes());
            payload.push(0);
        }
        payload.extend_from_slice(&[
            self.opt_level,
            u8::from(self.sanitize),
            u8::from(self.tsan),
            u8::from(self.small),
            u8::from(self.deterministic),
            0,
        ]);
        payload.extend_from_slice(content.as_bytes());
        QueryDb::digest_bytes(&payload)
    }
}

/// Deterministic PRPL quality and contract metrics computed over the real PRPL AST.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PrplFileReport {
    /// Total physical lines in the source file.
    pub lines: usize,
    /// Functions whose cyclomatic complexity exceeds 15.
    pub over_cc_15: Vec<(String, u64)>,
    /// Number of `@requires`/`@ensures`/`prove` contract clauses indexed.
    pub contracts: usize,
    /// Number of indexed AST call sites.
    pub calls: usize,
    /// Number of indexed AST mutable sites.
    pub mutable_sites: usize,
    /// Duplicate function body groups `(body_hash, [fn_names...])`.
    pub duplicate_bodies: Vec<(String, Vec<String>)>,
    /// Unreferenced non-exported, non-`main` functions (dead-code candidates).
    pub dead_functions: Vec<String>,
    /// Number of syntax diagnostics encountered while parsing this file (`Task 4.7`).
    pub parse_errors: usize,
    /// Canonical lexer-stripped SHA-256 digest (comments/layout ignored, strings preserved).
    pub trivia_digest: String,
}

/// Strip PRPL comments and layout tokens using `prpl_syntax::lex` (preserves string literals).
#[must_use]
pub fn strip_trivia(src: &str) -> String {
    let (tokens, _) = lex(src, "<trivia>");
    let mut out = String::with_capacity(src.len());
    for tok in tokens {
        if tok.kind.is_trivia() || matches!(tok.kind, SyntaxKind::Newline | SyntaxKind::Eof) {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&src[tok.span.start..tok.span.end]);
    }
    out
}

/// Index a PRPL source file via `prpl_syntax::parse` and `AstVisitor` into the 3-table hypergraph.
pub fn index_prpl_source(graph: &mut HyperGraph, file: &str, src: &str) -> PrplFileReport {
    let mut ignored = Vec::new();
    index_prpl_source_with_vectors(graph, &mut ignored, file, src)
}

/// Index a PRPL source file and emit SQ8 `fn_struct_v1` / `mut_site_v1` vectors.
pub fn index_prpl_source_with_vectors(
    graph: &mut HyperGraph,
    vectors: &mut Vec<NodeVectorRecord>,
    file: &str,
    src: &str,
) -> PrplFileReport {
    let fkey = format!("file_ast:{file}");
    let trivia = strip_trivia(src);
    let trivia_digest = QueryDb::digest_bytes(trivia.as_bytes());
    let lines = src.lines().count();
    graph.add_edge(
        &[
            "idx:file_ast",
            &fkey,
            &format!("trivia:{trivia_digest}"),
            if lines > 1000 {
                "loc_bucket:over_1000"
            } else {
                "loc_bucket:ok"
            },
        ],
        lines as u64,
        0,
    );
    let parsed = parse(src, file);
    #[cfg(not(target_arch = "wasm32"))]
    crate::loop_leak::index_prpl_loop_leaks(graph, file, &parsed.program);
    let mut indexer = AstIndexer {
        graph,
        vectors,
        rel_file: file,
        fkey: &fkey,
        src,
        cur_decl: None,
        cur_cc: 1,
        in_export: false,
        defined_private: Vec::new(),
        called_names: std::collections::BTreeSet::new(),
        body_groups: std::collections::BTreeMap::new(),
        report: PrplFileReport {
            lines,
            parse_errors: parsed.diags.len(),
            trivia_digest,
            ..Default::default()
        },
    };
    walk_program(&mut indexer, &parsed.program);
    for (hash, names) in indexer.body_groups {
        if names.len() > 1 {
            indexer.report.duplicate_bodies.push((hash, names));
        }
    }
    for name in indexer.defined_private {
        if name != "main" && !indexer.called_names.contains(&name) {
            indexer.report.dead_functions.push(name);
        }
    }
    indexer.report
}

struct AstIndexer<'a> {
    graph: &'a mut HyperGraph,
    vectors: &'a mut Vec<NodeVectorRecord>,
    rel_file: &'a str,
    fkey: &'a str,
    src: &'a str,
    cur_decl: Option<String>,
    cur_cc: u64,
    in_export: bool,
    defined_private: Vec<String>,
    called_names: std::collections::BTreeSet<String>,
    body_groups: std::collections::BTreeMap<String, Vec<String>>,
    report: PrplFileReport,
}

impl AstIndexer<'_> {
    fn index_decorators(&mut self, decorators: &[Decorator]) {
        for dec in decorators {
            if matches!(dec.name.as_str(), "requires" | "ensures") {
                self.report.contracts += 1;
                self.graph.add_edge(
                    &[
                        "idx:contract",
                        self.fkey,
                        &format!("dec:{}", dec.name),
                        &format!("line:{}", dec.line),
                    ],
                    1,
                    0,
                );
            }
        }
    }

    fn record_branch(&mut self, line: usize) {
        self.cur_cc += 1;
        let decl = self.cur_decl.as_deref().unwrap_or(self.fkey);
        self.graph.add_edge(
            &["idx:branch", self.fkey, decl, &format!("line:{line}")],
            1,
            0,
        );
    }

    fn record_mut_site(&mut self, kind: &str, line: usize) {
        self.report.mutable_sites += 1;
        let decl = self.cur_decl.as_deref().unwrap_or(self.fkey);
        let mut_hash =
            QueryDb::digest_bytes(format!("{}::{decl}::{kind}::{line}", self.rel_file).as_bytes());
        let short_id = &mut_hash[..16];
        let file_node = format!("file:{}", self.rel_file);
        self.graph.add_edge(
            &[
                EDGE_IDX_MUT_SITE,
                &file_node,
                decl,
                "lang:prpl",
                kind,
                &format!("mut_id:{short_id}"),
                &format!("line:{line}"),
            ],
            1,
            0,
        );
        self.vectors.push(embed_mut_site(
            format!("mut:{}::{short_id}", self.rel_file),
            kind,
            decl,
            line,
        ));
    }
    fn visit_fn_decl(&mut self, item: &Item, fd: &prpl_syntax::ast::FnDecl) {
        self.index_decorators(&fd.decorators);
        if !self.in_export {
            self.defined_private.push(fd.name.clone());
        }
        let body_src: String = self
            .src
            .lines()
            .skip(fd.line.saturating_sub(1))
            .take(fd.end_line.saturating_sub(fd.line).saturating_add(1))
            .collect::<Vec<_>>()
            .join("\n");
        let body_toks = strip_trivia(&body_src);
        let body_only = body_toks
            .find('{')
            .map_or(body_toks.as_str(), |i| &body_toks[i..]);
        let body_hash = QueryDb::digest_bytes(body_only.as_bytes());
        self.body_groups
            .entry(body_hash.clone())
            .or_default()
            .push(fd.name.clone());
        let prev = self
            .cur_decl
            .replace(format!("decl_raw:{}::{}", self.fkey, fd.name));
        let prev_cc = std::mem::replace(&mut self.cur_cc, 1);
        walk_item(self, item);
        let cc = std::mem::replace(&mut self.cur_cc, prev_cc);
        let dkey = self.cur_decl.take().unwrap_or_default();
        self.cur_decl = prev;
        let bucket = if cc > 15 {
            self.report.over_cc_15.push((fd.name.clone(), cc));
            "cc_bucket:over_15"
        } else {
            "cc_bucket:ok"
        };
        let fn_lines = fd.end_line.saturating_sub(fd.line).saturating_add(1);
        let bnode = format!("fn_body:{body_hash}");
        self.graph.add_edge(
            &["idx:decl_raw", self.fkey, &dkey, bucket, &bnode],
            cc,
            fn_lines as u64,
        );
        let fn_key = format!("fn:{}::{}", self.rel_file, fd.name);
        let is_pure =
            fd.decorators.iter().any(|d| d.name == "pure") && !fd.params.iter().any(|p| p.is_mut);
        let effect_tag = if is_pure {
            "effect:pure"
        } else {
            "effect:impure"
        };
        let ro_bits: String = fd
            .params
            .iter()
            .map(|p| if is_pure && !p.is_mut { '1' } else { '0' })
            .collect();
        self.graph.add_edge(
            &[
                "idx:fn_summary",
                &fn_key,
                &format!("sym:{}", fd.name),
                effect_tag,
                &format!("readonly:{ro_bits}"),
            ],
            1,
            0,
        );
        let (qvec, body_t2_hash) = embed_function_struct(&body_src, cc, fn_lines, 1);
        self.vectors.push(NodeVectorRecord {
            node_key: fn_key,
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec,
            body_t2_hash,
        });
    }
}

impl AstVisitor for AstIndexer<'_> {
    fn visit_item(&mut self, item: &Item) {
        match item {
            Item::Use { path, line, .. } => {
                self.graph.add_edge(
                    &[
                        "idx:use",
                        self.fkey,
                        &format!("use:{path}"),
                        &format!("line:{line}"),
                    ],
                    1,
                    0,
                );
            }
            Item::Export { decorators, .. } => {
                self.index_decorators(decorators);
                let prev = std::mem::replace(&mut self.in_export, true);
                walk_item(self, item);
                self.in_export = prev;
            }
            Item::FnDecl(fd) => self.visit_fn_decl(item, fd),
            Item::ProveDecl(pd) => {
                self.report.contracts += 1;
                self.graph.add_edge(
                    &[
                        "idx:contract",
                        self.fkey,
                        "dec:prove",
                        &format!("line:{}", pd.line),
                    ],
                    1,
                    0,
                );
                walk_item(self, item);
            }
            _ => walk_item(self, item),
        }
    }

    fn visit_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::If { line, .. } => {
                self.record_branch(*line);
                self.record_mut_site("mut_op:cond", *line);
            }
            Stmt::Return { line, .. } => {
                self.record_mut_site("mut_op:return", *line);
            }
            Stmt::Let { .. }
            | Stmt::Assign { .. }
            | Stmt::Yield { .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. }
            | Stmt::Expr { .. } => {}
        }
        walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Binary { op, line, .. } => {
                if matches!(op, BinOp::And | BinOp::Or) {
                    self.record_branch(*line);
                }
                if !matches!(op, BinOp::Bit(_)) {
                    self.record_mut_site("mut_op:binary", *line);
                }
            }
            Expr::Call { callee, line, .. } => {
                self.report.calls += 1;
                let target = if let Expr::Ident { name, .. } = callee.as_ref() {
                    self.called_names.insert(name.clone());
                    name.as_str()
                } else {
                    "<expr>"
                };
                let decl = self.cur_decl.as_deref().unwrap_or(self.fkey);
                self.graph.add_edge(
                    &[
                        "idx:call",
                        decl,
                        &format!("callee:{target}"),
                        &format!("line:{line}"),
                    ],
                    1,
                    0,
                );
            }
            Expr::For { line, .. } | Expr::Ternary { line, .. } | Expr::Or { line, .. } => {
                self.record_branch(*line);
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
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Pipe { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. } => {}
        }
        walk_expr(self, expr);
    }
}

/// Evaluate a decorator-aware expansion query (`52.2b`).
pub fn eval_expand<F>(
    db: &mut QueryDb,
    decl: &str,
    decl_digest: &str,
    decorator_digest: &str,
    elapsed_ns: u64,
    compute: F,
) -> (Vec<u8>, QueryStatus)
where
    F: FnOnce() -> Vec<u8>,
{
    let key = format!("{decl_digest}:{decorator_digest}");
    db.eval("expand", decl, &key, elapsed_ns, compute)
}

/// Evaluate a split `type_sig` query (`52.3b`) whose early cutoff keeps callers green.
pub fn eval_type_sig<F>(
    db: &mut QueryDb,
    decl: &str,
    pkg_lock_digest: &str,
    sig_source_digest: &str,
    elapsed_ns: u64,
    compute: F,
) -> (Vec<u8>, QueryStatus)
where
    F: FnOnce() -> Vec<u8>,
{
    let key = format!("{pkg_lock_digest}:{sig_source_digest}");
    db.eval("type_sig", decl, &key, elapsed_ns, compute)
}

/// Evaluate a per-function `type_body` query (`52.3b`).
pub fn eval_type_body<F>(
    db: &mut QueryDb,
    decl: &str,
    body_digest: &str,
    callee_sigs_digest: &str,
    elapsed_ns: u64,
    compute: F,
) -> (Vec<u8>, QueryStatus)
where
    F: FnOnce() -> Vec<u8>,
{
    let key = format!("{body_digest}:{callee_sigs_digest}");
    db.eval("type_body", decl, &key, elapsed_ns, compute)
}

/// Evaluate a per-function PIR lowering query (`52.4a`).
pub fn eval_pir_fn<F>(
    db: &mut QueryDb,
    decl: &str,
    type_body_digest: &str,
    mono_digest: &str,
    elapsed_ns: u64,
    compute: F,
) -> (Vec<u8>, QueryStatus)
where
    F: FnOnce() -> Vec<u8>,
{
    let key = format!("{type_body_digest}:{mono_digest}");
    db.eval("pir_fn", decl, &key, elapsed_ns, compute)
}

/// Evaluate a per-function PIR optimizer query (`52.4b`).
pub fn eval_opt_fn<F>(
    db: &mut QueryDb,
    decl: &str,
    pir_digest: &str,
    opt_level: u8,
    elapsed_ns: u64,
    compute: F,
) -> (Vec<u8>, QueryStatus)
where
    F: FnOnce() -> Vec<u8>,
{
    let key = format!("{pir_digest}:O{opt_level}");
    db.eval("opt_fn", decl, &key, elapsed_ns, compute)
}

/// Evaluate a per-obligation SMT proof query (`52.5`).
pub fn eval_smt_obligation<F>(
    db: &mut QueryDb,
    obligation: &str,
    contract_digest: &str,
    z3_version: &str,
    elapsed_ns: u64,
    compute: F,
) -> (Vec<u8>, QueryStatus)
where
    F: FnOnce() -> Vec<u8>,
{
    let key = format!("{contract_digest}:{z3_version}");
    db.eval("smt_obligation", obligation, &key, elapsed_ns, compute)
}

/// Evaluate a per-function backend CGU object query (`52.6a` C11 / `52.6b` LLVM).
pub fn eval_cgu<F>(
    db: &mut QueryDb,
    backend: &str,
    decl: &str,
    pir_digest: &str,
    target_flags: &str,
    elapsed_ns: u64,
    compute: F,
) -> (Vec<u8>, QueryStatus)
where
    F: FnOnce() -> Vec<u8>,
{
    let pass = format!("cgu_{backend}");
    let key = format!("{pir_digest}:{target_flags}");
    db.eval(&pass, decl, &key, elapsed_ns, compute)
}

/// Production incremental compiler query DAG driver (`HGRAPH-03`, Task 16.11).
///
/// Enforces exact dependency tracking, OR invalidation (any changed tail invalidates
/// dependents), exact early cutoff when recomputed outputs match prior digests, and
/// toggleable `cache_enabled` mode for cache-on vs cache-off oracle parity verification.
#[derive(Debug)]
pub struct CompilerDagDriver {
    db: QueryDb,
    cache_enabled: bool,
    output_digests: std::collections::BTreeMap<String, String>,
    dep_edges: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    recompute_count: usize,
}

impl CompilerDagDriver {
    /// Construct a compiler DAG driver bound to `compiler_digest`.
    /// Set `cache_enabled = false` for oracle parity verification.
    #[must_use]
    pub fn new(compiler_digest: impl Into<String>, cache_enabled: bool) -> Self {
        Self {
            db: QueryDb::new(compiler_digest),
            cache_enabled,
            output_digests: std::collections::BTreeMap::new(),
            dep_edges: std::collections::BTreeMap::new(),
            recompute_count: 0,
        }
    }

    /// Total number of `compute` closures actually executed by this driver.
    #[must_use]
    pub const fn recompute_count(&self) -> usize {
        self.recompute_count
    }

    /// Read the recorded output digest for a node key (`"<pass>:<subject>"`).
    #[must_use]
    pub fn output_digest(&self, node: &str) -> Option<&str> {
        self.output_digests.get(node).map(String::as_str)
    }

    /// Read recorded dependency tails for `head`.
    #[must_use]
    pub fn dependencies_of(&self, head: &str) -> Option<&std::collections::BTreeSet<String>> {
        self.dep_edges.get(head)
    }

    fn combine_deps(&mut self, head: &str, base_key: &str, deps: &[&str]) -> String {
        let entry = self.dep_edges.entry(head.to_owned()).or_default();
        entry.clear();
        let mut buf = String::from(base_key);
        for &dep in deps {
            entry.insert(dep.to_owned());
            let d = self
                .output_digests
                .get(dep)
                .map_or("missing", String::as_str);
            buf.push('|');
            buf.push_str(dep);
            buf.push('=');
            buf.push_str(d);
        }
        QueryDb::digest_bytes(buf.as_bytes())
    }

    fn run_node<F>(
        &mut self,
        node_key: String,
        eval_fn: impl FnOnce(&mut QueryDb, Box<dyn FnOnce() -> Vec<u8> + '_>) -> (Vec<u8>, QueryStatus),
        compute: F,
    ) -> (Vec<u8>, QueryStatus)
    where
        F: FnOnce() -> Vec<u8>,
    {
        if !self.cache_enabled {
            self.recompute_count += 1;
            let bytes = compute();
            let digest = QueryDb::digest_bytes(&bytes);
            self.output_digests.insert(node_key, digest);
            return (bytes, QueryStatus::RedChanged);
        }
        let mut ran = false;
        let (bytes, status) = eval_fn(
            &mut self.db,
            Box::new(|| {
                ran = true;
                compute()
            }),
        );
        if ran {
            self.recompute_count += 1;
        }
        let digest = QueryDb::digest_bytes(&bytes);
        self.output_digests.insert(node_key, digest);
        (bytes, status)
    }

    /// Execute `expand` with explicit dependency tails (OR invalidation + cutoff).
    pub fn expand<F>(
        &mut self,
        decl: &str,
        decl_digest: &str,
        decorator_digest: &str,
        deps: &[&str],
        compute: F,
    ) -> (Vec<u8>, QueryStatus)
    where
        F: FnOnce() -> Vec<u8>,
    {
        let node = format!("expand:{decl}");
        let dep_key = self.combine_deps(&node, decl_digest, deps);
        self.run_node(
            node,
            |db, f| eval_expand(db, decl, &dep_key, decorator_digest, 1, f),
            compute,
        )
    }

    /// Execute `type_sig` with explicit dependency tails (early cutoff keeps callers green).
    pub fn type_sig<F>(
        &mut self,
        decl: &str,
        pkg_lock_digest: &str,
        sig_digest: &str,
        deps: &[&str],
        compute: F,
    ) -> (Vec<u8>, QueryStatus)
    where
        F: FnOnce() -> Vec<u8>,
    {
        let node = format!("type_sig:{decl}");
        let dep_key = self.combine_deps(&node, sig_digest, deps);
        self.run_node(
            node,
            |db, f| eval_type_sig(db, decl, pkg_lock_digest, &dep_key, 1, f),
            compute,
        )
    }

    /// Execute `type_body` with explicit dependency tails (OR invalidation).
    pub fn type_body<F>(
        &mut self,
        decl: &str,
        body_digest: &str,
        deps: &[&str],
        compute: F,
    ) -> (Vec<u8>, QueryStatus)
    where
        F: FnOnce() -> Vec<u8>,
    {
        let node = format!("type_body:{decl}");
        let dep_key = self.combine_deps(&node, body_digest, deps);
        self.run_node(
            node,
            |db, f| eval_type_body(db, decl, body_digest, &dep_key, 1, f),
            compute,
        )
    }

    /// Execute `pir_fn` with explicit dependency tails.
    pub fn pir_fn<F>(
        &mut self,
        decl: &str,
        mono_digest: &str,
        deps: &[&str],
        compute: F,
    ) -> (Vec<u8>, QueryStatus)
    where
        F: FnOnce() -> Vec<u8>,
    {
        let node = format!("pir_fn:{decl}");
        let dep_key = self.combine_deps(&node, mono_digest, deps);
        self.run_node(
            node,
            |db, f| eval_pir_fn(db, decl, &dep_key, mono_digest, 1, f),
            compute,
        )
    }

    /// Execute `opt_fn` with explicit dependency tails.
    pub fn opt_fn<F>(
        &mut self,
        decl: &str,
        opt_level: u8,
        deps: &[&str],
        compute: F,
    ) -> (Vec<u8>, QueryStatus)
    where
        F: FnOnce() -> Vec<u8>,
    {
        let node = format!("opt_fn:{decl}");
        let dep_key = self.combine_deps(&node, &format!("O{opt_level}"), deps);
        self.run_node(
            node,
            |db, f| eval_opt_fn(db, decl, &dep_key, opt_level, 1, f),
            compute,
        )
    }

    /// Execute `cgu` with explicit dependency tails.
    pub fn cgu<F>(
        &mut self,
        backend: &str,
        decl: &str,
        target_flags: &str,
        deps: &[&str],
        compute: F,
    ) -> (Vec<u8>, QueryStatus)
    where
        F: FnOnce() -> Vec<u8>,
    {
        let node = format!("cgu_{backend}:{decl}");
        let dep_key = self.combine_deps(&node, target_flags, deps);
        self.run_node(
            node,
            |db, f| eval_cgu(db, backend, decl, &dep_key, target_flags, 1, f),
            compute,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trivia_edits_cut_off_while_token_edits_invalidate() {
        let mut g = HyperGraph::new();
        let v1 = "@requires(x >= 0)\nfn add(x: int): int {\n  return x + 1\n}\n";
        let v2 = "// comment added\n@requires(x >= 0)\nfn add(x: int): int {\n    return x + 1  // trailing\n}\n";
        let v3 = "@requires(x >= 0)\nfn add(x: int): int {\n  return x + 2\n}\n";
        let r1 = index_prpl_source(&mut g, "math.prpl", v1);
        let r2 = index_prpl_source(&mut g, "math.prpl", v2);
        let r3 = index_prpl_source(&mut g, "math.prpl", v3);
        assert_eq!(r1.trivia_digest, r2.trivia_digest);
        assert_ne!(r1.trivia_digest, r3.trivia_digest);
        assert_eq!(r1.contracts, 1);
        assert!(r1.mutable_sites >= 1);
    }

    #[test]
    fn decorator_type_sig_pir_opt_smt_and_cgu_cutoff_behave_accurately() {
        let mut db = QueryDb::new("exe-sha-v1");
        // 52.2b: decorator edit invalidates decorated decl, unrelated stays green.
        let (_, s1) = eval_expand(&mut db, "f", "d1", "dec-v1", 10, || b"exp1".to_vec());
        let (_, s2) = eval_expand(&mut db, "g", "d2", "none", 10, || b"exp2".to_vec());
        assert_eq!((s1, s2), (QueryStatus::RedChanged, QueryStatus::RedChanged));
        let (_, s3) = eval_expand(&mut db, "f", "d1", "dec-v2", 10, || b"exp1-new".to_vec());
        let (_, s4) = eval_expand(&mut db, "g", "d2", "none", 10, || unreachable!());
        assert_eq!((s3, s4), (QueryStatus::RedChanged, QueryStatus::GreenHit));

        // 52.3b: body-only edit keeps type_sig green -> caller type_body stays green!
        let (sig1, _) = eval_type_sig(&mut db, "f", "lock1", "sig-v1", 5, || b"int->int".to_vec());
        let sig_hash = QueryDb::digest_bytes(&sig1);
        let (_, cb1) = eval_type_body(&mut db, "caller", "body1", &sig_hash, 5, || b"ok".to_vec());
        assert_eq!(cb1, QueryStatus::RedChanged);
        let (sig2, st) = eval_type_sig(&mut db, "f", "lock1", "sig-v1-comment", 5, || {
            b"int->int".to_vec()
        });
        assert_eq!(st, QueryStatus::GreenCutoff);
        let (_, cb2) = eval_type_body(
            &mut db,
            "caller",
            "body1",
            &QueryDb::digest_bytes(&sig2),
            5,
            || unreachable!(),
        );
        assert_eq!(cb2, QueryStatus::GreenHit);

        // 52.4a & 52.4b & 52.6a/b: PIR, Opt, C11/LLVM CGU reuse.
        let (pir, _) = eval_pir_fn(&mut db, "f", "tb1", "m1", 20, || b"pir-f".to_vec());
        let pir_h = QueryDb::digest_bytes(&pir);
        let (opt, _) = eval_opt_fn(&mut db, "f", &pir_h, 2, 15, || b"opt-f".to_vec());
        let (_, opt_hit) = eval_opt_fn(&mut db, "f", &pir_h, 2, 15, || unreachable!());
        assert_eq!(opt_hit, QueryStatus::GreenHit);
        let opt_h = QueryDb::digest_bytes(&opt);
        let (_, c1) = eval_cgu(&mut db, "c11", "f", &opt_h, "x86_64", 100, || {
            b"obj-f".to_vec()
        });
        let (_, c2) = eval_cgu(
            &mut db,
            "c11",
            "f",
            &opt_h,
            "x86_64",
            100,
            || unreachable!(),
        );
        let (_, l1) = eval_cgu(&mut db, "llvm", "f", &opt_h, "x86_64", 100, || {
            b"bc-f".to_vec()
        });
        assert_eq!(
            (c1, c2, l1),
            (
                QueryStatus::RedChanged,
                QueryStatus::GreenHit,
                QueryStatus::RedChanged
            )
        );

        // 52.5: SMT obligation caches on (contract, z3_version), misses on Z3 upgrade.
        let mut z3_calls = 0usize;
        let (_, z1) = eval_smt_obligation(&mut db, "f::req0", "c1", "z3-4.13.4", 50, || {
            z3_calls += 1;
            b"proved".to_vec()
        });
        let (_, z2) = eval_smt_obligation(&mut db, "f::req0", "c1", "z3-4.13.4", 50, || {
            z3_calls += 1;
            b"proved".to_vec()
        });
        let (_, z3) = eval_smt_obligation(&mut db, "f::req0", "c1", "z3-5.5.0", 50, || {
            z3_calls += 1;
            b"proved".to_vec()
        });
        assert_eq!(z3_calls, 2);
        assert_eq!(
            (z1, z2, z3),
            (
                QueryStatus::RedChanged,
                QueryStatus::GreenHit,
                QueryStatus::GreenCutoff
            )
        );
    }
}
