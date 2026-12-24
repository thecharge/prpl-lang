"""Trace HTTP allocation requests and explicit copies in the compiled gateway and matrix receiver."""
from contextlib import contextmanager
from hashlib import sha256
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
from threading import Thread
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FIELDS = ("input raw charges bytes decode_charges decode_bytes projected reused frame_allocs "
          "frame_growth frame_capacity body_allocs copies copied same_buffer output decode_ns spare").split()


def insert(source, target, code):
    if source.count(target) != 1:
        raise ValueError(f"Expected one emitted site for {target}")
    return source.replace(target, target + "\n" + code)


def observe(source):
    entry = "static void prpl_charge_raw(size_t n) {"
    source = insert(source, entry, "observed.charges++; observed.bytes += n;")
    source = source.replace(entry, '#include "body_trace.h"\n' + entry)
    source = insert(source, "g_prpl_tree_cache_len++;",
                    "if (observed.sent) last_spare = (uintptr_t)pg;")
    source = insert(source, "prpl_tree_pg_t *pg = prpl_take_spare(cap);",
                    "if (pg && (uintptr_t)pg == last_spare) { observed.spare++; last_spare = 0; }")
    decode = "status = prpl_http_decode(fd, input, server->limits, &req);"
    source = insert(source, decode, """
        observed.decode_ns = pv_monotonic_now_ns() - observed.start;
        observed.decode_charges = observed.charges;
        observed.decode_bytes = observed.bytes;""")
    source = source.replace(decode, """
        observed = (body_cost){.input = input->body, .start = pv_monotonic_now_ns()};
        """ + decode)
    source = insert(source, "char *data = prpl_rt_alloc_raw(in->body + 1u);", "observed.raw += in->body;")
    source = insert(source, "v.as.rec->wire_type = NULL;", "observed.reused++;")
    source = insert(source, "pv_rec_set_mut(rec.as.rec, names[i], *field);", "observed.projected += field != NULL;")
    source = insert(source, "char *grown = realloc(*buf, next);",
                    "observed.frame_growth++; observed.frame_capacity = next;")
    source = insert(source, "char *buf = malloc(cap);\n    if (!buf)\n        return NULL;\n    prpl_frame_meta m = {.content_len = -1, .head_only = head_only};",
                    "observed.frame_allocs++; observed.frame_capacity = cap;")
    source = insert(source, "memcpy(copy, body_start, body_len);",
                    "observed.copies++; observed.copied += body_len;")
    source = insert(source, "memcpy(dst + out, src + pos, chunk);",
                    "observed.copies++; observed.copied += chunk;")
    for allocation in ("char *dst = prpl_rt_alloc(len + 1u);", "char *copy = prpl_rt_alloc(body_len + 1u);"):
        source = insert(source, allocation, "observed.body_allocs++;")
    source = insert(source, 'pv_rec_set_mut(resp.as.rec, "body", value);', "observed.response = body;")
    return insert(source, "out->tail->failed = !sent;",
                  "body_report(out->body, out->size);")


def build(cli, source, work, name):
    path = work / (name + ".c")
    subprocess.run([cli, "build", "--emit-c", source, "-o", path], check=True)
    print(name, "source", sha256(source.read_bytes()).hexdigest(), "C", sha256(path.read_bytes()).hexdigest())
    path.write_text(observe(path.read_text()))
    binary = work / name
    subprocess.run(["gcc", "-O2", "-std=c11", "-I", HERE, path, "-lm", "-pthread", "-o", binary], check=True)
    return binary


@contextmanager
def listener(binary, upstream=None):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    args = [str(port)]
    if upstream:
        endpoint = f"127.0.0.1:{upstream}"
        args = [f"127.0.0.1:{port}", endpoint, endpoint]
    env = {k: v for k, v in os.environ.items() if not k.startswith("GATEWAY_")}
    env["PRPL_OTEL_MODE"] = "off"
    env["PRPL_THREADS"] = "1"
    with subprocess.Popen([binary, *args], stderr=subprocess.PIPE, text=True, env=env) as proc:
        try:
            yield port, proc
        finally:
            proc.terminate()
            output = proc.communicate(timeout=10)[1]
            if proc.returncode:
                raise RuntimeError(f"Server failed {proc.returncode}: {output}")
            proc.observations = []
            for line in output.splitlines():
                if line.startswith("body "):
                    row = dict(zip(FIELDS, map(int, line.split()[1:]), strict=True))
                    proc.observations.append(row)
                    print(binary.name, json.dumps(row))


def exchange(port, path, body=None):
    client = HTTPConnection("127.0.0.1", port, timeout=10)
    try:
        for _ in range(500):
            try:
                client.connect()
                break
            except ConnectionRefusedError:
                time.sleep(0.01)
        client.request("GET" if body is None else "POST", path, body,
                       {"Connection": "close", "Content-Type": "application/json"})
        response = client.getresponse()
        data = response.read()
        if response.status != 200:
            raise RuntimeError((response.status, data[:150]))
        return data
    finally:
        client.close()


def payload(n):
    return (b"gateway!" * (n // 8 + 1))[:n]


class Origin(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def do_GET(self):
        size = int(self.path.split("/")[-1])
        body = payload(size)
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Connection", "close")
        if size == 8192:
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            for chunk in (body[:4096], body[4096:]):
                self.wfile.write(b"1000\r\n" + chunk + b"\r\n")
            self.wfile.write(b"0\r\n\r\n")
        else:
            self.send_header("Content-Length", str(size))
            self.end_headers()
            self.wfile.write(body)


def require(row, **expected):
    if not expected.items() <= row.items() or row["bytes"] < row["decode_bytes"] or row["decode_ns"] <= 0:
        raise ValueError((row, expected))


def gateway(cli, work):
    binary = build(cli, ROOT / "examples/gateway/server.prpl", work, "gateway")
    sizes = [64, 64, 65536, 8192, 1048576, 64, 64]
    with HTTPServer(("127.0.0.1", 0), Origin) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            with listener(binary, server.server_port) as (port, proc):
                for size in sizes:
                    if exchange(port, f"/items/{size}") != payload(size):
                        raise ValueError("Gateway response mismatch")
            for size, row in zip(sizes, proc.observations, strict=True):
                require(row, input=0, frame_allocs=1, body_allocs=1, output=size, copied=size,
                        copies=2 if size == 8192 else 1, same_buffer=1)
                if size != 8192 and row["frame_growth"] != int(size > 4096):
                    raise ValueError("Unexpected fixed-frame resize count")
            for index in (1, -1):
                require(proc.observations[index], spare=1, bytes=proc.observations[0]["bytes"])
        finally:
            server.shutdown()
            thread.join()


def matrix(cli, work):
    original = ROOT / "benchmarks/vector_db/ingest.prpl"
    source = original.read_text()
    dynamic = source.replace("let upload = request.body", "let raw = request.body\n    let upload = raw")
    raw = source.replace("stream_json: true", "stream_json: false")
    data = json.dumps({"batch": {"vectors": [[1.0, 0.5, 3.0, 4.0]] * 256}, "extra": "a" * 8000}).encode()
    for name, code in (("typed", source), ("dynamic", dynamic), ("raw", raw)):
        folder = work / (name + "_source")
        folder.mkdir()
        (folder / "pkg.toml").write_bytes(original.with_name("pkg.toml").read_bytes())
        path = folder / "ingest.prpl"
        path.write_text(code)
        binary = build(cli, path, work, name)
        with listener(binary) as (port, proc):
            for _ in range(3):
                result = json.loads(exchange(port, "/batch", data))
                if result != dict(rows=256, dimensions=4, checksum=1280):
                    raise ValueError(result)
        if len(proc.observations) != 3:
            raise ValueError("Missing request")
        for row in proc.observations:
            require(row, input=len(data), raw=len(data) if name == "raw" else 0,
                    reused=2 if name == "typed" else 0, projected={"dynamic": 2, "raw": 1, "typed": 0}[name])
            if name == "dynamic" and row["bytes"] > 160 * 1024:
                raise ValueError("Excessive storage for narrow dynamic rows")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        compiler = Path(sys.argv[1]).resolve()
        gateway(compiler, Path(directory))
        matrix(compiler, Path(directory))
