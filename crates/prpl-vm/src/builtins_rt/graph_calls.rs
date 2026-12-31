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

fn build_directed_adj(
    node_names: &[String],
    edges: &[Value],
) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let index: HashMap<&str, usize> = node_names
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let n = node_names.len();
    let mut adj = vec![Vec::new(); n];
    let mut radj = vec![Vec::new(); n];
    for edge in edges {
        let keys = edge_nodes(edge);
        if keys.len() < 2 {
            continue;
        }
        let Some(&u) = index.get(keys[0].as_str()) else {
            continue;
        };
        for k in &keys[1..] {
            if let Some(&v) = index.get(k.as_str()) {
                adj[u].push(v);
                radj[v].push(u);
            }
        }
    }
    (adj, radj)
}

fn kosaraju_finish_order(n: usize, adj: &[Vec<usize>]) -> Vec<usize> {
    let mut vis = vec![false; n];
    let mut order = Vec::with_capacity(n);
    for start in 0..n {
        if vis[start] {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        vis[start] = true;
        while let Some((u, idx)) = stack.last_mut() {
            let u_val = *u;
            if *idx < adj[u_val].len() {
                let v = adj[u_val][*idx];
                *idx += 1;
                if !vis[v] {
                    vis[v] = true;
                    stack.push((v, 0));
                }
            } else {
                stack.pop();
                order.push(u_val);
            }
        }
    }
    order
}

fn eval_scc(args: &[Value]) -> Value {
    let (nodes, edges) = graph_parts(args.first());
    let node_names: Vec<String> = nodes.iter().map(show_value).collect();
    let n = node_names.len();
    if n == 0 {
        return Value::List(Vec::new());
    }
    let (adj, radj) = build_directed_adj(&node_names, &edges);
    let order = kosaraju_finish_order(n, &adj);
    let mut vis = vec![false; n];
    let mut comps: Vec<Vec<String>> = Vec::new();
    for &root in order.iter().rev() {
        if vis[root] {
            continue;
        }
        let mut stack = vec![root];
        vis[root] = true;
        let mut comp = Vec::new();
        while let Some(u) = stack.pop() {
            comp.push(node_names[u].clone());
            for &v in &radj[u] {
                if !vis[v] {
                    vis[v] = true;
                    stack.push(v);
                }
            }
        }
        comp.sort();
        comps.push(comp);
    }
    comps.sort_by(|a, b| a.first().cmp(&b.first()));
    Value::List(
        comps
            .into_iter()
            .map(|c| Value::List(c.into_iter().map(Value::Text).collect()))
            .collect(),
    )
}

fn build_undirected_adj(node_names: &[String], edges: &[Value]) -> Vec<Vec<usize>> {
    let index: HashMap<&str, usize> = node_names
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let n = node_names.len();
    let mut adj = vec![Vec::new(); n];
    for edge in edges {
        let ords: Vec<usize> = edge_nodes(edge)
            .iter()
            .filter_map(|k| index.get(k.as_str()).copied())
            .collect();
        for &u in &ords {
            for &v in &ords {
                if u != v {
                    adj[u].push(v);
                }
            }
        }
    }
    for nbrs in &mut adj {
        nbrs.sort_by(|&a, &b| node_names[a].cmp(&node_names[b]));
        nbrs.dedup();
    }
    adj
}

fn reconstruct_bidir_path(
    node_names: &[String],
    par_f: &[Option<usize>],
    par_b: &[Option<usize>],
    meet: usize,
) -> Value {
    let mut left = Vec::new();
    let mut cur = Some(meet);
    while let Some(u) = cur {
        left.push(node_names[u].clone());
        cur = par_f[u];
    }
    left.reverse();
    let mut cur = par_b[meet];
    while let Some(u) = cur {
        left.push(node_names[u].clone());
        cur = par_b[u];
    }
    Value::List(left.into_iter().map(Value::Text).collect())
}

fn expand_bfs_level(
    adj: &[Vec<usize>],
    q: &mut VecDeque<usize>,
    dist_own: &mut [Option<usize>],
    par_own: &mut [Option<usize>],
    dist_other: &[Option<usize>],
    node_names: &[String],
) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    let level_len = q.len();
    for _ in 0..level_len {
        let Some(u) = q.pop_front() else {
            break;
        };
        let du = dist_own[u].unwrap_or(0);
        for &v in &adj[u] {
            if dist_own[v].is_none() {
                dist_own[v] = Some(du + 1);
                par_own[v] = Some(u);
                q.push_back(v);
                if let Some(dv_other) = dist_other[v] {
                    let cand = (du + 1 + dv_other, v);
                    let replace = match best {
                        None => true,
                        Some((bd, bv)) => {
                            cand.0 < bd || (cand.0 == bd && node_names[v] < node_names[bv])
                        }
                    };
                    if replace {
                        best = Some(cand);
                    }
                }
            }
        }
    }
    best.map(|(_, v)| v)
}

fn eval_bidir_shortest_path(args: &[Value]) -> Value {
    let (nodes, edges) = graph_parts(args.first());
    let src_name = show_value(args.get(1).unwrap_or(&Value::Void));
    let dst_name = show_value(args.get(2).unwrap_or(&Value::Void));
    let node_names: Vec<String> = nodes.iter().map(show_value).collect();
    let Some(src) = node_names.iter().position(|s| s == &src_name) else {
        return Value::List(Vec::new());
    };
    let Some(dst) = node_names.iter().position(|s| s == &dst_name) else {
        return Value::List(Vec::new());
    };
    if src == dst {
        return Value::List(vec![Value::Text(src_name)]);
    }
    let adj = build_undirected_adj(&node_names, &edges);
    let n = node_names.len();
    let (mut dist_f, mut dist_b) = (vec![None; n], vec![None; n]);
    let (mut par_f, mut par_b) = (vec![None; n], vec![None; n]);
    let (mut qf, mut qb) = (VecDeque::new(), VecDeque::new());
    dist_f[src] = Some(0);
    dist_b[dst] = Some(0);
    qf.push_back(src);
    qb.push_back(dst);
    while !qf.is_empty() && !qb.is_empty() {
        let meet = if qf.len() <= qb.len() {
            expand_bfs_level(&adj, &mut qf, &mut dist_f, &mut par_f, &dist_b, &node_names)
        } else {
            expand_bfs_level(&adj, &mut qb, &mut dist_b, &mut par_b, &dist_f, &node_names)
        };
        if let Some(m) = meet {
            return reconstruct_bidir_path(&node_names, &par_f, &par_b, m);
        }
    }
    Value::List(Vec::new())
}

pub(super) fn eval_std_graph_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "new" => Some(make_graph(Vec::new(), Vec::new())),
        "add_node" => Some(eval_add_node(args)),
        "add_edge" => Some(eval_add_edge(args)),
        "neighbors" => Some(eval_neighbors(args)),
        "affected" => Some(eval_affected(args)),
        "pack" => Some(eval_pack(args)),
        "scc" => Some(eval_scc(args)),
        "bidir_shortest_path" => Some(eval_bidir_shortest_path(args)),
        "len" => {
            let (nodes, _) = graph_parts(args.first());
            Some(Value::Int(i64::try_from(nodes.len()).unwrap_or(0)))
        }
        _ => None,
    }
}
