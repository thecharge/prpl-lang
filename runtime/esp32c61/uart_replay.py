"""Verify a captured UART run offline. No serial driver or board is needed here."""
import argparse
import json
from pathlib import Path
import struct

from board import MODULE, digest, require

# Literal wire bytes. Invalid periods, checksum failure and timeout must leave 256 ms intact.
EXCHANGES = (
    ("7e0100ff", "7e048100e80390"),
    ("7e03010001fb", "7e04810000017a"),
    ("7e03010000fc", "7e048101000179"),
    ("7e03010900f3", "7e048101000179"),
    ("7e030161eab1", "7e048101000179"),
    ("7e0301fffffe", "7e048101000179"),
    ("7e03010a0000", "7e048102000178"),
    ("7e0301", "7e048103000177"),
    ("7e0100ff", "7e04810000017a"),
    ("7e030160eab2", "7e04810060ea31"),
    ("7e03010a00f2", "7e0481000a0071"),
    ("7e0301e80311", "7e048100e80390"),
)


def identity(info, expected):
    run, ram = info["boot"], info["psram"]
    require(type(run) is int and 0 <= run < 2**32, "Invalid boot identifier")
    require(type(ram) is int and ram >= 0, "Invalid PSRAM size")
    banner = (f"PRPL_BOOT target=esp32c61 boot={run} elf={expected} psram={ram} "
              "period_ms=1000 sample=uptime_ms_low16")
    require(info["elf_sha256"] == expected and info["banner"] == banner, "Boot mismatch")
    return run


def payload(frame, kind, size):
    require(len(frame) == size + 3 and frame[:3] == bytes((126, size, kind)), "Bad frame")
    require(sum(frame[1:]) % 256 == 0, "Bad checksum")
    return frame[3:-1]


class Trace:
    def __init__(self, source):
        self.rows = iter(source)
        self.time = 0

    def read(self, kind):
        tag, stamp, data = self.row()
        require(kind == tag, f"Expected {kind}, got {tag}")
        require(type(stamp) is int and stamp > self.time, "Host time went backwards")
        self.time = stamp
        return bytes.fromhex(data)

    def row(self):
        line = next(self.rows, None)
        require(line is not None, "Truncated trace")
        return json.loads(line)

    def exchange(self, pair, run):
        request, response = pair
        require(self.read("command").hex() == request, "Unexpected command")
        while True:
            data = self.read("input")
            if data.hex() == response:
                return
            # A command can arrive while a scheduled measurement is in flight.
            if data[2:3] == b"\x82":
                unpack_pair(run, data, self.read("input"))
            else:
                raise ValueError("Unexpected response")


def unpack_pair(run, reading, health):
    boot, seq, low = struct.unpack("<IHH", payload(reading, 130, 9))
    other, nxt, now, ms, missed, heap, stack = struct.unpack("<IHIHIII", payload(health, 131, 25))
    require(boot == other == run, "Reset in trace")
    require(nxt == (seq + 1) % 65536 and low == now % 65536, "Mismatched health frame")
    require(10 <= ms <= 60000 and min(heap, stack) > 0, "Invalid health counters")
    return seq, now, ms, missed, heap, stack


def distribution(values):
    ordered = sorted(values)
    return {"min": ordered[0], "p50": ordered[(len(ordered) - 1) // 2],
            "p99": ordered[(len(ordered) * 99 - 1) // 100], "max": ordered[-1]}


def measurements(trace, run, count):
    arrival, device = [], []
    zeros = 0
    heap_low = stack_low = 2**32
    last = missed = None
    for _ in range(count):
        raw = trace.read("sample")
        arrival.append(trace.time)
        status = trace.read("health")
        zeros += raw.count(0) + status.count(0)
        seq, now, ms, skips, heap, stack = unpack_pair(run, raw, status)
        require(last is None or seq == (last + 1) % 65536, "Sequence gap or duplicate")
        require(ms == 10 and missed in (None, skips), "Changed period or missed deadline")
        require(heap <= heap_low and stack <= stack_low, "Inconsistent low water marks")
        heap_low, stack_low, last, missed = heap, stack, seq, skips
        device.append(now)
    intervals = [b - a for a, b in zip(arrival, arrival[1:])]
    ticks = [(b - a) % 2**32 for a, b in zip(device, device[1:])]
    # One period per sequence number. The first reading can itself be late by up to 9 ms.
    offsets = [(now - device[0]) % 2**32 - n * 10 for n, now in enumerate(device)]
    require(max(offsets) - min(offsets) < 10, "Clock disagrees with missed count")
    elapsed = arrival[-1] - arrival[0]
    stats = {"samples": count, "sequence_gaps": 0, "period_ms": 10, "stack_low": stack_low,
             "heap_low": heap_low, "missed_before_window": missed, "host_interval_min_ns": min(intervals),
             "host_interval_max_ns": max(intervals), "host_elapsed_ns": elapsed,
             "host_bytes_per_second": (count - 1) * 40 * 10**9 / elapsed}
    return stats, {"zero_octets": zeros, "frames": count * 2, "missed_in_window": 0,
                   "board_interval_ms": distribution(ticks), "host_interval_ns": distribution(intervals),
                   "host_abs_jitter_ns": distribution([abs(v - 10_000_000) for v in intervals]),
                   "host_minus_board_ns": elapsed - sum(ticks) * 1_000_000}


def verify(source, expected, count):
    require(2 <= count <= 360000, "Invalid sample count")
    trace = Trace(source)
    boot = trace.row()
    run = identity(boot, expected)
    for pair in EXCHANGES[:-1]:
        trace.exchange(pair, run)
    stats, timing = measurements(trace, run, count)
    trace.exchange(EXCHANGES[-1], run)
    require(trace.row() == stats, "Recorded summary differs from frames")
    require(next(trace.rows, None) is None, "Extra data after final summary")
    return {**boot, **stats, **timing, "baud": MODULE["baud"], "exchanges": len(EXCHANGES)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--receipt", type=Path, required=True)
    parser.add_argument("--receipt-sha256", required=True)
    parser.add_argument("--samples", type=int, required=True)
    parser.add_argument("trace", type=Path)
    args = parser.parse_args()
    require(digest(args.receipt) == args.receipt_sha256, "Receipt mismatch")
    expected = json.loads(args.receipt.read_text())["image"]["elf_sha256"]
    with args.trace.open() as stream:
        report = verify(stream, expected, args.samples)
    print(json.dumps({**report, "trace_sha256": digest(args.trace),
                      "receipt_sha256": args.receipt_sha256}, sort_keys=True))


if __name__ == "__main__":
    main()
