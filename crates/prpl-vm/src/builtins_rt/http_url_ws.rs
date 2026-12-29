//! Pure URL, query, cookie, CORS, and WebSocket helpers for `std/http` in `prpl-vm`.

use crate::value::{Value, show_value};
use indexmap::IndexMap;
use prpl_stdlib::http_utils::{self, CookieOpts, ParsedUrl};
use std::collections::BTreeMap;

fn http_err(msg: &str) -> Value {
    Value::Err {
        kind: "HttpError".to_owned(),
        message: msg.to_owned(),
        fields: BTreeMap::new(),
    }
}

fn sarg(args: &[Value], idx: usize) -> String {
    args.get(idx).map_or_else(String::new, show_value)
}

fn field_str(map: &IndexMap<String, Value>, key: &str) -> String {
    map.get(key)
        .filter(|v| !matches!(v, Value::Null | Value::Void))
        .map_or_else(String::new, show_value)
}

fn eval_url_parse(raw: &str) -> Value {
    match http_utils::url_parse(raw) {
        Ok(u) => {
            let mut rec = IndexMap::new();
            rec.insert("scheme".to_owned(), Value::Text(u.scheme));
            rec.insert("username".to_owned(), Value::Text(u.username));
            rec.insert("password".to_owned(), Value::Text(u.password));
            rec.insert("host".to_owned(), Value::Text(u.host));
            rec.insert("port".to_owned(), Value::Int(u.port));
            rec.insert("path".to_owned(), Value::Text(u.path));
            rec.insert("query".to_owned(), Value::Text(u.query));
            rec.insert("fragment".to_owned(), Value::Text(u.fragment));
            Value::Record(rec)
        }
        Err(msg) => http_err(msg),
    }
}

fn eval_url_format(arg: Option<&Value>) -> Value {
    let Some(Value::Record(map)) = arg else {
        return Value::Text(String::new());
    };
    let port = match map.get("port") {
        Some(Value::Int(p)) => *p,
        _ => 0,
    };
    let parts = ParsedUrl {
        scheme: field_str(map, "scheme"),
        username: field_str(map, "username"),
        password: field_str(map, "password"),
        host: field_str(map, "host"),
        port,
        path: field_str(map, "path"),
        query: field_str(map, "query"),
        fragment: field_str(map, "fragment"),
    };
    Value::Text(http_utils::url_format(&parts))
}

fn eval_set_cookie(args: &[Value]) -> Value {
    let name = sarg(args, 0);
    let value = sarg(args, 1);
    let mut opts = CookieOpts::default();
    if let Some(Value::Record(map)) = args.get(2) {
        let p = field_str(map, "path");
        if !p.is_empty() {
            opts.path = Some(p);
        }
        let d = field_str(map, "domain");
        if !d.is_empty() {
            opts.domain = Some(d);
        }
        if let Some(Value::Int(ma)) = map.get("max_age") {
            opts.max_age = Some(*ma);
        }
        let ss = field_str(map, "same_site");
        if !ss.is_empty() {
            opts.same_site = Some(ss);
        }
        opts.http_only = matches!(map.get("http_only"), Some(Value::Bool(true)));
        opts.secure = matches!(map.get("secure"), Some(Value::Bool(true)));
    }
    Value::Text(http_utils::set_cookie(&name, &value, &opts))
}

fn eval_cors_headers(arg: Option<&Value>) -> Value {
    let map = match arg {
        Some(Value::Record(m)) => Some(m),
        _ => None,
    };
    let origin = map
        .map(|m| field_str(m, "origin"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "*".to_owned());
    let methods = map
        .map(|m| field_str(m, "methods"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "GET, POST, PUT, PATCH, DELETE, OPTIONS".to_owned());
    let headers = map
        .map(|m| field_str(m, "headers"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Content-Type, Authorization".to_owned());
    let mut rec = IndexMap::new();
    rec.insert(
        "Access-Control-Allow-Origin".to_owned(),
        Value::Text(origin),
    );
    rec.insert(
        "Access-Control-Allow-Methods".to_owned(),
        Value::Text(methods),
    );
    rec.insert(
        "Access-Control-Allow-Headers".to_owned(),
        Value::Text(headers),
    );
    if map.is_some_and(|m| matches!(m.get("credentials"), Some(Value::Bool(true)))) {
        rec.insert(
            "Access-Control-Allow-Credentials".to_owned(),
            Value::Text("true".to_owned()),
        );
    }
    Value::Record(rec)
}

fn eval_ws_frame_encode(args: &[Value]) -> Value {
    let opcode = match args.first() {
        Some(Value::Int(v)) => u8::try_from(*v & 0x0F).unwrap_or(1),
        _ => 1,
    };
    let payload = sarg(args, 1);
    let masked = matches!(args.get(2), Some(Value::Bool(true)));
    let bytes = http_utils::ws_frame_encode(opcode, payload.as_bytes(), masked);
    Value::List(
        bytes
            .into_iter()
            .map(|b| Value::Int(i64::from(b)))
            .collect(),
    )
}

fn eval_ws_frame_decode(arg: Option<&Value>) -> Value {
    let Some(Value::List(items)) = arg else {
        return http_err("ws_frame_decode expects a list of byte integers");
    };
    let mut raw = Vec::with_capacity(items.len());
    for item in items {
        let Value::Int(v) = item else {
            return http_err("ws_frame_decode expects byte integers 0..255");
        };
        let Ok(b) = u8::try_from(*v) else {
            return http_err("ws_frame_decode byte out of range");
        };
        raw.push(b);
    }
    match http_utils::ws_frame_decode(&raw) {
        Ok(f) => {
            let mut rec = IndexMap::new();
            rec.insert("fin".to_owned(), Value::Bool(f.fin));
            rec.insert("opcode".to_owned(), Value::Int(i64::from(f.opcode)));
            rec.insert("masked".to_owned(), Value::Bool(f.masked));
            rec.insert("payload".to_owned(), Value::Text(f.payload));
            rec.insert(
                "consumed".to_owned(),
                Value::Int(i64::try_from(f.consumed).unwrap_or(0)),
            );
            Value::Record(rec)
        }
        Err(msg) => http_err(msg),
    }
}

fn eval_http_url_query(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "url_parse" => Some(eval_url_parse(&sarg(args, 0))),
        "url_format" => Some(eval_url_format(args.first())),
        "url_resolve" => Some(
            http_utils::url_resolve(&sarg(args, 0), &sarg(args, 1))
                .map_or_else(http_err, Value::Text),
        ),
        "query_parse" => {
            let mut rec = IndexMap::new();
            for (k, v) in http_utils::query_parse(&sarg(args, 0)) {
                rec.insert(k, Value::Text(v));
            }
            Some(Value::Record(rec))
        }
        "query_stringify" => {
            let mut pairs = Vec::new();
            if let Some(Value::Record(map)) = args.first() {
                for (k, v) in map {
                    pairs.push((k.clone(), show_value(v)));
                }
            }
            Some(Value::Text(http_utils::query_stringify(&pairs)))
        }
        _ => None,
    }
}

/// Dispatch pure URL, query, cookie, CORS, and WebSocket helpers for `std/http`.
pub(super) fn eval_http_url_ws(func: &str, args: &[Value]) -> Option<Value> {
    if let Some(v) = eval_http_url_query(func, args) {
        return Some(v);
    }
    match func {
        "parse_cookies" => {
            let mut rec = IndexMap::new();
            for (k, v) in http_utils::parse_cookies(&sarg(args, 0)) {
                rec.insert(k, Value::Text(v));
            }
            Some(Value::Record(rec))
        }
        "set_cookie" => Some(eval_set_cookie(args)),
        "cors_headers" => Some(eval_cors_headers(args.first())),
        "ws_accept_key" => Some(Value::Text(http_utils::ws_accept_key(&sarg(args, 0)))),
        "ws_frame_encode" => Some(eval_ws_frame_encode(args)),
        "ws_frame_decode" => Some(eval_ws_frame_decode(args.first())),
        _ => None,
    }
}
