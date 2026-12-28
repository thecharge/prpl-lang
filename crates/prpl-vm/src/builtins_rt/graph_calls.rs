//! Pure arena-bounded `std/graph` hypergraph and CSR packing operations for `prpl-vm`.

use crate::eval::as_i64;
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

fn make_graph(nodes: Vec<Value>, edges: Vec<Value>) -> Value {
    let mut rec = IndexMap::new();
    rec.insert("nodes".to_owned(), Value::List(nodes));
    rec.insert("edges".to_owned(), Value::List(edges));
    Value::Record(rec)
}

fn graph_parts(val: Option<&Value>) -> (Vec<Value>, Vec<Value>) {
    let Some(Value::Record(rec)) = val else {
        return (Vec::new(), Vec::new());
    };
    let nodes = match rec.get("nodes") {
        Some(Value::List(xs)) => xs.clone(),
        _ => Vec::new(),
    };
    let edges = match rec.get("edges") {
        Some(Value::List(xs)) => xs.clone(),
        _ => Vec::new(),
    };
    (nodes, edges)
}

fn text_list(val: Option<&Value>) -> Vec<String> {
    match val {
        Some(Value::List(xs)) => xs.iter().map(show_value).collect(),
        _ => Vec::new(),
    }
}

fn edge_nodes(edge: &Value) -> Vec<String> {
    let Value::Record(rec) = edge else {
        return Vec::new();
    };
    text_list(rec.get("nodes"))
}

fn eval_add_node(args: &[Value]) -> Value {
    let (mut nodes, edges) = graph_parts(args.first());
    let key = show_value(args.get(1).unwrap_or(&Value::Void));
    if !nodes.iter().any(|v| show_value(v) == key) {
        nodes.push(Value::Text(key));
    }
    make_graph(nodes, edges)
}

fn eval_add_edge(args: &[Value]) -> Value {
    let (mut nodes, mut edges) = graph_parts(args.first());
    let mut seen: HashSet<String> = nodes.iter().map(show_value).collect();
    let keys = text_list(args.get(1));
    let mut edge_vals = Vec::with_capacity(keys.len());
    for k in keys {
        if seen.insert(k.clone()) {
            nodes.push(Value::Text(k.clone()));
        }
        edge_vals.push(Value::Text(k));
    }
    let weight = as_i64(args.get(2));
    let mut edge = IndexMap::new();
    edge.insert("nodes".to_owned(), Value::List(edge_vals));
    edge.insert("weight".to_owned(), Value::Int(weight));
    edges.push(Value::Record(edge));
    make_graph(nodes, edges)
}

fn eval_neighbors(args: &[Value]) -> Value {
    let (_, edges) = graph_parts(args.first());
    let target = show_value(args.get(1).unwrap_or(&Value::Void));
    let mut out = BTreeSet::new();
    for edge in &edges {
        let keys = edge_nodes(edge);
        if keys.iter().any(|k| k == &target) {
            for k in keys {
                if k != target {
                    out.insert(k);
                }
            }
        }
    }
    Value::List(out.into_iter().map(Value::Text).collect())
}

fn eval_affected(args: &[Value]) -> Value {
    let (nodes, edges) = graph_parts(args.first());
    let node_names: Vec<String> = nodes.iter().map(show_value).collect();
    let index: HashMap<&str, usize> = node_names
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let mut node_to_edges: Vec<Vec<usize>> = vec![Vec::new(); node_names.len()];
    let mut edge_ords: Vec<Vec<usize>> = Vec::with_capacity(edges.len());
    for (ei, edge) in edges.iter().enumerate() {
        let mut ords = Vec::new();
        for k in edge_nodes(edge) {
            if let Some(&u) = index.get(k.as_str()) {
                node_to_edges[u].push(ei);
                ords.push(u);
            }
        }
        edge_ords.push(ords);
    }
    let mut visited_node = vec![false; node_names.len()];
    let mut visited_edge = vec![false; edges.len()];
    let mut queue = VecDeque::new();
    for seed in text_list(args.get(1)) {
        if let Some(&u) = index.get(seed.as_str())
            && !visited_node[u]
        {
            visited_node[u] = true;
            queue.push_back(u);
        }
    }
    while let Some(u) = queue.pop_front() {
        for &ei in &node_to_edges[u] {
            if visited_edge[ei] {
                continue;
            }
            visited_edge[ei] = true;
            for &v in &edge_ords[ei] {
                if !visited_node[v] {
                    visited_node[v] = true;
                    queue.push_back(v);
                }
            }
        }
    }
    let mut reached: Vec<String> = visited_node
        .into_iter()
        .enumerate()
        .filter(|&(_, hit)| hit)
        .map(|(i, _)| node_names[i].clone())
        .collect();
    reached.sort();
    Value::List(reached.into_iter().map(Value::Text).collect())
}

fn prefix_offsets(degrees: &[i64]) -> Vec<Value> {
    let mut out = Vec::with_capacity(degrees.len() + 1);
    let mut acc = 0i64;
    out.push(Value::Int(0));
    for &d in degrees {
        acc += d;
        out.push(Value::Int(acc));
    }
    out
}

fn eval_pack(args: &[Value]) -> Value {
    let (nodes, edges) = graph_parts(args.first());
    let node_names: Vec<String> = nodes.iter().map(show_value).collect();
    let index: HashMap<&str, usize> = node_names
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let mut node_deg = vec![0i64; node_names.len()];
    let mut edge_deg = vec![0i64; edges.len()];
    let mut incidence = 0i64;
    for (ei, edge) in edges.iter().enumerate() {
        for k in edge_nodes(edge) {
            if let Some(&u) = index.get(k.as_str()) {
                node_deg[u] += 1;
                edge_deg[ei] += 1;
                incidence += 1;
            }
        }
    }
    let mut rec = IndexMap::new();
    rec.insert(
        "node_count".to_owned(),
        Value::Int(i64::try_from(node_names.len()).unwrap_or(0)),
    );
    rec.insert(
        "edge_count".to_owned(),
        Value::Int(i64::try_from(edges.len()).unwrap_or(0)),
    );
    rec.insert("incidence_count".to_owned(), Value::Int(incidence));
    rec.insert(
        "node_offsets".to_owned(),
        Value::List(prefix_offsets(&node_deg)),
    );
    rec.insert(
        "edge_offsets".to_owned(),
        Value::List(prefix_offsets(&edge_deg)),
    );
    Value::Record(rec)
}

pub(super) fn eval_std_graph_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "new" => Some(make_graph(Vec::new(), Vec::new())),
        "add_node" => Some(eval_add_node(args)),
        "add_edge" => Some(eval_add_edge(args)),
        "neighbors" => Some(eval_neighbors(args)),
        "affected" => Some(eval_affected(args)),
        "pack" => Some(eval_pack(args)),
        "len" => {
            let (nodes, _) = graph_parts(args.first());
            Some(Value::Int(i64::try_from(nodes.len()).unwrap_or(0)))
        }
        _ => None,
    }
}
