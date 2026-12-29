# Serve a typed HTTP request

Build a search endpoint with a page size from 1 through 100.
Then send a change with a nullable note to the same path.
You need a local PRPL compiler and two terminals. The browser playground cannot open a listening socket.

## Start the server

From the repository root, build the sample below. It listens on the loopback address.
The first argument selects port 8097. The second stops the server after five requests reach the dispatcher.

```sh
prpl build tests/language/http_fields/main.prpl -o search
PRPL_OTEL_MODE=stream ./search 8097 5 2>search.jsonl
```

## Try a request and repair it

Use the second terminal. The shell quotes keep both query parameters in one URL.

```sh
curl -i 'http://127.0.0.1:8097/search?name=Eve+%2B+%D0%AF&limit=%32'
curl -i 'http://127.0.0.1:8097/search?limit=1&%6Cimit=3'
curl -i 'http://127.0.0.1:8097/search?name=a%26b%3Dc&tag=a&tag=b'
```

| Request | Status | What happened |
| --- | ---: | --- |
| First | 200 | The page contains `Eve + Я` and the integer `2`. |
| Second | 400 | Both keys decode to `limit`. The handler rejects the duplicate. |
| Third | 200 | The name is `a&b=c`. Repeated tags are allowed. The page size defaults to 10. |

Why does the first number become an integer? Follow the values from that request through the handler.

The browser sends `limit=%32`. The server decodes `%32` to the text `2` and stores it in `req.query_params.limit`.
The call to `int` converts that text to a number.
The cast to `PageSize` accepts 2, so the handler returns HTTP 200.

The original query stays in `req.query`. Use that value to forward a query unchanged.
The decoded record `req.query_params` keeps the last value for each name.
Check `req.query_duplicates` first for fields that accept only one value.
Malformed escapes, zero bytes and invalid UTF-8 return 400 before dispatch.

## Send JSON

```sh
curl -i -H 'Content-Type: application/json' -d '{"id":5,"note":9}' http://127.0.0.1:8097/search
curl -i -H 'Content-Type: application/json' -d '{"id":4,"note":null}' http://127.0.0.1:8097/search
```

The server uses `stream_json: true` to decode the body.
`@validate(Change)` checks the decoded fields before calling `change`.
The number 9 fails the nullable text check. Expect 400 and `{"error":"invalid request body"}`.
The corrected request returns 201 with ID 4 and note `unset`.
The server now prints `5` and exits. Inspect [the request log](logging-and-observability.md).

Use the [recordings](#replay) to compare a rejected request with a corrected one.
Each recording starts a fresh server for one request. The excerpt shows the first 31 lines of the complete program.
Choose **POST · Invalid note** to see validation stop the request before `change` runs.
Then choose **POST · Null note** to reach the return on line 30.

## Submit the form in a browser

Restart the compiled program with three requests available.

```sh
./search 8097 3
```

Open `http://127.0.0.1:8097/` in a browser. The first request asks the PRPL handler named `form` for HTML.
The page includes two inputs and a short JavaScript function. Leave the page size at 101 and choose **Search**.

1. The browser sends the field values to `/search` on the same server.
2. The PRPL handler checks the integer against `PageSize`. The value 101 exceeds the upper bound.
3. The server sends HTTP 400. The browser reads the JSON and displays `400 · invalid query` below the form.
4. Change 101 to 2 and submit again. The page now shows `200 · Eve + Я · page size 2`.

The browser uses `textContent` to show the returned name as text. It never interprets that name as HTML.
The server stops after the third request. Restart it before reloading the page.

These are the three exchanges from the form test. The query labels show only the changing field.

```mermaid
sequenceDiagram
    Browser->>PRPL: GET /
    PRPL-->>Browser: 200 HTML
    Browser->>PRPL: GET /search?limit=101
    PRPL-->>Browser: 400 invalid query
    Browser->>PRPL: GET /search?limit=2
    PRPL-->>Browser: 200 Eve + Я, page size 2
```

The browser IDE runs PRPL inside WebAssembly. It can check records in memory but cannot start this listener.
Even with `net = true`, starting the server there reports `Cannot listen`.
Run the native executable or local VM to accept real HTTP requests.

## Read the complete program

This is `tests/language/http_fields/main.prpl`. The package grants network access with `net = true` under `[capabilities]`.

```prpl local
use `std/http`
use `std/log`

type PageSize = int(1, 100)
type Page = { limit: PageSize, name: text }

type Change = { id: int, note: text? }

fn bad(): record {
    return http.json(400, { error: `invalid query` })
}

@get(`/search`)
fn search(req: record): record {
    if req.query_duplicates.get(`limit`, false) || req.query_duplicates.get(`name`, false) {
        return bad()
    }
    let raw = req.query_params.get(`limit`, `10`)
    let count = int(raw) or return bad()
    let limit = count as PageSize or return bad()
    let page: Page = { limit: limit, name: req.query_params.get(`name`, ``) }
    let _ = log.info(`search.accepted`, { limit: limit })
    return http.json(200, page)
}

@validate(Change)
@post(`/search`)
fn change(req: record): record {
    let patch = req.body as Change or return http.json(400, {})
    return http.json(201, { id: patch.id, note: patch.note or `unset` })
}

@get(`/`)
fn form(req: record): record {
    let html = `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="icon" href="data:,">
<title>Search with PRPL</title>
<h1>Search with PRPL</h1>
<form action="/search">
  <label>Name <input name="name" value="Eve + Я"></label>
  <label>Page size <input name="limit" value="101"></label>
  <button>Search</button>
</form>
<p><output aria-live="polite"></output></p>
<script>
const form = document.querySelector("form")
const result = document.querySelector("output")
form.onsubmit = async event => \{
  event.preventDefault()
  const query = new URLSearchParams(new FormData(form))
  const button = form.querySelector("button")
  button.disabled = true
  try \{
    const reply = await fetch("/search?" + query)
    const page = await reply.json()
    result.textContent = reply.status + " · " +
      (reply.ok ? page.name + " · page size " + page.limit : page.error)
  } catch \{
    result.textContent = "Could not read the response. Try again."
  } finally \{
    button.disabled = false
  }
}
</script>
</html>`
    return { status: 200, content_type: `text/html; charset=utf-8`, body: html }
}

fn main(args: text[]) {
    let port = args.get(0) or exit `port required`
    let count = int(args.get(1) or `0`)
    let served = http.serve(`127.0.0.1:{port}`, http.app(), count, { stream_json: true }) or exit `Cannot listen. Run locally with network access and a free port.`
    print(served)
}
```

## Distinguish routing failures

Restart the server with a limit of two. Send these requests from your other terminal.

```sh
curl -i -X PUT http://127.0.0.1:8097/search
curl -i -X PUT http://127.0.0.1:8097/missing
```

The first response is 405. Its `Allow` header lists `GET, POST`.
The second response is 404 because no method matches that path.

In `examples/tasks_api/server.prpl`, middleware checks the request before the handler.
Hooks run in declaration order. Return `null` to continue or a response to stop.
A group named `/v1` covers that path and its descendants. It excludes the separate group `/v10`.

## Stop a service without losing a reply

The Linux [gateway project](../benchmarks/gateway.zip) includes a small backend and instructions for starting two copies.
Use `/health` to see whether the gateway responds. Use `/ready` to see whether it can route a lookup.
Stop both backends. Health stays at 200, but readiness changes to 503.

Look at the fourth argument to `http.serve` in `server.prpl`.
Setting `drain_notice_ms` to 500 gives the load balancer half a second to see the change before admission stops.
The native server sets `req.draining` during that interval after SIGTERM or Ctrl+C.
The readiness handler returns 503 immediately. Requests already in progress share a five-second network deadline after the listener closes.
Allow extra time for synchronous work inside a handler.

## Call a service with a private certificate

Suppose your development server uses a certificate for `localhost` signed by your team.
Save the team's public certificate authority bundle as `team.pem`.
In a project with the network capability, put this client in `main.prpl`.

```prpl
use `std/http`

fn main() {
    let reply = http.get(`https://localhost:8443/health`) or exit `request failed`
    print(reply.status, reply.body)
}
```

Start your HTTPS server and try both clients on Linux.
The default static Linux executable needs the OpenSSL 3 command on your path.
An executable built from emitted C with dynamic loading can use libssl directly.

```sh
PRPL_HTTP_CA_FILE="$PWD/team.pem" prpl run --vm main.prpl
prpl build main.prpl -o health
PRPL_HTTP_CA_FILE="$PWD/team.pem" ./health
```

The bundle replaces the default trust roots for these requests. The certificate must also match the host in the URL.
An address like `127.0.0.1` needs its own entry in the certificate.
To change the bundle, write a new file and rename it over the original.
The next request checks the new bundle before reusing a connection.

## Forward binary data

For a small binary asset, call `http.fetch(url, { response_base64: true })`.
The response body holds Base64 text even when the file contains zero bytes.
Return `` { status: 200, content_type: `application/octet-stream`, body_base64: reply.body } `` from the handler.
The listener decodes the text and sets the length from the bytes. Invalid Base64 returns status 500.
The gateway example in `examples/gateway/README.md` shows how to verify the four bytes of a color sample.
The client buffers the full response. Use this method for assets up to one MiB.

## Download a large report

Try “Switch a report between two servers” in the [gateway project](../benchmarks/gateway.zip).
It gives each server a different `daily.bin`. You can switch servers while the native gateway finishes a download.

The gateway supplies `relay_urls` when starting `http.serve`. Its handler returns `{ relay_index: 0, route_revision: 1 }` to select the first address.
Use plain HTTP with numeric IPv4 addresses for this local exercise. The gateway sends a fresh GET without forwarding client headers.
The upstream must return 200, one `Content-Length` and one `Content-Type: application/octet-stream`.
Encoded responses, redirects and invalid headers produce 502. An early disconnect after the headers leaves an incomplete download.

The native relay copies at most 16 KiB per read. Cancelling the download stops the copy and closes the upstream connection.
The VM handles one request at a time. Use the native build to try concurrent requests.

## More routes

| Goal | API | Example |
| --- | --- | --- |
| Test a request in memory | `http.app()` | `examples/tasks_api/tasks_api_test.prpl` |
| Select an integer path segment | `` @get(`/items/:int`) `` | `examples/gateway/server.prpl` |
| Read a named path parameter | `req.params.id` | `examples/gateway/main.prpl` |
| Send a list of events | `@sse` and `http.sse` | `examples/tasks_api/server.prpl` |
| Trace compiler and program time | `--otel` and `PRPL_OTEL_MODE` | [Trace a build](observability-otel.md) |
