# Gateway Network Failover Benchmark

Measures PRPL's native HTTP reverse-proxy gateway (`examples/gateway/server.prpl`) built on `http.Router`, `http.serve`, `http.get`, `board`, `@span`, and 12-Factor environment configuration.

## What is verified

1. Route matching (`/items/:int`, `/assets/*`, `/health`) and 404 rejection on unmatched paths.
2. Live primary upstream kill under traffic with automatic failover to backup and zero dropped requests.
3. Circuit-breaker cooldown and automatic recovery when the primary upstream returns.
4. Sustained proxying throughput and peak RSS, repeated under ASan/UBSan.

## Run locally

```sh
./benchmarks/gateway/run.sh
```

## Attribution

This independent PRPL showcase has no affiliation with NGINX, Envoy, or Caddy.
NGINX, Envoy, and Caddy are trademarks of their respective owners.
