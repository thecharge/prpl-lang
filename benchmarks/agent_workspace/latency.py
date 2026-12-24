"""Time the last key of each unique prompt while all peers stream tool updates."""
import argparse
import json
import math
import os
from pathlib import Path
import re
import select

from run import CLOCK, FIXTURE, digest, peers, read_until

BURST = Path(__file__).with_name("burst.py").resolve()


def rows(master):
    data = b""
    limit = CLOCK() + 2
    while CLOCK() < limit and select.select([master], [], [], max(0, limit - CLOCK()))[0]:
        data = data[-8192:] + os.read(master, 65536)
        if b"[end_turn]" in data:
            raise RuntimeError("stream ended during timing")
        matches = re.findall(rb"#(\d+) \[completed\]", data)
        if matches:
            return int(matches[-1])
    raise TimeoutError("no live tool update")


def probe(master, count):
    for _ in range(count):
        os.write(master, b"tools 100000 0.015\r\x06")
    before = []
    for i in range(count):
        read_until(master, f"REPLAY {i+1} of {count}".encode())
        before.append(rows(master))
        os.write(master, b"\x06")
    times = []
    for i in range(160):
        word = f"probe-{i:04d}".encode()
        os.write(master, b"\x01" + word)
        read_until(master, word)
        start = CLOCK()
        os.write(master, b"!")
        read_until(master, word + b"!")
        times.append((CLOCK() - start) * 1000)
    after = []
    for i in range(count):
        read_until(master, f"REPLAY {i+1} of {count}".encode())
        after.append(rows(master))
        os.write(master, b"\x06")
    assert all(0 < a < b < 100000 for a, b in zip(before, after))
    for i in range(count):
        read_until(master, f"REPLAY {i+1} of {count}".encode())
        read_until(master, b"Tool events 100000", seconds=45)
        if i == 0:
            os.write(master, b"\r")
            read_until(master, b"Received " + word + b"!")
        os.write(master, b"\x06")
    return dict(start_rows=before, end_rows=after, ms=times, p99_ms=sorted(times)[math.ceil(.99*len(times))-1])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("client", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--width", type=int, choices=[80, 160], required=True)
    parser.add_argument("--peers", type=int, choices=[1, 4], required=True)
    args = parser.parse_args()
    client = args.client.resolve()
    files = [client, client.with_name("libworkspace.so"), client.with_name("prpl-chat"),
             client.parent / "vt/lib/libghostty-vt.so.1", FIXTURE, BURST, Path(__file__),
             Path(__file__).with_name("run.py")]
    identity = {p.name: digest(p) for p in files}
    if args.output.exists():
        parser.error("Choose a new output file")
    with peers(client, args.width, True, BURST, args.peers) as (master, _):
        result = probe(master, args.peers)
    assert identity == {p.name: digest(p) for p in files}
    result.update(inputs=identity, width=args.width, peers=args.peers, events_per_peer=100000,
                  mode="fixture replay")
    with args.output.open("x") as output:
        json.dump(result, output, separators=(",", ":"))
        output.write("\n")
    print(args.width, args.peers, result["p99_ms"], result["start_rows"], result["end_rows"])


if __name__ == "__main__":
    main()
