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
        let router = Router::compile(rules.iter().copied())?;
        let index = self.routers.len();
        self.routers
            .push((router, rules.into_iter().map(str::to_owned).collect()));
        Some(format!("pv_int({index})"))
    }

    pub(super) fn emit_routes(&self, out: &mut String, app_router: bool) {
        if self.routers.is_empty() && !self.uses_routes {
            return;
        }
        out.push_str(include_str!("../../c_src/route_table.c"));
        for (i, (router, _)) in self.routers.iter().enumerate() {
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
        if self.fn_names.contains("__prpl_http_app_dispatch")
            && app_router
            && !self.routers.is_empty()
        {
            self.emit_app_selection(out);
        }
    }

    fn emit_app_selection(&self, out: &mut String) {
        // The global contains the actual router index, even with other Router calls.
        out.insert_str(0, "#define PRPL_HAS_APP_ROUTES 1\n");
        out.push_str("#if defined(PRPL_ENABLE_HTTP) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)\n");
        for (i, (_, rules)) in self.routers.iter().enumerate() {
            let _ = writeln!(out, "static const char *const rules_{i}[] = {{");
            for rule in rules {
                let _ = writeln!(out, "\"{}\",", escape_c_str(rule));
            }
            out.push_str("NULL};\n");
        }
        out.push_str("static const char *const *const prpl_rule_names[] = {\n");
        for i in 0..self.routers.len() {
            let _ = writeln!(out, "rules_{i},");
        }
        out.push_str("};\n");
        out.push_str(include_str!("../../c_src/http_selection.c"));
        out.push_str("\n#endif\n");
    }
}
