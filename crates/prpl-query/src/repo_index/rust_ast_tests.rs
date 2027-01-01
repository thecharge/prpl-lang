use super::index_file;
use crate::graph::HyperGraph;
use prpl_constants::graph::EDGE_IDX_IR_MATCH;

fn ir_match_tags(src: &str) -> Vec<String> {
    let mut graph = HyperGraph::new();
    index_file(
        &mut graph,
        "crates/demo/src/lib.rs",
        "file:crates/demo/src/lib.rs",
        src.as_bytes(),
    );
    let mut tags: Vec<String> = graph
        .edges_for_key(EDGE_IDX_IR_MATCH)
        .into_iter()
        .filter_map(|e| e.nodes.get(2))
        .filter_map(|id| graph.node_key(id))
        .map(|k| String::from_utf8_lossy(k).into_owned())
        .collect();
    tags.sort_by_key(|t| {
        t.split(':')
            .nth(3)
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(0)
    });
    tags
}

#[test]
fn string_literal_wildcard_arms_are_classified_as_explicit() {
    let src = r##"
fn label_non_empty(e: &Expr) -> &'static str {
    match e {
        Expr::Literal(_) => "lit",
        _ => "other",
    }
}

fn label_empty(e: &Expr) -> &'static str {
    match e {
        Expr::Literal(_) => "lit",
        _ => "",
    }
}

fn label_braced_and_raw(e: &Expr) -> &'static str {
    match e {
        Expr::Literal(_) => "lit",
        _ => { r#"raw"# },
    }
}
"##;
    let tags = ir_match_tags(src);
    assert_eq!(tags.len(), 3, "expected 3 match tags, got {tags:?}");
    for tag in &tags {
        assert!(
            tag.ends_with(":explicit"),
            "string literal wildcard arm must be classified as explicit, got {tag}"
        );
    }
}

#[test]
fn genuine_silent_wildcard_arms_remain_flagged() {
    let src = r"
fn silent_empty_block(s: &Stmt) {
    match s {
        Stmt::Return(_) => {}
        _ => {}
    }
}

fn silent_empty_comment(s: &Stmt) {
    match s {
        Stmt::Return(_) => {}
        _ => { /* intentionally ignored */ }
    }
}

fn silent_false(e: &Expr) -> bool {
    match e {
        Expr::Literal(_) => true,
        _ => false,
    }
}

fn silent_ok_unit(s: &Stmt) -> Result<(), ()> {
    match s {
        Stmt::Return(_) => Ok(()),
        _ => Ok(()),
    }
}
";
    let tags = ir_match_tags(src);
    assert_eq!(tags.len(), 4, "expected 4 match tags, got {tags:?}");
    assert!(tags[0].ends_with(":silent_empty"), "got {:?}", tags[0]);
    assert!(tags[1].ends_with(":silent_empty"), "got {:?}", tags[1]);
    assert!(tags[2].ends_with(":silent_false"), "got {:?}", tags[2]);
    assert!(tags[3].ends_with(":silent_ok_unit"), "got {:?}", tags[3]);
}
