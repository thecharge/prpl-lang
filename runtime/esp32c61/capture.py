"""Reset a confirmed C61 console and compare binary UART replies with its offline receipt."""
import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import re
import struct
import time

from board import MODULE, digest, require

BANNER = re.compile(rb"PRPL_BOOT target=esp32c61 boot=(\d+) elf=([0-9a-f]{64}) "
                    rb"psram=(\d+) period_ms=1000 sample=uptime_ms_low16\r\n")


def identify(port, expected):
    end = time.monotonic() + 10
    while time.monotonic() < end:
        line = port.read_until(b"\n", 256)
        match = BANNER.fullmatch(line)
        if match:
            require(match[2].decode() == expected, "Unexpected running ELF digest")
            return {"boot": int(match[1]), "elf_sha256": expected,
                    "psram": int(match[3]), "banner": line.decode().strip()}
    raise ValueError("No matching PRPL boot banner")


def command(*payload):
    data = bytes([len(payload), *payload])
    return b"\x7e" + data + bytes([-sum(data) % 256])


def receive(port, end):
    while time.monotonic() < end:
        sync = port.read(1)
        if not sync:
            continue
        require(sync == b"\x7e", "Unexpected byte between console frames")
        size = port.read(1)
        require(len(size) == 1 and size[0] in (4, 9, 25), "Unexpected frame length")
        tail = port.read(size[0] + 1)
        stamp = time.monotonic_ns()
        require(len(tail) == size[0] + 1, "Incomplete console frame")
        require((sum(tail) + size[0]) % 256 == 0, "Invalid console checksum")
        return sync + size + tail, stamp
    raise TimeoutError("No console frame")


def verify_reply(port, request, status, period, record):
    require(port.write(request) == len(request), "Short UART command write")
    end = time.monotonic() + 2
    while True:
        reply, stamp = receive(port, end)
        record("input", reply, stamp)
        if reply[2] == 129:
            require(reply == command(129, status, *period.to_bytes(2, "little")),
                    "Wrong command result or period")
            return
        require(reply[2] in (130, 131), "Unexpected reply")


def exercise(port, record):
    def exchange(data, status, period):
        record("command", data, time.monotonic_ns())
        verify_reply(port, data, status, period, record)

    exchange(command(0), 0, 1000)
    exchange(command(1, 0, 1), 0, 256)
    for value in (0, 9, 60001, 65535):
        exchange(command(1, *value.to_bytes(2, "little")), 1, 256)
    exchange(command(1, 10, 0)[:-1] + b"\x00", 2, 256)
    exchange(command(1, 10, 0)[:3], 3, 256)
    exchange(command(0), 0, 256)
    exchange(command(1, 96, 234), 0, 60000)
    exchange(command(1, 10, 0), 0, 10)


def sample(port, boot, count, record):
    previous = None
    stamps = []
    stack = heap = 2**32
    missed = None
    for _ in range(count):
        raw, stamp = receive(port, time.monotonic() + 2)
        record("sample", raw, stamp)
        require(raw[1:3] == b"\x09\x82", "Expected an uptime sample")
        run, seq, low = struct.unpack("<IHH", raw[3:-1])
        require(run == boot, "Console restarted")
        if previous is not None:
            require(seq == (previous + 1) % 65536, "Missing, duplicate or reordered sample")
        previous = seq
        raw, last = receive(port, time.monotonic() + 2)
        record("health", raw, last)
        require(raw[1:3] == b"\x19\x83", "Expected a health frame")
        identity, nxt, now, period, skipped, h, s = struct.unpack("<IHIHIII", raw[3:-1])
        require(identity == run and nxt == (seq + 1) % 65536, "Unexpected health sequence")
        require(now % 65536 == low and period == 10, "Sample and health disagree")
        require(h > 0 and s > 0 and (missed is None or skipped == missed),
                "No memory margin or missed deadlines during sample window")
        stack, heap, missed = min(stack, s), min(heap, h), skipped
        stamps.append(stamp)
    intervals = [b - a for a, b in zip(stamps, stamps[1:])]
    require(intervals and stamps[-1] > stamps[0], "Insufficient timing observations")
    return {"samples": count, "sequence_gaps": 0, "period_ms": 10, "stack_low": stack,
            "heap_low": heap, "missed_before_window": missed, "host_interval_min_ns": min(intervals),
            "host_interval_max_ns": max(intervals), "host_elapsed_ns": stamps[-1] - stamps[0],
            "host_bytes_per_second": (count - 1) * 40 * 10**9 / (stamps[-1] - stamps[0])}


@contextmanager
def connection(device, *, reset=True):
    import serial
    from esptool.reset import HardReset
    with serial.Serial(None, MODULE["baud"], timeout=0.25, write_timeout=1, exclusive=True) as port:
        port.dtr = False
        port.rts = False
        port.port = device
        port.open()
        port.reset_input_buffer()
        if reset:
            HardReset(port).reset()
        yield port


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reset-port", required=True)
    parser.add_argument("--receipt", type=Path, required=True)
    parser.add_argument("--receipt-sha256", required=True)
    parser.add_argument("--samples", type=int, default=6000)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    require(digest(args.receipt) == args.receipt_sha256, "Receipt does not match approval")
    require(2 <= args.samples <= 360000, "Select 2 through 360000 samples")
    expected = json.loads(args.receipt.read_text())["image"]["elf_sha256"]
    with args.out.open("x") as log, connection(args.reset_port) as port:
        def record(kind, data, stamp):
            log.write(json.dumps([kind, stamp, data.hex()]) + "\n")

        identity = identify(port, expected)
        log.write(json.dumps(identity) + "\n")
        log.flush()
        print(json.dumps(identity), flush=True)
        exercise(port, record)
        stats = sample(port, identity["boot"], args.samples, record)
        restore = command(1, 232, 3)
        record("command", restore, time.monotonic_ns())
        verify_reply(port, restore, 0, 1000, record)
        print(json.dumps(stats))
        log.write(json.dumps(stats) + "\n")


if __name__ == "__main__":
    main()
