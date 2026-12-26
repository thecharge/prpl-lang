"""Independent output models for the fixed 360 benchmark inputs."""

from collections import deque
from dataclasses import dataclass, field
import json
from pathlib import Path

MASK = (1 << 64) - 1
INITIAL = 0x9E3779B97F4A7C15
SEED = 0x123456789ABCDEF0
MULT = 0xBF58476D1CE4E5B9


def advance(value: int) -> int:
    return (6364136223846793005 * value + 1442695040888963407) & MASK


def mix(value: int) -> int:
    value = ((value ^ (value >> 30)) * MULT) & MASK
    value = ((value ^ (value >> 27)) * 0x94D049BB133111EB) & MASK
    return value ^ (value >> 31)


def ingest(arg: str) -> str:
    count = matched = latency = peak = size = 0
    digest = 0x14650FB0739D0383
    with Path(arg).open(encoding="ascii") as stream:
        for count, line in enumerate(stream, 1):
            item = json.loads(line)
            if item["svc"] not in ("billing", "checkout") or item["lvl"] not in ("error", "warn"):
                continue
            if item["lat"] < 250:
                continue
            matched += 1
            latency += item["lat"]
            peak = max(peak, item["lat"])
            size += item["bytes"]
            digest ^= mix(item["ts"] ^ item["lat"] << 17 ^ item["bytes"] << 33)
    return (f"W1 total={count} matched={matched} sum_lat={latency} max_lat={peak} "
            f"sum_bytes={size} hash={digest:016x}")


@dataclass
class Sensor:
    samples: deque = field(default_factory=lambda: deque(maxlen=32))
    ema: int = 500 << 16
    tokens: int = 100
    last: int = 0
    state: int = 0
    cooldown: int = 0

    def update(self, ts: int, value: int) -> None:
        refill = (ts - self.last) // 20
        if refill:
            self.tokens = min(100, self.tokens + refill)
            self.last = ts
        self.samples.append(value)
        self.ema = (7 * self.ema + (value << 16)) // 8
        anomaly = value > sum(self.samples) // len(self.samples) + 350 and self.ema >> 16 > 520
        if self.state < 2:
            self.state = self.state + 1 if anomaly else 0
        elif self.state == 2:
            self.state, self.cooldown = 3, 4
        else:
            self.cooldown -= 1
            if not self.cooldown:
                self.state = 0


def signal(arg: str) -> str:
    sensors = [Sensor() for _ in range(16)]
    rng, digest = SEED, INITIAL
    alerts = suppressed = transitions = 0
    for i in range(int(arg)):
        rng = advance(rng)
        sid = (rng >> 32) % 16
        sensor = sensors[sid]
        previous = sensor.state
        sensor.update(2 * i, (rng >> 40) % 1000 + (900 if i % 256 < 12 else 0))
        transitions += sensor.state != previous
        if sensor.state == 2:
            if sensor.tokens >= 10:
                sensor.tokens -= 10
                alerts += 1
                digest ^= mix(i ^ (sid << 24) ^ (sensor.ema >> 16))
            else:
                suppressed += 1
    total = sum(s.ema >> 16 for s in sensors)
    return (f"W2 events={arg} alerts={alerts} suppressed={suppressed} transitions={transitions} "
            f"final_ema={total} checksum={digest:016x}")


def check_supply(balances: list[int], supply: int) -> None:
    if supply != sum(balances) or min(balances) < 0 or max(balances) > 10**12:
        raise ValueError("invalid supply")


def ledger(arg: str) -> str:
    rng, chain = 0xCAFEBABE12345678, 0x517CC1B727220A95
    balances = [10000] * 4096
    frozen = [False] * 4096
    supply, accepted = sum(balances), 0
    for i in range(int(arg)):
        rng = advance(rng)
        op, src = (rng >> 32) % 100, (rng >> 40) % 4096
        rng = advance(rng)
        dst, amount = (rng >> 32) % 4096, (rng >> 44) % 5000 + 1
        if i % 64 == 0:  # Every 64th request has an invalid nonce.
            continue
        if op < 70:
            if src == dst or frozen[src] or frozen[dst] or balances[src] < amount:
                continue
            balances[src] -= amount
            balances[dst] += amount
            token = src << 12 ^ dst << 24 ^ amount ^ balances[src]
        elif op < 82:
            if frozen[dst]:
                continue
            balances[dst] += amount
            supply += amount
            token = dst << 24 ^ amount ^ supply
        elif op < 92:
            if frozen[src] or balances[src] < amount:
                continue
            balances[src] -= amount
            supply -= amount
            token = src << 12 ^ amount ^ supply
        else:
            frozen[dst] = op < 96
            token = dst << 24 ^ (0xF1 if frozen[dst] else 0xF0)
        accepted += 1
        chain = mix(chain ^ i ^ token)
    check_supply(balances, supply)
    return (f"W3 txns={arg} accepted={accepted} rejected={int(arg) - accepted} "
            f"supply={supply} chain={chain:016x}")


def concurrent(_: str) -> str:
    writes = 0
    for worker in range(1, 9):
        rng = INITIAL ^ (worker * MULT)
        for _ in range(500000):
            rng = advance(rng)
            writes += (rng >> 32) % 5 == 0
    reads = 4000000 - writes
    return f"W4 threads=8 ops=4000000 reads={reads} writes={writes} hits={reads}"


def edge(arg: str) -> str:
    data = arg.encode()
    digest = 0xCBF29CE484222325
    for byte in data:
        digest = ((digest ^ byte) * 0x100000001B3) & MASK
    return json.dumps({"workload": "W5", "len": len(data), "fnv1a": f"{digest:016x}"}, separators=(",", ":"))


def radix(arg: str) -> str:
    rng, digest = SEED, INITIAL
    pixels = []
    for _ in range(int(arg)):
        rng = advance(rng)
        pixels.append(rng >> 32)
    pixels.sort()
    for pixel in pixels:
        digest = (digest * 31 + pixel) & MASK
    return (f"W6 pixels={arg} sorted=1 min={pixels[0]} mid={pixels[len(pixels) // 2]} "
            f"max={pixels[-1]} checksum={digest:016x}")


def cases(data: Path) -> dict[str, dict[str, str]]:
    """Each workload ends with the production timing input."""
    vectors = {
        "w1_ingest": (ingest, [str(data / name) for name in
                              ("edge.ndjson", "telemetry_test.ndjson", "telemetry_512mb.ndjson")]),
        "w2_signal": (signal, ["1", "100000", "2000000"]),
        "w3_ledger": (ledger, ["1", "100000", "1000000"]),
        "w4_concurrent": (concurrent, [""]),
        "w5_edge": (edge, ["a", "prpl-lang-bench-360-edge-payload"]),
        "w6_radix": (radix, ["1", "65535", "65536", "65537", "100000", "1000000"]),
    }
    return {name: {arg: model(arg) for arg in args} for name, (model, args) in vectors.items()}
