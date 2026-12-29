# `std/mqtt`

Deterministic MQTT v3.1.1 CONNECT and PUBLISH packet encoder and decoder.

## When to use

Use `std/mqtt` for broker telemetry framing on servers or embedded gateways.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `encode_publish` | `mqtt.encode_publish(topic: text, payload: text, qos: int): text or ValidationError` | Encode an MQTT 3.1.1 PUBLISH packet with remaining-length varint framing. |
| `decode_publish` | `mqtt.decode_publish(frame_hex: text): record or ValidationError` | Decode an MQTT 3.1.1 PUBLISH packet into { topic, payload, qos, packet_id }. |
| `encode_connect` | `mqtt.encode_connect(client_id: text, keep_alive: int): text or ValidationError` | Encode an MQTT 3.1.1 CONNECT packet with CleanSession flag and keep-alive seconds. |

## Errors, faults, and complexity

- **Errors and faults:** Malformed packet hex or empty topics return `ValidationError`.
- **Complexity:** Encoding and decoding run in `O(n)` over payload bytes.

## Runnable example

```prpl
use `std/mqtt`
let pkt = mqtt.encode_publish(`sensors/temp`, `22.5`, 0) or exit `mqtt encode failed`
let dec = mqtt.decode_publish(pkt) or exit `mqtt decode failed`
assert(dec.topic == `sensors/temp` && dec.payload == `22.5`, `MQTT publish round-trips`)
print(dec.topic, dec.payload)
```

Back to [Standard Library Index](index.md).
