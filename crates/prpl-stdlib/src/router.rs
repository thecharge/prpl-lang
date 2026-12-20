//! Immutable HTTP segment trie shared by the VM and native code generator.
//! Literal segments take precedence over integers, then single-segment wildcards.
use std::collections::BTreeMap;

#[derive(Default)]
struct Branch {
    children: BTreeMap<String, usize>,
    route: Option<usize>,
}

/// Contiguous edge range and optional terminal in the compiled route table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// First outgoing edge.
    pub start: usize,
    /// Exclusive end of the edge range.
    pub end: usize,
    /// Source rule index for a complete match.
    pub route: Option<usize>,
}

/// Root is node zero. Edges within each node are sorted by segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Router {
    /// Branches in insertion order, starting at the root.
    pub nodes: Vec<Node>,
    /// Sorted segment labels and destination node indices.
    pub edges: Vec<(String, usize)>,
}

fn valid_literal(segment: &str) -> bool {
    !matches!(segment, "" | "." | "..")
        && segment
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._~".contains(&c))
}

fn valid_param_name(name: &str) -> bool {
    !name.is_empty()
        && name != "int"
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn edge_key(part: &str) -> Option<&str> {
    if valid_literal(part) || matches!(part, "*" | "**" | ":int") {
        return Some(part);
    }
    part.strip_prefix(':')
        .filter(|name| valid_param_name(name))
        .map(|_| ":")
}

fn valid_method(method: &str) -> bool {
    !method.is_empty() && method.bytes().all(|c| c.is_ascii_uppercase())
}

fn insert(branches: &mut Vec<Branch>, parent: usize, key: &str) -> usize {
    if let Some(&next) = branches[parent].children.get(key) {
        return next;
    }
    let next = branches.len();
    branches.push(Branch::default());
    branches[parent].children.insert(key.to_owned(), next);
    next
}

impl Router {
    /// Reject ambiguous definitions before any request can reach the router.
    pub fn compile<'a>(rules: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let mut branches = vec![Branch::default()];
        for (index, rule) in rules.into_iter().enumerate() {
            let (method, path) = rule.split_once(" /")?;
            if !valid_method(method) {
                return None;
            }
            let mut cursor = insert(&mut branches, 0, method);
            if !path.is_empty() {
                let parts: Vec<&str> = path.split('/').collect();
                for (pos, part) in parts.iter().enumerate() {
                    let key = edge_key(part)?;
                    if key == "**" && pos + 1 != parts.len() {
                        return None;
                    }
                    cursor = insert(&mut branches, cursor, key);
                }
            }
            if branches[cursor].route.replace(index).is_some() {
                return None;
            }
        }
        let mut edges = Vec::new();
        let mut nodes = Vec::with_capacity(branches.len());
        for branch in branches {
            let start = edges.len();
            edges.extend(branch.children);
            nodes.push(Node {
                start,
                end: edges.len(),
                route: branch.route,
            });
        }
        (!edges.is_empty()).then_some(Self { nodes, edges })
    }

    fn edge(&self, parent: usize, key: &str) -> Option<usize> {
        let node = &self.nodes[parent];
        let entries = &self.edges[node.start..node.end];
        let i = entries
            .binary_search_by(|(name, _)| name.as_str().cmp(key))
            .ok()?;
        Some(entries[i].1)
    }

    /// Resolve a canonical path without decoding or allocating intermediate strings.
    pub fn lookup(&self, method: &str, path: &str) -> Option<usize> {
        let mut cursor = self.edge(0, method)?;
        let tail = path.strip_prefix('/')?;
        if !tail.is_empty() {
            let mut parts = tail.split('/');
            while let Some(part) = parts.next() {
                if !valid_literal(part) {
                    return None;
                }
                if let Some(next) = self
                    .edge(cursor, part)
                    .or_else(|| {
                        part.parse::<u64>()
                            .ok()
                            .and_then(|_| self.edge(cursor, ":int"))
                    })
                    .or_else(|| self.edge(cursor, ":"))
                    .or_else(|| self.edge(cursor, "*"))
                {
                    cursor = next;
                } else if let Some(catchall) = self.edge(cursor, "**") {
                    if !parts.all(valid_literal) {
                        return None;
                    }
                    return self.nodes[catchall].route;
                } else {
                    return None;
                }
            }
        }
        self.nodes[cursor].route
    }
}

#[cfg(test)]
mod tests {
    use super::Router;

    #[test]
    fn deterministic_segments_and_methods() {
        let router = Router::compile(["GET /x/*", "GET /x/:int", "GET /x/42", "POST /"]).unwrap();
        for (path, expected) in [
            ("/x/42", 2),
            ("/x/0", 1),
            ("/x/18446744073709551615", 1),
            ("/x/abc", 0),
        ] {
            assert_eq!(router.lookup("GET", path), Some(expected));
        }
        assert_eq!(router.lookup("POST", "/"), Some(3));
        for path in [
            "/x/", "/x/..", "/x/%0A", "/x/%0d", "/x/%2F", "/x/a/b", "/x/\r", "/x/a?x",
        ] {
            assert_eq!(router.lookup("GET", path), None);
        }
        assert!(Router::compile(["GET /x", "GET /x"]).is_none());
        assert!(Router::compile(["GET /x//y"]).is_none());
        assert!(Router::compile(["GET /a/**/b"]).is_none());

        let prod = Router::compile(["GET /users/:id", "GET /users/me", "GET /assets/**"]).unwrap();
        assert_eq!(prod.lookup("GET", "/users/me"), Some(1));
        assert_eq!(prod.lookup("GET", "/users/alice"), Some(0));
        assert_eq!(prod.lookup("GET", "/assets/js/app.js"), Some(2));
        assert_eq!(prod.lookup("GET", "/assets/a/b/c.css"), Some(2));
    }
}
