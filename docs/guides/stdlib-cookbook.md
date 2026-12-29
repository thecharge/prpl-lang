# Standard Library Cookbook

PRPL ships 65 `std/*` modules with zero external runtime dependencies.
Import any module with backticks: ``use `std/json` ``.
Check `pkg.toml` `[capabilities]` when using `std/fs`, `std/http`, `std/net`, `std/os`, `std/db`, or `std/regex` file search.

## Module Map (65 `std/*` Modules)

| Domain | Modules |
| --- | --- |
| Files, paths, and OS | `std/fs`, `std/path`, `std/os`, `std/mem`, `std/meta`, `std/log`, `std/probe`, `std/time` |
| Data, text, and codecs | `std/json`, `std/data`, `std/csv`, `std/compress`, `std/encoding`, `std/regex`, `std/text`, `std/html`, `std/bytes`, `std/buf`, `std/bpe`, `std/iso` |
| Collections and sync | `std/map`, `std/set`, `std/queue`, `std/board`, `std/once`, `std/pool`, `std/testing` |
| Networking and web | `std/http`, `std/net`, `std/rpc`, `std/db`, `std/quic`, `std/grpc`, `std/mqtt`, `std/coap` |
| Crypto, certs, and PQC | `std/crypto`, `std/cert`, `std/pqc` |
| Graph and algorithms | `std/graph`, `std/sort`, `std/search`, `std/bits`, `std/math`, `std/decimal`, `std/stats` |
| Scientific and GPU | `std/array`, `std/frame`, `std/linalg`, `std/fft`, `std/signal`, `std/sparse`, `std/spatial`, `std/integrate`, `std/interpolate`, `std/optimize`, `std/ndimage`, `std/plot`, `std/gpu` |
| Hardware and embedded | `std/hid`, `std/usb`, `std/sdio`, `std/ram`, `std/ble`, `std/wifi` |
| Design system UI | `std/ui` |

## 1. Files, Paths, and OS (`std/fs`, `std/path`, `std/os`)

Normalize paths cleanly with `std/path`.
Write, hash, and clean up temporary files with `std/fs`.
Inspect host metadata and environment variables with `std/os`.

```prpl
use `std/fs`
use `std/os`
use `std/path`

let joined = path.normalize(path.join(`configs/../configs`, `service.toml`))
let stem = path.stem(joined)
let json_path = path.with_ext(joined, `json`)
assert(stem == `service` && path.basename(json_path) == `service.json`, `path helpers`)

let tmp = fs.temp_file(`prpl-cookbook-`) or exit `temp file failed`
fs.write(tmp, `alpha\nbeta`) or exit `write failed`
let body = fs.read(tmp) or exit `read failed`
let digest = fs.sha256(tmp) or exit `hash failed`
fs.remove(tmp) or exit `remove failed`

assert(body == `alpha\nbeta` && digest.len == 64, `temp file round-trip`)
assert(os.cpu_count() >= 1 && os.platform().len > 0, `host info`)
print(os.platform(), os.arch(), stem, digest[..12])
```

## 2. Data, Codecs, Compression, and Regex (`std/json`, `std/data`, `std/compress`, `std/regex`)

Decode untrusted JSON, YAML, CSV, PSV, or TSV with `std/json` and `std/data`, then validate with `as Type`.
Compress text payloads with `std/compress` and extract structured tokens with `std/regex`.

```prpl
use `std/compress`
use `std/data`
use `std/json`
use `std/regex`

type Row = { sku: text, qty: int }

let csv_raw = `sku,qty\nbolt,12\nnut,30`
let parsed_csv = data.parse(csv_raw, `csv`) or exit `bad csv`
let rows = parsed_csv as Row[] or exit `bad row schema`
assert(rows.len == 2 && rows[1].sku == `nut` && rows[1].qty == 30, `typed csv`)

let yaml_raw = `service: billing\nport: 8443`
let cfg = data.parse(yaml_raw, `yaml`) or exit `bad yaml`
let serialized = json.format(cfg)
let gz = compress.gzip(serialized)
let plain = compress.gunzip(gz) or exit `gunzip failed`
assert(plain == serialized, `gzip round-trip`)

let ids = regex.find_all(`[A-Z]+-[0-9]+`, `tickets: OPS-12 and SEC-404`)
let redacted = regex.replace(`[0-9]+`, `id=9821`, `***`)
assert(ids == [`OPS-12`, `SEC-404`] && redacted == `id=***`, `regex extract and replace`)
print(rows[0].sku, ids, redacted)
```

## 3. Networking, Web, and RPC (`std/http`, `std/net`, `std/rpc`)

Build URLs, parse queries, route paths, and frame WebSocket packets with `std/http`.
Frame binary RPC messages with W3C `traceparent` headers using `std/rpc`.
For raw TCP, UDP, and DNS sockets, import ``use `std/net` `` and grant the `net` capability in `pkg.toml`.

```prpl
use `std/http`
use `std/rpc`

let resolved = http.url_resolve(`https://api.example.test/v1/`, `orders?status=open&limit=10`) or exit `bad url`
let parts = http.url_parse(resolved) or exit `parse failed`
let params = http.params(`/v1/orders/:id`, `/v1/orders/ord-42`)
let ws_accept = http.ws_accept_key(`dGhlIHNhbXBsZSBub25jZQ==`)
let ws_raw = http.ws_frame_encode(1, `ping`)
let ws_msg = http.ws_frame_decode(ws_raw) or exit `ws decode failed`

assert(parts.host == `api.example.test` && params.id == `ord-42`, `url and route params`)
assert(ws_accept == `s3pPLMBiTxaQ9kYGzzhZRbK+xOo=`, `RFC 6455 accept key`)
assert(ws_msg.payload == `ping`, `ws frame round-trip`)

let tp = rpc.new_traceparent(`4bf92f3577b34da6a3ce929d0e0e4736`, `00f067aa0ba902b7`) or exit `bad traceparent`
assert(rpc.validate_traceparent(tp), `valid W3C traceparent`)
let frame = rpc.encode_frame(7, `ledger.post`, tp, `deadbeef`) or exit `encode failed`
let decoded = rpc.decode_frame(frame) or exit `decode failed`
assert(decoded.req_id == 7 && decoded.method == `ledger.post`, `rpc frame round-trip`)
print(parts.path, decoded.method, tp)
```

## 4. Cryptography, Certificates, and Post-Quantum (`std/crypto`, `std/cert`, `std/pqc`)

### Authenticated Encryption, Ed25519, EdDSA JWT/JWKS, and PASETO v4 (`std/crypto`)

```prpl
use `std/crypto`

let key = crypto.random_hex(32) or exit `key failed`
let nonce = crypto.random_hex(12) or exit `nonce failed`
let sealed = crypto.aes256_gcm_encrypt(key, nonce, `settlement=420`, `hdr`) or exit `encrypt failed`
let opened = crypto.aes256_gcm_decrypt(key, nonce, sealed, `hdr`) or exit `decrypt failed`
assert(opened == `settlement=420`, `AES-256-GCM round-trip`)

let kp = crypto.ed25519_keygen() or exit `keygen failed`
let jwt = crypto.jwt_eddsa_sign(`\{"sub":"ada","role":"admin"}`, kp.private_hex) or exit `jwt sign failed`
let jwks = crypto.jwks_export_ed25519(`k1`, kp.public_hex) or exit `jwks failed`
let claims = crypto.jwks_verify_jwt(jwks, `k1`, jwt) or exit `jwks verify failed`
assert(claims.contains(`ada`), `EdDSA JWT verified via JWKS`)

let paseto = crypto.paseto_v4_public_sign(kp.private_hex, `hello-paseto`, `v1`) or exit `paseto sign failed`
let verified = crypto.paseto_v4_public_verify(kp.public_hex, paseto) or exit `paseto verify failed`
assert(verified.message == `hello-paseto`, `PASETO v4 public verified`)
print(`crypto ok:`, verified.message)
```

### X.509 CA, CSR Signing, and Chain Verification (`std/cert`)

```prpl
use `std/cert`

let ca = cert.generate_self_signed(`PRPL Test CA`, [`ca.internal`], 365) or exit `ca failed`
let csr = cert.create_csr(`api.internal`, [`api.internal`]) or exit `csr failed`
let leaf_pem = cert.sign_csr(csr.csr_pem, ca.cert_pem, ca.key_pem, 90) or exit `sign csr failed`

let host_ok = cert.verify_hostname(leaf_pem, `api.internal`) or exit `hostname check failed`
let fp = cert.fingerprint_sha256(leaf_pem) or exit `fingerprint failed`
assert(host_ok && fp.len == 64, `X.509 hostname and SHA-256 fingerprint`)
print(`cert fp:`, fp[..16])
```

### NIST Post-Quantum Cryptography (`std/pqc`)

PRPL implements FIPS 203 (ML-KEM-768), FIPS 204 (ML-DSA-65), and FIPS 205 (SLH-DSA) directly in `std/pqc`.

```prpl
use `std/pqc`

let seed32 = `000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f`
let seed32_b = `1f1e1d1c1b1a191817161514131211100f0e0d0c0b0a09080706050403020100`
let msg32 = `a0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebf`

let kem = pqc.mlkem768_keygen(seed32, seed32_b) or exit `mlkem keygen failed`
let enc = pqc.mlkem768_encaps(kem.ek, msg32) or exit `mlkem encaps failed`
let shared = pqc.mlkem768_decaps(kem.dk, enc.ct) or exit `mlkem decaps failed`
assert(shared == enc.ss, `FIPS 203 ML-KEM-768 shared secret`)

let dsa = pqc.mldsa65_keygen(seed32) or exit `mldsa keygen failed`
let dsa_sig = pqc.mldsa65_sign(dsa.sk, `release-v1`) or exit `mldsa sign failed`
let dsa_ok = pqc.mldsa65_verify(dsa.pk, `release-v1`, dsa_sig) or exit `mldsa verify failed`
assert(dsa_ok, `FIPS 204 ML-DSA-65 signature`)

let seed16 = `000102030405060708090a0b0c0d0e0f`
let slh = pqc.slh_dsa_keygen(seed16, seed16, seed16) or exit `slh keygen failed`
let slh_sig = pqc.slh_dsa_sign(slh.sk, `firmware-hash`) or exit `slh sign failed`
let slh_ok = pqc.slh_dsa_verify(slh.pk, `firmware-hash`, slh_sig) or exit `slh verify failed`
assert(slh_ok, `FIPS 205 SLH-DSA signature`)
print(`pqc ok: mlkem+mldsa+slh`)
```

## 5. Hypergraph and Algorithms (`std/graph`, `std/sort`, `std/search`, `std/stats`, `std/math`)

Track build or service impact with `std/graph`.
Combine radix sort, `topk`, cache-friendly Eytzinger search, and `std/stats` regression without mutation.

```prpl
use `std/graph`
use `std/math`
use `std/search`
use `std/sort`
use `std/stats`

let g0 = graph.new()
let g1 = graph.add_edge(g0, [`core`, `auth`, `api`], 1)
let g2 = graph.add_edge(g1, [`api`, `web`], 1)
let impacted = graph.affected(g2, [`core`])
assert(impacted.len >= 3, `hypergraph impact analysis`)

let raw = [42, 7, 19, 99, 3, 15]
let sorted = sort.radix(raw)
let top2 = sort.topk(raw, 2)
let eytz = search.eytzinger_build(sorted)
let pos = search.eytzinger(eytz, 19)
assert(sort.is_sorted(sorted) && top2 == [99, 42] && pos >= 0, `sort and eytzinger`)

let xs = [1.0, 2.0, 3.0, 4.0]
let ys = [2.0, 4.0, 6.0, 8.0]
let reg = stats.linregress(xs, ys)
let clamped = math.clamp(reg.slope, 0.0, 10.0)
assert(stats.mean(ys) == 5.0 && clamped == 2.0, `stats and math`)
print(`impacted={impacted.len}, top2={top2}, slope={clamped}`)
```

## 6. Hardware, Embedded, and Wire Protocols

PRPL ships deterministic wire codecs for embedded buses and network protocols.
All ten modules below work without host hardware drivers so you can test firmware frames in CI.

```prpl
use `std/ble`
use `std/coap`
use `std/grpc`
use `std/hid`
use `std/mqtt`
use `std/quic`
use `std/ram`
use `std/sdio`
use `std/usb`
use `std/wifi`

let hid_pkt = hid.encode_report(1, `010203`) or exit `hid failed`
let hid_dec = hid.decode_report(hid_pkt) or exit `hid decode failed`
let usb_pkt = usb.encode_setup(128, 6, 256, 0, 18) or exit `usb failed`
let usb_dec = usb.decode_setup(usb_pkt) or exit `usb decode failed`
let sd_cmd = sdio.encode_cmd(17, 0) or exit `sdio failed`
let pool = ram.pool_layout(64, 16, 16) or exit `ram failed`

let adv = ble.encode_adv(`PRPL-NODE`, `180f`, 6) or exit `ble failed`
let pmk = wifi.wpa2_pmk_hex(`secretpass`, `lab-net`) or exit `wifi failed`
let mq = mqtt.encode_publish(`sensors/temp`, `22.5`, 0) or exit `mqtt failed`
let cp = coap.encode_packet(0, 1, 1001, `temp`, `22.5`) or exit `coap failed`
let qv = quic.encode_varint(15293) or exit `quic failed`
let gf = grpc.encode_frame(`0801`, false) or exit `grpc failed`

assert(hid_dec.report_id == 1 && usb_dec.b_request == 6, `HID and USB setup`)
assert(sd_cmd.len == 12 && pool.total_bytes >= 1024, `SDIO and RAM pool`)
assert(adv.len > 0 && pmk.len == 64 && wifi.validate_ssid(`lab-net`), `BLE and WiFi`)
assert(mq.len > 0 && cp.len > 0 && qv.len > 0 && gf.len > 0, `MQTT CoAP QUIC gRPC`)
print(`hardware codecs ok:`, pool.total_bytes, pmk[..12])
```

## 7. Design System UI (`std/ui`)

Load W3C Design Tokens Community Group (DTCG) JSON files, resolve token paths, emit CSS custom properties, and style terminal output.

```prpl
use `std/ui`

let raw = `\{"color":\{"accent":\{"$value":"#6d28d9","$type":"color"}}}`
let tokens = ui.tokens_load(raw) or exit `tokens load failed`
let accent = ui.tokens_resolve(tokens, `color.accent`)
let css = ui.tokens_css_vars(tokens)
let styled = ui.ansi_style(`PASS`, `green`)
let plain = ui.strip_ansi(styled)

assert(accent == `#6d28d9` && css.contains(`--color-accent`), `DTCG tokens to CSS`)
assert(plain == `PASS`, `ANSI style and strip`)
print(accent, plain)
```
