//! Hypergraph-backed compiler query DAG integration (`prpl_query::pipeline`).
//!
//! Exercises `eval_expand`, `eval_type_sig`, `eval_pir_fn`, `eval_opt_fn`, and `eval_cgu`
//! during production `prpl check` and `prpl build` compilation passes.

use prpl_pir::PirModule;
use prpl_query::pipeline::{eval_cgu, eval_expand, eval_opt_fn, eval_pir_fn, eval_type_sig};
use prpl_query::{QueryDb, current_exe_sha256};
use prpl_syntax::ast::{Item, Program};

fn fn_decl_items(prog: &Program) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for item in &prog.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        if let Item::FnDecl(fd) = inner {
            let dec_sig = fd
                .decorators
                .iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>()
                .join(",");
            let params = fd
                .params
                .iter()
                .map(|p| format!("{:?}:{:?}", p.pat, p.ty))
                .collect::<Vec<_>>()
                .join(",");
            let sig = format!("fn {}({params})->{:?}", fd.name, fd.ret);
            out.push((fd.name.clone(), dec_sig, sig));
        }
    }
    out
}

/// Execute `eval_expand` and `eval_type_sig` stages for `prpl check`.
pub(crate) fn record_check_pipeline(file: &str, prog: &Program) -> usize {
    let mut db = QueryDb::new(current_exe_sha256());
    let lock_digest = QueryDb::digest_bytes(file.as_bytes());
    let decls = fn_decl_items(prog);
    if decls.is_empty() {
        let d = QueryDb::digest_bytes(format!("module:{file}").as_bytes());
        let _ = eval_expand(&mut db, file, &d, "none", 1, || d.as_bytes().to_vec());
        let _ = eval_type_sig(&mut db, file, &lock_digest, &d, 1, || b"module:ok".to_vec());
        return db.graph().edge_count();
    }
    for (name, decs, sig) in &decls {
        let decl_id = format!("{file}::{name}");
        let sig_digest = QueryDb::digest_bytes(sig.as_bytes());
        let dec_digest = QueryDb::digest_bytes(decs.as_bytes());
        let (exp, _) = eval_expand(&mut db, &decl_id, &sig_digest, &dec_digest, 1, || {
            sig.as_bytes().to_vec()
        });
        let exp_digest = QueryDb::digest_bytes(&exp);
        let _ = eval_type_sig(&mut db, &decl_id, &lock_digest, &exp_digest, 1, || {
            sig.as_bytes().to_vec()
        });
    }
    db.graph().edge_count()
}

/// Execute all five compiler query DAG stages (`eval_expand`, `eval_type_sig`, `eval_pir_fn`,
/// `eval_opt_fn`, and `eval_cgu`) for `prpl build`.
pub(crate) fn record_build_pipeline(
    file: &str,
    prog: &Program,
    pir: &PirModule,
    opt_level: u8,
    backend: &str,
    target_flags: &str,
) -> usize {
    let mut db = QueryDb::new(current_exe_sha256());
    let lock_digest = QueryDb::digest_bytes(file.as_bytes());
    let mut sig_digests = std::collections::BTreeMap::new();

    for (name, decs, sig) in fn_decl_items(prog) {
        let decl_id = format!("{file}::{name}");
        let sig_digest = QueryDb::digest_bytes(sig.as_bytes());
        let dec_digest = QueryDb::digest_bytes(decs.as_bytes());
        let (exp, _) = eval_expand(&mut db, &decl_id, &sig_digest, &dec_digest, 1, || {
            sig.as_bytes().to_vec()
        });
        let exp_digest = QueryDb::digest_bytes(&exp);
        let (tsig, _) = eval_type_sig(&mut db, &decl_id, &lock_digest, &exp_digest, 1, || {
            sig.as_bytes().to_vec()
        });
        sig_digests.insert(name, QueryDb::digest_bytes(&tsig));
    }

    if pir.functions.is_empty() {
        let mod_key = format!("{file}::__main__");
        let base = QueryDb::digest_bytes(format!("stmts:{}", pir.main_stmts.len()).as_bytes());
        let (pir_bytes, _) = eval_pir_fn(&mut db, &mod_key, &base, "mono:0", 1, || {
            base.as_bytes().to_vec()
        });
        let pir_h = QueryDb::digest_bytes(&pir_bytes);
        let (opt_bytes, _) = eval_opt_fn(&mut db, &mod_key, &pir_h, opt_level, 1, || {
            pir_bytes.clone()
        });
        let opt_h = QueryDb::digest_bytes(&opt_bytes);
        let _ = eval_cgu(&mut db, backend, &mod_key, &opt_h, target_flags, 1, || {
            opt_bytes
        });
        return db.graph().edge_count();
    }

    for func in &pir.functions {
        let decl_id = format!("{file}::{}", func.name);
        let sig_h = sig_digests
            .get(&func.name)
            .cloned()
            .unwrap_or_else(|| QueryDb::digest_bytes(func.name.as_bytes()));
        let mono_h = format!("params:{}:stmts:{}", func.params.len(), func.body.len());
        let (pir_bytes, _) = eval_pir_fn(&mut db, &decl_id, &sig_h, &mono_h, 1, || {
            format!("{decl_id}:{mono_h}").into_bytes()
        });
        let pir_h = QueryDb::digest_bytes(&pir_bytes);
        let (opt_bytes, _) = eval_opt_fn(&mut db, &decl_id, &pir_h, opt_level, 1, || {
            pir_bytes.clone()
        });
        let opt_h = QueryDb::digest_bytes(&opt_bytes);
        let _ = eval_cgu(&mut db, backend, &decl_id, &opt_h, target_flags, 1, || {
            opt_bytes
        });
    }
    db.graph().edge_count()
}
