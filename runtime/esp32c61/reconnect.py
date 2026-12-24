"""Distinguish a logical reconnect from a reset caused by reopening the USB bridge."""
import argparse
import json
import time

from board import require
from capture import BANNER, connection, receive
from uart_replay import unpack_pair


def align(port, end, expected):
    # A bridge may reset the board when the OS opens the device, before pyserial sets RTS.
    prefix = b"\x7e\x09\x82"
    prior = bytearray()
    while time.monotonic() < end and len(prior) < 8192:
        prior.extend(port.read(1))
        if prior.endswith(prefix):
            banner = BANNER.search(prior)
            require(banner is not None or b"PRPL_BOOT " not in prior, "Bad reconnect banner")
            if banner:
                require(banner[2].decode() == expected, "Unexpected ELF after reset")
            return prefix + port.read(9), int(banner[1]) if banner else None
    raise ValueError("No uptime frame on reconnect")


def observe(port, run, expected):
    end = time.monotonic() + 6
    packet, banner = align(port, end, expected)
    stamp = time.monotonic_ns()
    status, _ = receive(port, end)
    boot = run if banner is None else banner
    seq, now, period, missed, _, _ = unpack_pair(boot, packet, status)
    require(period == 1000, "Sampling period was not restored")
    return {"seq": seq, "uptime_ms": now, "missed": missed, "boot": boot, "banner": banner,
            "time_ns": stamp, "sample": packet.hex(), "health": status.hex()}


def compare(first, resumed):
    require(first.get("boot") == resumed.get("boot"), "New boot during logical reconnect")
    elapsed = (resumed["uptime_ms"] - first["uptime_ms"]) % 2**32
    distance = (resumed["seq"] - first["seq"]) % 65536
    require(1 < distance < 5 and abs(elapsed - distance * 1000) < 1000, "Unexpected reconnect gap")
    require(resumed["missed"] == first["missed"], "Missed a board sample")
    return distance - 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", required=True)
    parser.add_argument("--boot", type=int, required=True)
    parser.add_argument("--elf", required=True)
    args = parser.parse_args()
    with connection(args.port, reset=False) as port:
        first = observe(port, args.boot, args.elf)
        time.sleep(1.25)  # Detach the reader for a complete period, keeping the bridge open.
        port.reset_input_buffer()
        resumed = observe(port, first["boot"], args.elf)
        gap = compare(first, resumed)
    with connection(args.port, reset=False) as port:
        reopened = observe(port, first["boot"], args.elf)
    print(json.dumps({"first": first, "resumed": resumed, "gap": gap, "reopened": reopened,
                      "reset_on_open": reopened["boot"] != resumed["boot"]}))


if __name__ == "__main__":
    main()
