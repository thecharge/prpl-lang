# Redis-Lite TCP RESP & PUB/SUB Benchmark

Measures PRPL's native TCP RESP2 server (`examples/redis_lite/server.prpl`) backed by `Board<text>` and multi-client `SUBSCRIBE` / `UNSUBSCRIBE` / `PUBLISH` fanout.

## What is verified

1. Core RESP2 commands over TCP (`PING`, `SET`, `GET`, `INCR`, `DEL`, `EXISTS`, `DBSIZE`, null bulk replies, error replies).
2. Multi-client `PUB`/`SUB` over TCP (`SUBSCRIBE`, `PUBLISH` delivery count and fanout to multiple subscribers, `UNSUBSCRIBE` removal).
3. Multi-client pipelined TCP throughput (4 clients × 2,500 commands = 10,000 commands) and peak RSS, repeated under ASan/UBSan.

## Run locally

```sh
./benchmarks/redis_lite/run.sh
```

## Attribution

This independent RESP subset showcase has no affiliation with or endorsement by Redis Ltd.
"Redis" is a registered trademark of Redis Ltd.
