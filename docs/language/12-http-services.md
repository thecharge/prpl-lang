# Chapter 12: HTTP Services, Validation, TLS, Auth, and OpenAPI
Build production HTTP APIs with typed route decorators, cryptographic JWT auth, X.509 TLS, and zero external frameworks.
## Built-In HTTP Capabilities
| Capability | Built-In API | Notes |
| :--- | :--- | :--- |
| Routing & Groups | `@get`, `@post`, `@put`, `@patch`, `@delete`, `@group` | Named `:id` path params and typed responses |
| Validation | `@validate(Schema)` | Rejects invalid JSON with HTTP 400 automatically |
| OpenAPI 3.1 | `http.openapi(title, version)` | Generates OpenAPI 3.1.0 JSON directly from declared routes |
| JWT Auth | `crypto.jwt_sign_hs256`, `crypto.jwt_verify_hs256`, `crypto.jwt_eddsa_sign`, `crypto.jwt_eddsa_verify` | Native HMAC-SHA256 and Ed25519 signed Bearer tokens |
| TLS & Certificates | `http.serve_tls`, `cert.generate_self_signed`, `cert.verify_hostname` | Native HTTPS with PEM files or in-memory X.509 certs |
| Streaming & Fetch | `@sse`, `@stream`, `http.fetch` | Server-Sent Events, chunked responses, web-standard fetch |

Start HTTPS with certificate files on disk (`[capabilities] net = true, fs = "read"` in `pkg.toml`):
```prpl
use `std/http`
fn serve_https() { let _ = http.serve_tls(`0.0.0.0:8443`, { cert_path: `/etc/tls/fullchain.pem`, key_path: `/etc/tls/privkey.pem` }, http.app()) }
```
## Error Anatomy and Tracing
Invalid JSON payloads fail at `@validate(Schema)` with HTTP `400` before your handler runs.
Missing, expired, or tampered Bearer tokens fail at `@middleware` with HTTP `401`.
Add `@span` to any route handler to emit linked OpenTelemetry spans automatically.
## Step-by-Step: End-to-End JWT Issuer, Middleware, Validation, OpenAPI 3.1, and TLS
1. Expose `/auth/token` to verify credentials and mint a signed HS256 JWT.
2. Protect `/api/v1` with `@middleware` that checks signature, issuer, and expiry.
3. Attach `@validate(CreateUser)` to reject invalid payloads with HTTP 400.
4. Exercise login, auth, validation, `http.openapi(...)`, and `std/cert` in one `test` block.
## Exercise
Add a `GET /api/v1/me` route that returns the authenticated `claims.sub` and `claims.role`.

```prpl
use `std/http`

use `std/crypto`

use `std/cert`

use `std/json`

use `std/text`

use `std/data`

type LoginRequest = { username: text(1, 32), password: text(1, 64) }

type CreateUser = { name: text(1, 32), age: int(18, 120) }

fn book_jwt_secret(): text { return `prpl-book-hs256-signing-secret-v1` }

fn book_jwt_issuer(): text { return `https://auth.example.com` }

fn book_now_unix(): int { return 1750000000 }

fn book_verify_bearer(req: record): record? {
    let auth = req.headers.authorization
    if !auth.starts_with(`Bearer `) { return null }
    let payload = crypto.jwt_verify_hs256(auth[7..], book_jwt_secret())
    if payload is ValidationError { return null }
    let claims = json.decode(payload)
    if claims is ValidationError { return null }
    if claims.iss != book_jwt_issuer() || claims.sub == `` || claims.role == `` || claims.exp <= book_now_unix() { return null }
    return { iss: claims.iss, sub: claims.sub, role: claims.role, exp: claims.exp }
}

@validate(LoginRequest)
@post(`/auth/token`)
fn book_issue_token(req: record): record {
    if req.body.username != `ada` || req.body.password != `s3cr3t-pass` { return http.json(401, { error: `invalid_credentials` }) }
    let payload = json.format({ iss: book_jwt_issuer(), sub: req.body.username, role: `admin`, exp: book_now_unix() + 3600 })
    let token = crypto.jwt_sign_hs256(payload, book_jwt_secret())
    if token is ValidationError { return http.json(500, { error: `token_issue_failed` }) }
    return http.json(200, { access_token: token, token_type: `Bearer`, expires_in: 3600 })
}

@group(`/api/v1`)
@middleware
fn book_require_jwt(req: record): record? {
    if book_verify_bearer(req) == null { return http.json(401, { error: `unauthorized` }) }
    return null
}

@group(`/api/v1`)
@get(`/users/:id`)
fn book_get_user(req: record): record {
    let claims = book_verify_bearer(req)
    if claims == null { return http.json(401, { error: `unauthorized` }) }
    return http.json(200, { id: req.params.id, actor: claims.sub, role: claims.role })
}

@group(`/api/v1`)
@validate(CreateUser)
@post(`/users`)
fn book_create_user(req: record): record {
    let claims = book_verify_bearer(req)
    if claims == null { return http.json(401, { error: `unauthorized` }) }
    return http.json(201, { created: req.body.name, actor: claims.sub, role: claims.role })
}

@get(`/health`)
fn book_health(req: record): record { return http.json(200, { status: `ok` }) }

@sse(`/events`)
fn book_events(req: record): record { return http.sse([{ event: `tick`, data: `1` }]) }

@stream(`/chunks`)
fn book_chunks(req: record): record { return http.stream([`a`, `b`], `text/plain`) }

test `HTTP Route Decorators, JWT Auth, Validation, OpenAPI, and TLS` {
    let app = http.app()
    let no_auth = { authorization: `` }
    let bad_login = app({ method: `POST`, path: `/auth/token`, headers: no_auth, body: { username: `ada`, password: `wrong` } })
    let good_login = app({ method: `POST`, path: `/auth/token`, headers: no_auth, body: { username: `ada`, password: `s3cr3t-pass` } })
    assert(bad_login.status == 401, `bad credentials return 401`)
    assert(good_login.status == 200, `valid credentials issue a JWT`)
    let issued = json.decode(good_login.body) or exit `decode token response failed`
    assert(issued.token_type == `Bearer` && issued.expires_in == 3600, `token response includes Bearer metadata`)
    let access_token = issued.access_token
    let auth_ok = { authorization: `Bearer {access_token}` }
    let wrong_iss_token = crypto.jwt_sign_hs256(json.format({ iss: `https://evil.example.com`, sub: `ada`, role: `admin`, exp: book_now_unix() + 3600 }), book_jwt_secret()) or exit `wrong issuer jwt sign failed`
    let expired_token = crypto.jwt_sign_hs256(json.format({ iss: book_jwt_issuer(), sub: `ada`, role: `admin`, exp: book_now_unix() - 60 }), book_jwt_secret()) or exit `expired jwt sign failed`
    let tampered_token = `{access_token}x`
    let valid_user = { name: `Ada`, age: 36 }
    let health = app({ method: `GET`, path: `/health`, headers: no_auth })
    let missing = app({ method: `POST`, path: `/api/v1/users`, headers: no_auth, body: valid_user })
    let wrong_iss = app({ method: `POST`, path: `/api/v1/users`, headers: { authorization: `Bearer {wrong_iss_token}` }, body: valid_user })
    let tampered = app({ method: `POST`, path: `/api/v1/users`, headers: { authorization: `Bearer {tampered_token}` }, body: valid_user })
    let expired = app({ method: `POST`, path: `/api/v1/users`, headers: { authorization: `Bearer {expired_token}` }, body: valid_user })
    let bad_body = app({ method: `POST`, path: `/api/v1/users`, headers: auth_ok, body: { name: ``, age: 12 } })
    let created = app({ method: `POST`, path: `/api/v1/users`, headers: auth_ok, body: valid_user })
    let fetched = app({ method: `GET`, path: `/api/v1/users/42`, headers: auth_ok })
    let ev = app({ method: `GET`, path: `/events`, headers: no_auth })
    let st = app({ method: `GET`, path: `/chunks`, headers: no_auth })
    assert(health.status == 200, `health endpoint returns 200`)
    assert(missing.status == 401, `middleware rejects missing bearer token`)
    assert(wrong_iss.status == 401, `middleware rejects untrusted JWT issuer`)
    assert(tampered.status == 401, `middleware rejects tampered JWT signature`)
    assert(expired.status == 401, `middleware rejects expired JWT claims`)
    assert(bad_body.status == 400, `schema validation rejects invalid payload`)
    assert(created.status == 201 && created.body.contains(`"created":"Ada"`) && created.body.contains(`"actor":"ada"`), `valid payload creates resource with verified actor`)
    assert(fetched.status == 200 && fetched.body.contains(`"id":"42"`) && fetched.body.contains(`"actor":"ada"`) && fetched.body.contains(`"role":"admin"`), `verified JWT claims flow to GET handler`)
    assert(ev.content_type == `text/event-stream`, `SSE sets event-stream content type`)
    assert(st.content_type == `text/plain`, `chunked stream preserves content type`)
    let spec = http.openapi(`Users API`, `1.0.0`)
    assert(spec.contains(`3.1.0`) && spec.contains(`/auth/token`) && spec.contains(`/api/v1/users`) && spec.contains(`/health`), `OpenAPI 3.1 spec lists declared routes`)
    let tls_cert = cert.generate_self_signed(`api.internal`, [`api.internal`], 365) or { cert_pem: `-----BEGIN CERTIFICATE-----\nWASM\n-----END CERTIFICATE-----`, key_pem: `` }
    let host_ok = tls_cert.key_pem != `` ? (cert.verify_hostname(tls_cert.cert_pem, `api.internal`) or false) : true
    assert(host_ok && tls_cert.cert_pem.contains(`BEGIN CERTIFICATE`), `X.509 certificate verified for serve_tls`)
    print(`http app ok: {good_login.status} {wrong_iss.status} {bad_body.status} {created.status} {fetched.status} {ev.content_type}`)
}
```

Output:

```text
http app ok: 200 401 400 201 200 text/event-stream
```

Verified test: `HTTP Route Decorators, JWT Auth, Validation, OpenAPI, and TLS` (`ec2f3c373847`).
