"""Replay a complete and interrupted request against the packaged HTTP example."""

import http.client
import json
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from run import ROOT


def connect(port, proc):
    deadline = time.monotonic() + 10
    while proc.poll() is None and time.monotonic() < deadline:
        try:
            return socket.create_connection(("127.0.0.1", port), timeout=3)
        except ConnectionRefusedError:
            time.sleep(0.02)
    raise RuntimeError("The HTTP example failed to start")


def check_echo(port, body, status, expected):
    client = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
    try:
        client.request("POST", "/echo?v=1", body=body, headers={"Content-Type": "application/json"})
        response = client.getresponse()
        data = json.load(response)
        if status == 200:
            used = data.pop("mem_used", None)
            if type(used) is not int or not 0 <= used <= 1_048_576:
                raise ValueError(f"Invalid request memory usage: {used}")
        if response.status != status or data != expected:
            raise ValueError(f"Unexpected echo reply: {response.status} {data}")
    finally:
        client.close()


def verify(command):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    proc = subprocess.Popen([*command, f"127.0.0.1:{port}", "3"], cwd=ROOT)
    try:
        with connect(port, proc) as stream:
            stream.sendall(b"POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: 5\r\n\r\nhi")
            stream.shutdown(socket.SHUT_WR)
            reply = stream.recv(1024)
            if reply and not reply.startswith(b"HTTP/1.1 400 "):
                raise ValueError("The handler received an incomplete request")
        check_echo(port, "hello", 400, {"error": "invalid_json"})
        check_echo(port, '{"message":""}', 400, {"error": "invalid_payload"})
        expected = {"method": "POST", "path": "/echo", "query": "v=1", "message": "hello"}
        check_echo(port, '{"message":"hello"}', 200, expected)
        if proc.wait(timeout=5):
            raise ValueError("The server failed after its request limit")
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait()


def main():
    candidate = Path(sys.argv[1]).resolve()
    example = ROOT / "examples/http_api_service/main.prpl"
    with tempfile.TemporaryDirectory() as work:
        native = Path(work) / "http-api"
        subprocess.run([candidate, "build", "--level", "2", example, "-o", native], check=True)
        verify([native])
        verify([candidate, "run", "--vm", "--level", "2", example, "--"])
    print("Both HTTP engines rejected partial bodies and served a later complete request.")


if __name__ == "__main__":
    main()
