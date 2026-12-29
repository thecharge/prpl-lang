---
name: prpl-http-apis
description: Build PRPL HTTP/1.1 JSON services with http.serve, route decorators, typed decoding, options, and OTel spans.
---

# PRPL HTTP Services and Clients

Use `std/http` with `std/json` and `std/mem` for zero-color async services and HTTP clients (`http.get`, `http.post`, `http.request`).
Declare `net = true` under `[capabilities]` in `pkg.toml`.

## Routing, Options, and Tracing

- **Routes & OpenAPI**: annotate handlers with `@get`, `@post`, `@validate(Schema)`, and `@span(\`op\`)`; serve via `http.serve(addr, http.app(), max_req, opts)` and `http.openapi(title, ver)`.
- **Server options**: `max_body_bytes`, `stream_json`, `read_routes`, `api_key`, `download_dir`, `upload_dir`, plus `startup` and `maintenance` hooks.
- **Typed JSON decoding**: decode `req.body` with `json.decode` and validate via `as Type or return http.json(400, ...)`.

```prpl
use `std/http`
use `std/json`
use `std/mem`

type Ping = { msg: text(1, 64) }

@span(`api.echo`)
@post(`/echo`)
export fn echo(req: record): record {
    return mem.limit(1<MB>) {
        let raw = json.decode(req.body) or return http.json(400, { err: `json` })
        let p = raw as Ping or return http.json(400, { err: `schema` })
        return http.json(200, { reply: p.msg })
    } or http.json(503, { err: `oom` })
}

let res = echo({ body: `\{"msg":"hi"}` })
assert(res.status == 200 && res.body.contains(`hi`), `typed http echo`)
```
