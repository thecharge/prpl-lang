# `std/http`

Typed HTTP server, router, OpenAPI 3.1 generator, TLS, SSE, WebSockets, and `fetch` client.

## When to use

Use `std/http` to build REST APIs, webhooks, SSE streams, and HTTP clients.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `net` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `Router` | `http.Router(routes: text[]): Router` | Compile literal method and path rules. Use :name, :int, *, or ** segments. |
| `route` | `http.route(router: Router, method: text, path: text): int` | Return the matching rule index or -1. |
| `app` | `http.app(): fn(req: record): record` | Build the compiled HTTP handler from @get/@post/@sse/@stream/@middleware decorators. |
| `openapi` | `http.openapi(title?: text, version?: text): text` | Generate a compile-time OpenAPI 3.1.0 JSON specification from decorated routes. |
| `json` | `http.json(status: int, payload: any): record` | Build an application/json HTTP response record. |
| `text` | `http.text(status: int, body: text): record` | Build a text/plain HTTP response record. |
| `sse` | `http.sse(events: any): record` | Build a Server-Sent Events (text/event-stream) HTTP response record. |
| `stream` | `http.stream(chunks: any, content_type?: text): record` | Build a chunked streaming HTTP response record. |
| `params` | `http.params(pattern: text, path: text): record` | Extract named :param and ** wildcard segments from a matched path. |
| `with_params` | `http.with_params(req: record, pattern: text): record` | Attach extracted :param values to a request record. |
| `get` | `http.get(url: text): Response or HttpError` | Send an HTTP GET request. |
| `post` | `http.post(url: text, body: text): Response or HttpError` | Send an HTTP POST request. |
| `put` | `http.put(url: text, body: text): Response or HttpError` | Send an HTTP PUT request. |
| `patch` | `http.patch(url: text, body?: text): Response or HttpError` | Send an HTTP PATCH request. |
| `head` | `http.head(url: text): Response or HttpError` | Send an HTTP HEAD request. |
| `options` | `http.options(url: text): Response or HttpError` | Send an HTTP OPTIONS request. |
| `delete` | `http.delete(url: text): Response or HttpError` | Send an HTTP DELETE request. |
| `request` | `http.request(opts: record): Response or HttpError` | Send a custom HTTP request. |
| `fetch` | `http.fetch(url: text, init?: record): Response or HttpError` | WHATWG Fetch HTTP/HTTPS client. |
| `fetch_stream` | `http.fetch_stream(url: text, init?: record): text[] or HttpError` | Fetch an HTTP/HTTPS resource and return streamed lines. |
| `serve` | `http.serve(addr: text, handler: fn(req: record): record, max_requests?: int, options?: record): int or HttpError` | Serve HTTP/1.1 requests. |
| `serve_tls` | `http.serve_tls(addr: text, tls: record, handler: fn(req: record): record, max_requests?: int): int or HttpError` | Serve HTTPS/1.1 requests over TLS 1.2/1.3. |
| `serve_fixed` | `http.serve_fixed(port: int, path: text, body: text): int or HttpError` | Serve one fixed GET route on Linux loopback. |
| `url_parse` | `http.url_parse(raw: text): record or HttpError` | Parse an RFC 3986 URL into { scheme, username, password, host, port, path, query, fragment }. |
| `url_format` | `http.url_format(parts: record): text` | Format a URL parts record back into a URL string. |
| `url_resolve` | `http.url_resolve(base: text, rel: text): text or HttpError` | Resolve a relative URL reference against a base URL. |
| `query_parse` | `http.query_parse(qs: text): record` | Parse a URL query string into a key-value record. |
| `query_stringify` | `http.query_stringify(params: record): text` | Percent-encode a record into a URL query string. |
| `parse_cookies` | `http.parse_cookies(header: text): record` | Parse an HTTP Cookie header into a key-value record. |
| `set_cookie` | `http.set_cookie(name: text, value: text, opts?: record): text` | Format an RFC 6265 Set-Cookie header value. |
| `cors_headers` | `http.cors_headers(opts?: record): record` | Generate standard CORS response headers. |
| `ws_accept_key` | `http.ws_accept_key(key: text): text` | Compute the RFC 6455 Sec-WebSocket-Accept header value. |
| `ws_frame_encode` | `http.ws_frame_encode(opcode: int, payload: text, masked?: bool): int[]` | Encode a single RFC 6455 WebSocket frame into bytes. |
| `ws_frame_decode` | `http.ws_frame_decode(frame: int[]): record or HttpError` | Decode an RFC 6455 WebSocket frame into { fin, opcode, masked, payload, consumed }. |
| `HttpError` | `http.HttpError(...)` | Standard `std/http` member `HttpError`. |
| `Response` | `http.Response(...)` | Standard `std/http` member `Response`. |

## Errors, faults, and complexity

- **Errors and faults:** Network or TLS failures return `HttpError`. Missing `net` capability is rejected.
- **Complexity:** Route matching is `O(routes)`. URL and query parsing run in `O(n)`.

## Runnable example

```prpl
use `std/http`
let parsed = http.url_parse(`https://prpl.sndv.xyz/docs?v=1`) or exit `url parse failed`
let qs = http.query_stringify({ page: `2` })
assert(parsed.host == `prpl.sndv.xyz` && qs == `page=2`, `URL and query helpers work`)
print(parsed.host, qs)
```

Back to [Standard Library Index](index.md).
