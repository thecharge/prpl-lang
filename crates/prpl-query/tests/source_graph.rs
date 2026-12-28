//! Exercise the ordered incidence records consumed by the CLI and the browser.
use prpl_query::{
    HyperEdge, HyperGraph, QueryDb, QueryStatus, QueryStore, index_prpl_source, strip_trivia,
};

#[test]
fn shared_nodes_keep_order_and_multiplicity() {
    let mut graph = HyperGraph::new();
    let a = graph.intern_key("a'λ");
    let b = graph.intern_key("b");
    let first = graph.record_edge(&["b", "a'λ", "b"], 7, 23);
    let second = graph.record_edge(&["a'λ"], 3, 5);
    assert_ne!(first, second);
    assert_eq!(graph.total_nodes(), 2);
    let mut nodes = [
        (a.as_str(), "a'λ".as_bytes()),
        (b.as_str(), b"b".as_slice()),
    ];
    nodes.sort();
    assert_eq!(graph.nodes().collect::<Vec<_>>(), nodes);
    assert_eq!(graph.total_edges(), 2);
    assert_eq!(graph.edges().count(), 2);
    assert_eq!(graph.node_key(&a), Some("a'λ".as_bytes()));
    assert_eq!(graph.node_key("missing"), None);
    assert_eq!(graph.edges_for_key("a'λ").len(), 2);
    assert!(graph.edges_for_key("absent").is_empty());
    let edges = graph.edges_for_key("b");
    assert_eq!(edges.len(), 1);
    let edge = edges[0];
    assert_eq!(edge.id, first);
    assert_eq!((edge.samples, edge.total_ns), (7, 23));
    assert_eq!(edge.nodes, [b.clone(), a, b]);
    check_sql(&graph.to_sqlite_sql(), &first, &second);
}

fn check_sql(sql: &str, first: &str, second: &str) {
    assert!(sql.contains("6127cebb"));
    assert_eq!(sql.matches("INSERT INTO incidence(").count(), 4);
    for (id, metrics, count) in [(first, "7,23", 3), (second, "3,5", 1)] {
        assert!(sql.contains(&format!(
            "edges(id,samples,total_ns) VALUES('{id}',{metrics});"
        )));
        assert!(sql.contains(&format!("DELETE FROM incidence WHERE edge_id='{id}';")));
        let rows = format!("INSERT INTO incidence(edge_id,node_id,position) VALUES('{id}',");
        assert_eq!(sql.matches(&rows).count(), count);
    }
    assert!(sql.ends_with("COMMIT;\n"));
}

fn ordered_keys<'a>(graph: &'a HyperGraph, edge: &HyperEdge) -> Vec<&'a str> {
    edge.nodes
        .iter()
        .map(|id| std::str::from_utf8(graph.node_key(id).unwrap()).unwrap())
        .collect()
}

#[test]
fn cache_hit_records_zero_time_after_early_cutoff() {
    let mut db = QueryDb::new("candidate");
    let pass = "type_sig";
    let decl = "math::sum";
    let cold = db.eval(pass, decl, "original", 13, || b"int".to_vec());
    let edit = db.eval(pass, decl, "edited", 17, || b"int".to_vec());
    let warm = db.eval(pass, decl, "edited", 99, || {
        panic!("unexpected recomputation")
    });
    assert_eq!(cold, (b"int".to_vec(), QueryStatus::RedChanged));
    assert_eq!(edit, (b"int".to_vec(), QueryStatus::GreenCutoff));
    assert_eq!(warm, (b"int".to_vec(), QueryStatus::GreenHit));
    let graph = db.graph();
    assert_eq!(graph.total_edges(), 3);
    let output = format!("out:{}", QueryDb::digest_bytes(b"int"));
    for (status, time) in [
        ("status:miss", 13),
        ("status:cutoff", 17),
        ("status:hit", 0),
    ] {
        let edges = graph.edges_for_key(status);
        assert_eq!(edges.len(), 1);
        assert_eq!((edges[0].samples, edges[0].total_ns), (1, time));
        let keys = ordered_keys(graph, edges[0]);
        assert_eq!(keys.len(), 6);
        assert_eq!(
            &keys[..5],
            [
                "pass:type_sig",
                "subject:math::sum",
                "compiler:candidate",
                &output,
                status
            ]
        );
        assert!(keys[5].starts_with("in:"));
    }
}

#[test]
fn export_and_proof_keep_their_own_contracts_and_call_sites() {
    let src = r"@hot
@ensures(result > 0)
export fn api(): int { return 1 }
fn mask(x: int): int { return x & 3 }
fn unused(): int { return 0 }
prove `mask preserves two bits` {
    assert(mask(3) == 3)
}";
    let parsed = prpl_syntax::parse(src, "api.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let mut graph = HyperGraph::new();
    let report = index_prpl_source(&mut graph, "api.prpl", src);
    assert_eq!(report.dead_functions, ["unused"]);
    assert_eq!(report.contracts, 2);
    assert!(graph.edges_for_key("dec:hot").is_empty());
    for (decorator, line) in [("dec:ensures", "line:2"), ("dec:prove", "line:6")] {
        let contracts = graph.edges_for_key(decorator);
        assert_eq!(contracts.len(), 1);
        assert_eq!(
            ordered_keys(&graph, contracts[0]),
            ["idx:contract", "file_ast:api.prpl", decorator, line]
        );
    }
    let calls = graph.edges_for_key("callee:mask");
    assert_eq!(calls.len(), 1);
    assert_eq!(
        ordered_keys(&graph, calls[0]),
        ["idx:call", "file_ast:api.prpl", "callee:mask", "line:7"]
    );
    // The equality is a binary mutation site. The bit mask is excluded.
    let binary = graph.edges_for_key("mut_op:binary");
    assert_eq!(binary.len(), 1);
    assert_eq!(ordered_keys(&graph, binary[0]).last(), Some(&"line:7"));
}

#[test]
fn source_index_counts_contracts_calls_and_branch_sites() {
    let src = r"use `std/text`
@requires(x > 0)
fn used(x: int): int { return x }
fn unused(x: int): int { return x }
export fn api(x: int): int {
    if x > 0 && x < 5 || x == 9 { return used(x) }
    return x > 1 ? 1 : 0
}
fn main() { print(api(4)) }";
    let mut graph = HyperGraph::new();
    let report = index_prpl_source(&mut graph, "demo.prpl", src);
    assert_eq!(report.lines, 9);
    assert_eq!(report.dead_functions, ["unused"]);
    assert_eq!(report.contracts, 1);
    assert_eq!(report.calls, 3);
    assert_eq!(report.duplicate_bodies.len(), 1);
    assert_eq!(
        report.duplicate_bodies[0].0,
        QueryDb::digest_bytes(b"{ return x }")
    );
    assert_eq!(report.duplicate_bodies[0].1, ["used", "unused"]);
    assert_eq!(
        report.trivia_digest,
        QueryDb::digest_bytes(strip_trivia(src).as_bytes())
    );
    for (key, count) in [
        ("idx:branch", 4),
        ("idx:decl_raw", 4),
        ("idx:contract", 1),
        ("idx:call", 3),
        ("dec:requires", 1),
        ("callee:used", 1),
        ("use:std/text", 1),
        ("mut_op:cond", 1),
        ("mut_op:return", 4),
        ("mut_op:binary", 6),
    ] {
        assert_eq!(graph.edges_for_key(key).len(), count, "{key}");
    }
    assert_eq!(report.mutable_sites, 11);
    assert_eq!(
        strip_trivia("// test\n print( `a // b` )"),
        "print ( `a // b` )"
    );
}

#[test]
fn index_limits_include_the_exact_boundary() {
    for (lines, branches, loc, cc) in [
        (1000, 14, "loc_bucket:ok", "cc_bucket:ok"),
        (1001, 15, "loc_bucket:over_1000", "cc_bucket:over_15"),
    ] {
        let src = format!(
            "fn main() {{\n{}}}\n{}",
            "if true { print(1) }\n".repeat(branches),
            "\n".repeat(lines - branches - 2)
        );
        let mut graph = HyperGraph::new();
        let report = index_prpl_source(&mut graph, "limits.prpl", &src);
        assert_eq!(report.lines, lines);
        assert_eq!(graph.edges_for_key(loc)[0].samples, lines as u64);
        assert_eq!(graph.edges_for_key(cc)[0].samples, branches as u64 + 1);
        assert_eq!(report.over_cc_15.len(), usize::from(branches == 15));
        assert!(report.dead_functions.is_empty());
    }
}
