# Chapter 12: HTTP Services, Validation, TLS, Auth, and OpenAPI
Build production HTTP APIs with typed route decorators and zero external frameworks.

## Built-In HTTP Capabilities

| Capability | Built-In API | Notes |
| :--- | :--- | :--- |
| Routing & Groups | `@get`, `@post`, `@put`, `@patch`, `@delete`, `@group` | Named `:id` path params and typed responses |
| Validation | `@validate(Schema)` | Rejects invalid JSON with HTTP 400 automatically |
| OpenAPI 3.1 | `http.openapi(title, version)` | Generates Swagger JSON directly from declared routes |
| TLS & Auth | `http.serve_tls`, `encoding.basic_auth`, `crypto.hmac_sha256` | Native HTTPS, Basic Auth, Bearer, and signed JWTs |
| Streaming & Fetch | `@sse`, `@stream`, `http.fetch` | Server-Sent Events, chunked responses, web-standard fetch |

## Step-by-Step: Test Routes, Middleware, and Validation
1. Expose `/health` for readiness probes and protect `/api/v1` with `@middleware`.
2. Attach `@validate(CreateUser)` to reject bad payloads before the handler runs.
3. Call `http.app()` inside a `test` block to verify status codes without opening a socket.

```prpl
use `std/http`

use `std/json`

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

@get(`/health`)
fn book_health(req: record): record {
    return http.json(200, { status: `ok` })
}

@sse(`/events`)
fn book_events(req: record): record {
    return http.sse([{ event: `tick`, data: `1` }])
}

@stream(`/chunks`)
fn book_chunks(req: record): record {
    return http.stream([`a`, `b`], `text/plain`)
}

test `HTTP Route Decorators, Health, Validation, and Streams` {
    let app = http.app()
    let health = app({ method: `GET`, path: `/health`, token: `` })
    let denied = app({ method: `GET`, path: `/api/v1/users/42`, token: `no` })
    let ok = app({ method: `GET`, path: `/api/v1/users/42`, token: `ok` })
    let bad = app({ method: `POST`, path: `/api/v1/users`, token: `ok`, body: { name: ``, age: 12 } })
    let created = app({ method: `POST`, path: `/api/v1/users`, token: `ok`, body: { name: `Ada`, age: 36 } })
    let ev = app({ method: `GET`, path: `/events`, token: `` })
    let st = app({ method: `GET`, path: `/chunks`, token: `` })
    assert(health.status == 200, `health endpoint returns 200`)
    assert(denied.status == 401, `middleware rejects unauthorized requests`)
    assert(ok.status == 200 && ok.body == `\{"id":"42"}`, `named route params resolve`)
    assert(bad.status == 400, `schema validation rejects invalid payload`)
    assert(created.status == 201, `valid payload reaches handler`)
    assert(ev.content_type == `text/event-stream`, `SSE sets event-stream content type`)
    assert(st.content_type == `text/plain`, `chunked stream preserves content type`)
    print(`http app ok: {health.status} {ok.status} {created.status} {ev.content_type}`)
}
```

Output:

```text
http app ok: 200 200 201 text/event-stream
```

Verified test: `HTTP Route Decorators, Health, Validation, and Streams` (`ea0abcbda268`).
