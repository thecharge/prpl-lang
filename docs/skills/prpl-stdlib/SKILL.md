---
name: prpl-stdlib
description: Standard library catalog of all PRPL std/* modules, capability gates, and common call signatures.
---

# PRPL Standard Library (66 Modules)

Import modules with backticks: ``use `std/data` ``. Check `pkg.toml` `[capabilities]` before adding `std/fs`, `std/http`, `std/os`, or `std/db`.

## Live Catalog

- **Data & codecs**: `std/csv`, `std/data`, `std/encoding`, `std/frame`, `std/html`, `std/json`, `std/regex`, `std/search`, `std/text`.
- **Collections & sync**: `std/array`, `std/board`, `std/bpe`, `std/bytes`, `std/map`, `std/once`, `std/pool`, `std/queue`, `std/set`, `std/sort`.
- **System & I/O**: `std/crypto`, `std/db`, `std/fs`, `std/graph`, `std/http`, `std/log`, `std/mem`, `std/meta`, `std/os`, `std/probe`, `std/testing`, `std/time`.
- **Math & scientific**: `std/decimal`, `std/fft`, `std/fixed`, `std/gpu`, `std/integrate`, `std/interpolate`, `std/iso`, `std/linalg`, `std/math`, `std/ndimage`, `std/optimize`, `std/plot`, `std/signal`, `std/sparse`, `std/spatial`, `std/stats`.
- **More**: `std/bits`, `std/ble`, `std/buf`, `std/cert`, `std/coap`, `std/compress`, `std/grpc`, `std/hid`, `std/mqtt`, `std/net`, `std/path`, `std/pqc`, `std/quic`, `std/ram`, `std/rpc`, `std/sdio`, `std/ui`, `std/usb`, `std/wifi`.

## Key Signatures

- `std/data`: `data.parse(raw, fmt)` / `data.format(val, fmt)` (`json`, `jsonl`, `yaml`, `csv`, `psv`, `tsv`).
- `std/json`, `std/text`, `std/regex`, `std/sort` (`sort.topk`), `std/graph` (`graph.new`), `std/mem` (`mem.limit`).

```prpl
use `std/json`

let obj = json.decode(`\{"tag":"core"}`) or { tag: `` }
assert(obj.tag == `core`, `stdlib json decode`)
```
