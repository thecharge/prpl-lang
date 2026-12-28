//! Compile-time `OpenAPI` 3.1.0 specification generator for PRPL HTTP route decorators.
//!
//! Lowers `http.openapi(...)` into a canonical `OpenAPI` 3.1.0 JSON string derived directly
//! from `@get`, `@post`, `@put`, `@patch`, `@delete`, `@sse`, `@stream`, `@group`,
//! `@validate`, and `@middleware` declarations.

use std::collections::BTreeMap;

/// Route metadata passed from `http_routes.rs` for `OpenAPI` generation.
pub(super) struct OpenApiRoute<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub operation_id: &'a str,
    pub is_sse: bool,
    pub is_stream: bool,
    pub body_schema: Option<serde_json::Value>,
    pub success_status: u16,
    pub has_middleware: bool,
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Convert PRPL route path (`/session/:id/message/:messageID`) to `OpenAPI` (`/session/{id}/message/{messageID}`)
/// and extract path parameter names.
fn normalize_path(path: &str) -> (String, Vec<String>) {
    let mut params = Vec::new();
    let mut out = String::with_capacity(path.len() + 4);
    for (idx, seg) in path.split('/').enumerate() {
        if idx > 0 {
            out.push('/');
        }
        let param = match seg {
            "*" | "**" => Some("wildcard"),
            _ => seg.strip_prefix(':'),
        };
        if let Some(name) = param
            && !name.is_empty()
        {
            params.push(name.to_owned());
            out.push('{');
            out.push_str(name);
            out.push('}');
            continue;
        }
        out.push_str(seg);
    }
    (out, params)
}

fn format_operation(
    route: &OpenApiRoute<'_>,
    params: &[String],
    has_global_middleware: bool,
) -> String {
    let mut fields = Vec::new();
    fields.push(format!(
        "\"operationId\":{}",
        json_escape(route.operation_id)
    ));
    if !params.is_empty() {
        let p_json: Vec<String> = params
            .iter()
            .map(|p| {
                let kind = if p == "int" { "integer" } else { "string" };
                serde_json::json!({"name":p,"in":"path","required":true,"schema":{"type":kind}})
                    .to_string()
            })
            .collect();
        fields.push(format!("\"parameters\":[{}]", p_json.join(",")));
    }
    if matches!(route.method, "POST" | "PUT" | "PATCH") {
        let schema = route
            .body_schema
            .as_ref()
            .map_or_else(|| "{\"type\":\"object\"}".to_owned(), ToString::to_string);
        fields.push(format!(
            "\"requestBody\":{{\"required\":true,\"content\":{{\"application/json\":{{\"schema\":{schema}}}}}}}"
        ));
    }
    let ok_media = if route.is_sse {
        "text/event-stream"
    } else if route.is_stream {
        "application/octet-stream"
    } else {
        "application/json"
    };
    let status_desc = match route.success_status {
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        _ => "OK",
    };
    let mut resps = vec![
        format!(
            "\"{}\":{{\"description\":\"{}\",\"content\":{{{}:{{\"schema\":{{\"type\":\"object\"}}}}}}}}",
            route.success_status,
            status_desc,
            json_escape(ok_media)
        ),
        "\"400\":{\"description\":\"Bad Request\"}".to_owned(),
    ];
    if route.has_middleware {
        resps.push("\"401\":{\"description\":\"Unauthorized\"}".to_owned());
        if !has_global_middleware {
            fields.push("\"security\":[{\"BasicAuth\":[]},{\"BearerAuth\":[]}]".to_owned());
        }
    }
    resps.push("\"404\":{\"description\":\"Not Found\"}".to_owned());
    fields.push(format!("\"responses\":{{{}}}", resps.join(",")));
    format!("{{{}}}", fields.join(","))
}

/// Generate a canonical `OpenAPI` 3.1.0 JSON specification string.
pub(super) fn generate_openapi_json(
    title: &str,
    version: &str,
    routes: &[OpenApiRoute<'_>],
    has_global_middleware: bool,
) -> String {
    let any_middleware = has_global_middleware || routes.iter().any(|r| r.has_middleware);
    let mut by_path: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for route in routes {
        let (norm_path, params) = normalize_path(route.path);
        let method_key = route.method.to_ascii_lowercase();
        let op = format_operation(route, &params, has_global_middleware);
        by_path
            .entry(norm_path)
            .or_default()
            .push(format!("{}:{}", json_escape(&method_key), op));
    }
    let paths_body: Vec<String> = by_path
        .into_iter()
        .map(|(p, ops)| format!("{}:{{{}}}", json_escape(&p), ops.join(",")))
        .collect();
    let security_part = if has_global_middleware {
        ",\"components\":{\"securitySchemes\":{\"BasicAuth\":{\"type\":\"http\",\"scheme\":\"basic\"},\"BearerAuth\":{\"type\":\"http\",\"scheme\":\"bearer\"}}},\"security\":[{\"BasicAuth\":[]},{\"BearerAuth\":[]}]"
    } else if any_middleware {
        ",\"components\":{\"securitySchemes\":{\"BasicAuth\":{\"type\":\"http\",\"scheme\":\"basic\"},\"BearerAuth\":{\"type\":\"http\",\"scheme\":\"bearer\"}}}"
    } else {
        ""
    };
    format!(
        "{{\"openapi\":\"3.1.0\",\"info\":{{\"title\":{},\"version\":{}}}{security_part},\"paths\":{{{}}}}}",
        json_escape(title),
        json_escape(version),
        paths_body.join(",")
    )
}
