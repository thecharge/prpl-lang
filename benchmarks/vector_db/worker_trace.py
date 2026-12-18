"""Attribute responses and memory mappings to individual native search workers."""

from collections import Counter
import contextlib
import http.client
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import time

from read_scaling import SEARCHES, prepare, search


def connections(port, stack):
    clients = []
    for _ in range(16):
        client = stack.enter_context(contextlib.closing(http.client.HTTPConnection(
            "127.0.0.1", port, timeout=30)))
        client.connect()
        clients.append(client)
        time.sleep(0.005)
    return clients


def events(trace, start, count):
    for _ in range(100):
        with trace.open() as stream:
            stream.seek(start)
            lines = stream.readlines()
        responses = Counter(line.split()[0] for line in lines if "sendmsg(" in line)
        if sum(responses.values()) == count:
            return responses, lines
        time.sleep(0.01)
    raise RuntimeError("Missing or unexpected HTTP replies in the syscall trace")


def exercise(trace, port, cases):
    with contextlib.ExitStack() as stack:
        clients = connections(port, stack)
        start = trace.stat().st_size
        for i, client in enumerate(clients):
            search(client, cases, i)
        replies, _ = events(trace, start, len(clients))
        distribution = sorted(replies.values())
        print("Staggered connections per worker:", distribution, flush=True)
        if distribution != [4, 4, 4, 4]:
            raise RuntimeError("Unbalanced connection admission")
        for i in range(len(cases)):
            search(clients[0], cases, i)
        start = trace.stat().st_size
        for i in range(SEARCHES):
            search(clients[0], cases, i)
        replies, lines = events(trace, start, SEARCHES)
        maps = Counter(line.split()[0] for line in lines if "mmap(" in line or "munmap(" in line)
        if len(replies) != 1 or sum(maps.values()) >= 50 or set(replies) & set(maps):
            raise RuntimeError("Unexpected mappings or worker change during persistent searches")
        print("Persistent search responses:", SEARCHES, "active worker mappings: 0",
              "all worker mappings:", sum(maps.values()), flush=True)


def qualify(trace, port):
    with contextlib.closing(http.client.HTTPConnection("127.0.0.1", port, timeout=90)) as client:
        for _ in range(500):
            try:
                client.connect()
                break
            except ConnectionRefusedError:
                time.sleep(0.01)
        else:
            raise TimeoutError("Traced server failed to start")
        cases = prepare(client)
    for _ in range(2):
        time.sleep(0.15)
        exercise(trace, port, cases)


def main(binary):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with tempfile.TemporaryDirectory() as folder:
        trace = Path(folder) / "workers.log"
        cmd = ["strace", "-o", str(trace), "-f", "-s", "0", "-e", "trace=sendmsg,mmap,munmap",
               binary, "--port", str(port)]
        with subprocess.Popen(cmd, start_new_session=True) as proc:
            try:
                qualify(trace, port)
            finally:
                with contextlib.suppress(ProcessLookupError):
                    os.killpg(proc.pid, signal.SIGTERM)


if __name__ == "__main__":
    main(sys.argv[1])
