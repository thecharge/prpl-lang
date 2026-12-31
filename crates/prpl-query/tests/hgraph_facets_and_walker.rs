#![forbid(unsafe_code)]
//! Regression tests for `HGRAPH-01` (`SymbolFacets::from_source`) and `HGRAPH-05`
//! (`walker::index_cargo_deps` on pure PRPL repositories without `Cargo.toml` or `cargo`).

use prpl_query::red_green::{FacetKind, SymbolFacets};
use prpl_query::repo_index::index_repo;
use prpl_query::sqlite_store::SqliteHyperGraph;
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("prpl_hg_{tag}_{}", prpl_query::uuid_v7()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn symbol_facets_from_source_single_line_body_edit_changes_ir_not_debug_only() {
    let v1 = "export fn helper(x: int): int { return x + 1 }";
    let v2 = "export fn helper(x: int): int { return x + 2 }";
    let f1 = SymbolFacets::from_source(v1);
    let f2 = SymbolFacets::from_source(v2);

    let diff = f1.diff(&f2);
    assert!(
        diff.contains(&FacetKind::Ir),
        "single-line body edit must change Ir facet, got {diff:?}"
    );
    assert!(
        !diff.contains(&FacetKind::Abi),
        "single-line body edit must preserve Abi facet, got {diff:?}"
    );
    assert_ne!(diff, vec![FacetKind::Debug]);
}

#[test]
fn symbol_facets_from_source_same_line_lambda_and_decorators_change_ir() {
    let lam1 = "export fn apply(xs: int[]): int[] { return xs.map(x => x + 1) }";
    let lam2 = "export fn apply(xs: int[]): int[] { return xs.map(x => x + 2) }";
    let fl1 = SymbolFacets::from_source(lam1);
    let fl2 = SymbolFacets::from_source(lam2);
    assert!(fl1.diff(&fl2).contains(&FacetKind::Ir));
    assert!(!fl1.diff(&fl2).contains(&FacetKind::Abi));

    let top_lam1 = "let inc = (x: int) => x + 1";
    let top_lam2 = "let inc = (x: int) => x + 2";
    assert!(
        SymbolFacets::from_source(top_lam1)
            .diff(&SymbolFacets::from_source(top_lam2))
            .contains(&FacetKind::Ir)
    );

    let dec1 = "@pure\nexport fn calc(x: int): int { return x + 1 }";
    let dec2 = "@allow_unsafe\nexport fn calc(x: int): int { return x + 1 }";
    let fd1 = SymbolFacets::from_source(dec1);
    let fd2 = SymbolFacets::from_source(dec2);
    assert!(fd1.diff(&fd2).contains(&FacetKind::Ir));

    let inline_dec1 = "@pure export fn calc(x: int): int { return x + 1 }";
    let inline_dec2 = "@impure export fn calc(x: int): int { return x + 1 }";
    let inline_a = SymbolFacets::from_source(inline_dec1);
    let inline_b = SymbolFacets::from_source(inline_dec2);
    assert!(inline_a.diff(&inline_b).contains(&FacetKind::Ir));
}

#[test]
fn symbol_facets_from_source_comment_like_string_literals_and_multi_function_files() {
    let url1 = "export fn endpoint(): text { return \"https://example.com/v1\" }";
    let url2 = "export fn endpoint(): text { return \"https://example.com/v2\" }";
    let fu1 = SymbolFacets::from_source(url1);
    let fu2 = SymbolFacets::from_source(url2);
    assert!(
        fu1.diff(&fu2).contains(&FacetKind::Ir),
        "URL string with // must not be truncated as comment"
    );

    let blk1 = "export fn marker(): text { return \"a /* 1 */ b\" }";
    let blk2 = "export fn marker(): text { return \"a /* 2 */ b\" }";
    assert!(
        SymbolFacets::from_source(blk1)
            .diff(&SymbolFacets::from_source(blk2))
            .contains(&FacetKind::Ir)
    );

    let multi_base = "export fn first(x: int): int { return x + 1 }\nexport fn second(y: int): int { return y + 2 }\n";
    let multi_body = "export fn first(x: int): int { return x + 1 }\nexport fn second(y: int): int { return y + 3 }\n";
    let multi_abi = "export fn first(x: int): int { return x + 1 }\nexport fn second(y: float): float { return y + 2 }\n";
    let multi_comment = "// note\nexport fn first(x: int): int { return x + 1 }\nexport fn second(y: int): int { return y + 2 }\n";

    let fb = SymbolFacets::from_source(multi_base);
    let f_body = SymbolFacets::from_source(multi_body);
    let f_abi = SymbolFacets::from_source(multi_abi);
    let f_comment = SymbolFacets::from_source(multi_comment);

    assert!(fb.diff(&f_body).contains(&FacetKind::Ir));
    assert!(!fb.diff(&f_body).contains(&FacetKind::Abi));
    assert!(fb.diff(&f_abi).contains(&FacetKind::Abi));
    assert!(!fb.diff(&f_abi).contains(&FacetKind::Ir));
    assert_eq!(fb.diff(&f_comment), vec![FacetKind::Debug]);
}

#[test]
fn pure_prpl_repo_without_cargo_toml_indexes_cleanly() {
    let dir = TempDir::new("pure_prpl_no_cargo");
    let manifest = prpl_test_support::ManifestBuilder::new("pure_app", "0.1.0")
        .level(2)
        .build_toml();
    std::fs::write(dir.path().join("pkg.toml"), manifest).expect("write pkg.toml");
    std::fs::write(
        dir.path().join("main.prpl"),
        "export fn main(): int { return 0 }\n",
    )
    .expect("write main.prpl");

    let db_path = dir.path().join("graph.db");
    let mut store = SqliteHyperGraph::open(&db_path).expect("open sqlite");
    let summary = index_repo(&mut store, dir.path())
        .expect("pure PRPL repo without Cargo.toml must index cleanly");
    assert!(
        summary.scanned >= 1,
        "expected at least 1 indexed PRPL file, got {}",
        summary.scanned
    );
}
