# Chapter 12: HTTP Services, Validation, TLS, Auth, and OpenAPI
Build production HTTP APIs with `@group`, `@get`, `@post`, `@put`, `@patch`, `@delete`, `@sse`, `@stream`, and `@middleware`.
Add `@validate(Schema)` to reject bad JSON with HTTP 400 before your handler runs.
Call `http.openapi(title, version)` to generate an OpenAPI 3.1 spec directly from your routes.
Use `http.serve_tls(...)` for HTTPS/TLS, `encoding.basic_auth(...)` for Basic Auth, and `crypto.hmac_sha256(...)` for signed tokens/JWTs.
See the complete [HTTP Services Guide](../guides/http-services.md) for all built-in HTTP APIs, streaming, and auth recipes.

```prpl
use `std/http`

type CreateUser = { name: text(1, 32), age: int(18, 120) }

@group(`/api/v1`)
@middleware
fn book_require_token(req: record): record? {
    if req.token != `ok` {
        return http.json(401, { error: `unauthorized` })
    }
    return null
}

@group(`/api/v1`)
@get(`/users/:id`)
fn book_get_user(req: record): record {
    return http.json(200, { id: req.params.id })
}

@group(`/api/v1`)
@validate(CreateUser)
@post(`/users`)
fn book_create_user(req: record): record {
    return http.json(201, { created: req.body.name })
}

@sse(`/events`)
fn book_events(req: record): record {
    return http.sse([{ event: `tick`, data: `1` }])
}

@stream(`/chunks`)
fn book_chunks(req: record): record {
    return http.stream([`a`, `b`], `text/plain`)
}

test `HTTP Route Decorators, SSE, and Streams` {
    let app = http.app()
    let denied = app({ method: `GET`, path: `/api/v1/users/42`, token: `no` })
    let ok = app({ method: `GET`, path: `/api/v1/users/42`, token: `ok` })
    let bad = app({ method: `POST`, path: `/api/v1/users`, token: `ok`, body: { name: ``, age: 12 } })
    let created = app({ method: `POST`, path: `/api/v1/users`, token: `ok`, body: { name: `Ada`, age: 36 } })
    let ev = app({ method: `GET`, path: `/events`, token: `` })
    let st = app({ method: `GET`, path: `/chunks`, token: `` })
    assert(denied.status == 401, `middleware rejects unauthorized requests`)
    assert(ok.status == 200 && ok.body == `\{"id":"42"}`, `named route params resolve`)
    assert(bad.status == 400, `schema validation rejects invalid payload`)
    assert(created.status == 201, `valid payload reaches handler`)
    assert(ev.content_type == `text/event-stream`, `SSE sets event-stream content type`)
    assert(st.content_type == `text/plain`, `chunked stream preserves content type`)
    print(`http app ok: {ok.status} {created.status} {ev.content_type}`)
}
```

Output:

```text
http app ok: 200 201 text/event-stream
```

Verified test: `HTTP Route Decorators, SSE, and Streams` (`ef974e40da0d`).
