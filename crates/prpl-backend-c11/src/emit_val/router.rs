//! Emit read-only node and edge arrays for literal HTTP routes.
use super::{PirExpr, ValEmitter, escape_c_str};
use prpl_stdlib::router::Router;
use std::fmt::Write as _;

impl ValEmitter<'_> {
    pub(super) fn compile_routes(&mut self, args: &[PirExpr]) -> Option<String> {
        let [PirExpr::List { items, .. }] = args else {
            return None;
        };
        let rules = items
            .iter()
            .map(|item| match item {
                (false, PirExpr::Text(s)) => Some(s.as_str()),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let router = Router::compile(rules)?;
        let index = self.routers.len();
        self.routers.push(router);
        Some(format!("pv_int({index})"))
    }

    pub(super) fn emit_routes(&self, out: &mut String) {
        if self.routers.is_empty() && !self.uses_routes {
            return;
        }
        out.push_str(include_str!("../../c_src/route_table.c"));
        for (i, router) in self.routers.iter().enumerate() {
            let _ = writeln!(out, "static const prpl_route_node nodes_{i}[] = {{");
            for node in &router.nodes {
                let route = node
                    .route
                    .and_then(|id| i64::try_from(id).ok())
                    .unwrap_or(-1);
                let _ = writeln!(out, "{{{}, {}, {route}}},", node.start, node.end);
            }
            let _ = writeln!(out, "}};\nstatic const prpl_route_edge edges_{i}[] = {{");
            for (key, child) in &router.edges {
                let _ = writeln!(
                    out,
                    "{{\"{}\", {}, {child}}},",
                    escape_c_str(key),
                    key.len()
                );
            }
            out.push_str("};\n");
        }
        out.push_str("static const prpl_route_table prpl_routers[] = {\n");
        for i in 0..self.routers.len() {
            let _ = writeln!(out, "{{nodes_{i},edges_{i}}},");
        }
        out.push_str("{NULL,NULL}};\n");
    }
}
