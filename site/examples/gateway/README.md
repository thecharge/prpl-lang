# Route a request

Edit the paths in Arguments and select Run. Try `/items/42 /missing /assets/logo`.
This browser simulation sends no traffic. Each matching path selects a fixed example destination.
Change the item address in the source and rerun the same arguments to see the effect.

## Watch three local services

On Linux, open this folder from the checkout or extract `share/prpl/examples/gateway.zip` from your PRPL installation.
With `prpl`, GCC and Python 3.10 or later on your path, run one command.

```sh
python3 watch.py
```

It builds the gateway and two independent PRPL services. They listen on loopback ports 8080, 8081 and 8082.
Use `--port 9000` to move all three to ports 9000 through 9002.
In another terminal, try a lookup.

```sh
curl -i http://127.0.0.1:8080/v1/priority/42
```

Press `p` and Enter in the monitor. When the primary shows DOWN, repeat the lookup.
Expect `x-gateway-upstream: backup` and two attempts. GET retries increases by one.
Press `p` and Enter again, wait one second and repeat. The primary should answer on the first try.

Press `2` and Enter to choose the backup for the next report. Fetch the report and watch the revision advance.

```sh
curl -sS -D - -o /dev/null http://127.0.0.1:8080/v1/reports/daily
```

Press `i` and Enter, then fetch again. The terminal shows a rejected reload and keeps the previous revision.
Press `1` and Enter, then repeat the download to repair it. Use `q` and Enter to close all three services.

Clients counts accepted sockets, including idle connections. Worker queue counts sockets awaiting collection by workers.
Open requests includes handlers waiting for admission and downloads in progress.
Handled counts finished calls, including errors and cancellations. Requests per second uses the difference between samples.
Health probes go directly to each backend. The display counts retries for lookups and assets.

CPU measures the gateway process over each interval. One full core reads 100 percent.
RSS shows its resident memory in KiB. Use `--json` for samples including the process ID and CPU ticks.
The launcher uses a temporary directory. The transfer journal and identity fixtures below need separate setup.

## Run a real gateway

Enter `examples/gateway` in the source checkout or unpack `share/prpl/examples/gateway.zip` from the Linux installation.
Build the gateway and the sample lookup service in that directory.

```sh
prpl build server.prpl -o gateway
prpl build lookup/main.prpl -o upstream
```

In the first terminal, start the gateway with tracing. In another terminal, try both probes before starting either backend.

```sh
PRPL_OTEL_MODE=stream ./gateway 2>gateway.jsonl
```

```sh
curl -i http://127.0.0.1:8080/health
curl -i http://127.0.0.1:8080/ready
```

Health returns 200 while the server is running. Readiness returns 503 until a backend answers its own health check.
Start `./upstream 8081` and `./upstream 8082` in separate terminals. Repeat both probes and look for two 200 responses.
Read the machine readable API at `/openapi.json`. The compiler builds the path list from route decorators.
Find the transfer schema under `paths`, `/v1/transfers`, `post` and `requestBody`.
Its required fields and integer bounds come from the `Transfer` definition in `server.prpl`.
The gateway adds the response codes, request headers and quota security policy.

```sh
curl -fsS http://127.0.0.1:8080/openapi.json
```

Then try a lookup. The server forwards the original query to the selected backend.
For JSON lookups each connection or read can wait up to 750 milliseconds.
If the selected server stalls, the gateway tries the other server once.
The timeout applies separately to each wait. Both attempts contribute to total latency.

```sh
curl -i 'http://127.0.0.1:8080/v1/transactions/27?unit=EUR'
```

Read `x-gateway-upstream` and `x-gateway-attempts`. A final digit from 7 to 9 selects backup first.
Stop that service and repeat. If primary succeeds, the headers show `primary` and `2`.
If both fail, the response is 503. Use `GATEWAY_LISTEN`, `GATEWAY_PRIMARY` and `GATEWAY_BACKUP` to change addresses.
The benchmark in `benchmarks/gateway` starts its own services and checks every reply.

Start the backup again. The priority route always tries the primary first when its cooldown has expired.
Stop the primary and issue the next command twice within one second.

```sh
curl -i 'http://127.0.0.1:8080/v1/priority/19?q=08%2B1'
```

The first request takes two attempts. The second goes straight to the backup and takes one.
Restart the primary. After one second the next request tries it again. The weighted transaction route keeps its own policy.

## Resume the selection feed

Each successful priority lookup adds an event with the chosen service, number of tries, sequence and response status.
Read the feed, save the last ID, make one more priority request and ask for newer events.

```sh
curl -fsS http://127.0.0.1:8080/v1/events -o selections.txt
cat selections.txt
last="$(awk '/^id: / { id=$2 } END { print id }' selections.txt)"
curl -fsS http://127.0.0.1:8080/v1/priority/20
curl -i -H "Last-Event-ID: $last" http://127.0.0.1:8080/v1/events
```

The second response contains only the new event. Repeat the last request with the new ID for an empty response.
Each connection ends after the current snapshot. The gateway retains 32 events in memory.
A restart or an expired ID returns 409. Fetch the current snapshot without a cursor to restart.

## Forward a binary file

Fetch the four bytes of a color sample and inspect the response headers.

```sh
curl -fsS -D swatch.headers http://127.0.0.1:8080/assets/swatch.bin -o swatch.bin
cat swatch.headers
od -An -tx1 swatch.bin
```

Look for `00 ff 10 00`, `application/octet-stream`, request ID `swatch` and cache policy `no-store`.
The asset handler uses `response_base64: true` for the upstream fetch.
Passing that text in `body_base64` makes the server decode it and count the original bytes.
The client receives the binary data. The example buffers each asset and limits upstream bodies to one MiB.

Press Ctrl+C in the gateway terminal. For half a second, readiness returns 503 with `draining` while health stays available.
Then the listener closes. The server gives pending network requests up to five seconds to finish.
Stop each remaining backend with Ctrl+C.

## Switch a report between two servers

Start with all three listeners stopped. Create a temporary directory in one terminal and run this block there.
The empty second argument disables the transfer journal. The third names the directory containing `daily.bin`.

```sh
demo=$(mktemp -d)
mkdir "$demo/first" "$demo/second"
printf 'morning\n' > "$demo/first/daily.bin"
printf 'evening\n' > "$demo/second/daily.bin"
printf '{"revision":1,"backend":"primary"}' > "$demo/route.json"
./upstream 8081 '' "$demo/first" &
first=$!
./upstream 8082 '' "$demo/second" &
second=$!
GATEWAY_ROUTE_FILE="$demo/route.json" ./gateway &
gateway=$!
```

Wait for the listeners to start. Fetch the first report, replace the file in one rename and fetch again.

```sh
url=http://127.0.0.1:8080/v1/reports/daily
curl -i "$url"
printf '{"revision":2,"backend":"backup"}' > "$demo/new"
mv "$demo/new" "$demo/route.json"
curl -i "$url"
```

The first request prints `morning` with `X-Route-Revision: 1`. The next prints `evening` with revision 2.
Each download keeps its chosen server until completion or cancellation.
Try a spelling error, then return to the first server.

```sh
printf '{"revision":3,"backend":"primry"}' > "$demo/new"
mv "$demo/new" "$demo/route.json"
curl -i "$url"
printf '{"revision":3,"backend":"primary"}' > "$demo/new"
mv "$demo/new" "$demo/route.json"
curl -i "$url"
kill "$gateway" "$first" "$second"
wait
```

Expect `X-Route-Reload: rejected` with revision 2 and `evening`, then `current` with revision 3 and `morning`.
Only report requests read the file. Keep its directory private and replace the file with a higher revision when changing servers.
The gateway can select only the two addresses supplied at startup.

## Retry a transfer after a lost reply

The sample records a debit and credit in integer cents. It uses local files and moves no money.
Give one primary process its own empty directory on a local Linux filesystem.

```sh
mkdir journal
./upstream 8081 journal
```

Start `./gateway` in another terminal. Then submit this request twice.

```sh
curl -i http://127.0.0.1:8080/v1/transfers \
  -H 'Content-Type: application/json' -H 'Idempotency-Key: batch-22' \
  -d '{"source":17,"destination":22,"amount":1250}'
cat journal/key-batch-22.json
```

Both responses have status 201 and the same ID. The file contains both the key and the two entries, −1250 and 1250.
Stop the primary and restart it with the same directory. The request returns the original receipt.
Change the amount to 1300 with the same key to see a 409 conflict.

The two account numbers must differ and fall between 1 and 1,000,000.
The gateway accepts integer amounts from 1 to 1,000,000,000 cents.
Use 1 to 64 ASCII letters, digits, underscores or hyphens for the key.

The gateway sends writes only to the primary. A missing reply returns 502 with status `uncertain`.
Retry with the same key and values to retrieve the result. Without a key, another submission can create another transfer.
Check the journal first. This example has no account authentication or balance checks.

## Try two local identities

Stop other listeners on port 8080. Use the sample tokens only on loopback.
Start this command in the first terminal.

```sh
GATEWAY_BLUE_TOKEN=blue-fixture GATEWAY_GREEN_TOKEN=green-fixture ./gateway
```

Run the next commands in another terminal. Each identity gets four requests per one second window.
The first accepted request starts its window. Changing the claimed tenant never changes the identity behind the token.

```sh
curl -i http://127.0.0.1:8080/v1/quota
curl -i -H 'Authorization: Bearer blue-fixture' -H 'X-Tenant: green' http://127.0.0.1:8080/v1/quota
for n in 1 2 3 4 5; do
    curl -i -H 'Authorization: Bearer blue-fixture' http://127.0.0.1:8080/v1/quota
done
curl -i -H 'Authorization: Bearer green-fixture' http://127.0.0.1:8080/v1/quota
```

Expect 401 without a token and 403 for a mismatched tenant.
The fifth blue request within the window returns 429. Green still receives 200 and has three requests left.
Only `/v1/quota` checks this local identity. The other routes remain public.

## Check the same identity over TLS

On Linux, build with GCC and OpenSSL 3 available. The package disallows starting child processes.
This build uses libssl inside the server. The default static build cannot start the external OpenSSL helper under that policy.
The following commands create a local certificate for `localhost` inside a new private directory.

```sh
gcc --version
prpl build --emit-c server.prpl -o gateway.c
gcc -std=c11 -O1 gateway.c -pthread -lm -o gateway-tls
keys="$(mktemp -d)"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj '/CN=localhost' \
    -addext 'subjectAltName=DNS:localhost' -keyout "$keys/server.key" -out "$keys/server.pem"
GATEWAY_BLUE_TOKEN=blue-fixture GATEWAY_TLS_CERT="$keys/server.pem" GATEWAY_TLS_KEY="$keys/server.key" \
    GATEWAY_MAX_REQUESTS=1 ./gateway-tls 127.0.0.1:8443 &
listener=$!
curl --retry 3 --retry-connrefused --cacert "$keys/server.pem" -H 'Authorization: Bearer blue-fixture' https://localhost:8443/v1/quota
wait "$listener"
```

The TLS exercise serves only the quota route. Expect tenant `blue` and three requests left.
The listener exits after one request. The private key and certificate stay in `$keys` for this example.

## About this example

This independent PRPL showcase has no affiliation with NGINX, Envoy or Caddy.
NGINX, Envoy and Caddy are trademarks of their respective owners.
