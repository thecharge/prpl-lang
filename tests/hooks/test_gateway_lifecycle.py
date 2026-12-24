"""Observe the gateway from a client and two independent HTTP services."""
from contextlib import closing, contextmanager
from concurrent.futures import ThreadPoolExecutor
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from zipfile import ZipFile

from test_http_admission import connect, free_port, response
from test_https_pool import certificates

ROOT = Path(__file__).resolve().parents[2]
TRANSFER = {"source": 17, "destination": 22, "amount": 1250}
ASSET = bytes(range(256)) * 259 + b"\x00\xff\r\n\x00"
DAILY = "/v1/reports/daily"
BLOCK = bytes(range(256)) * 64


def memory(pid):
    rows = Path(f"/proc/{pid}/status").read_text().splitlines()
    return {row.split(":")[0]: int(row.split()[1]) for row in rows if row.startswith(("VmHWM:", "VmRSS:"))}


def replace_route(path, body):
    tmp = path.with_suffix(".tmp")
    tmp.write_text(body)
    tmp.replace(path)


def post(port, document, key):
    headers = {"Content-Type": "application/json"}
    if key is not None:
        headers["Idempotency-Key"] = key
    with closing(http.client.HTTPConnection("127.0.0.1", port, timeout=6)) as conn:
        conn.request("POST", "/v1/transfers", document, headers)
        reply = conn.getresponse()
        return reply.status, reply.read()


class Backend(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        key = self.headers.get("Idempotency-Key")
        srv = self.server
        srv.paths.append((self.path, key, body))
        if not srv.writer:
            self.send_error(503)
            return
        status, committed = post(srv.writer, body, key)
        srv.receipts.append((status, committed))
        if srv.drop:
            self.close_connection = True
            return
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(committed)))
        self.end_headers()
        self.wfile.write(committed)

    def asset(self):
        body = b"" if self.path == "/assets/empty" else ASSET
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("X-Request-ID", "file-97")
        self.send_header("Cache-Control", "public, max-age=60")
        self.send_header("Set-Cookie", "fixture=ignored")
        self.send_header("X-Gateway-Upstream", "ignored")
        if self.path == "/assets/chunked":
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            for block in (body[:1], body[1:1020], body[1020:]):
                self.wfile.write(f"{len(block):x}\r\n".encode()+block+b"\r\n")
            self.wfile.write(b"0\r\n\r\n")
        else:
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    def report(self):
        srv = self.server
        if srv.label == "backup":
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Length", str(len(ASSET)))
            self.end_headers()
            self.wfile.write(ASSET)
            return
        count = srv.blocks
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", srv.length or str(len(BLOCK)*count))
        for key, value in srv.add_headers:
            self.send_header(key, value)
        if srv.duplicate_length:
            self.send_header("Content-Length", "0")
        self.end_headers()
        try:
            for n in range(count):
                self.wfile.write(BLOCK)
                srv.sent += 1
                if n == 1:
                    srv.entered.set()
                    if not srv.release.wait(8):
                        break
        except (BrokenPipeError, ConnectionResetError):
            srv.cancelled.set()
        finally:
            self.close_connection = True
            srv.finished.set()

    def do_GET(self):
        srv = self.server
        srv.paths.append(self.path)
        if self.path.startswith("/assets/"):
            return self.asset()
        if self.path == DAILY:
            return self.report()
        if srv.label == "primary" and self.path in ["/items/77", "/items/88"]:
            srv.entered.set()
            srv.release.wait(8)
        if self.path.startswith("/v1/priority/"):
            srv.selected.append(time.monotonic_ns())
        probe = self.path == "/health" or self.path.startswith("/v1/priority/")
        code = 503 if probe and not srv.ready.is_set() else 200
        data = json.dumps({"service": srv.label, "path": self.path}).encode()
        try:
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            self.close_connection = True


@contextmanager
def backend(label):
    with ThreadingHTTPServer(("127.0.0.1", 0), Backend) as server:
        server.label = label
        server.paths = []
        server.selected = []
        server.sent = 0
        server.blocks = 130
        server.duplicate_length = False
        server.add_headers = []
        server.length = None
        server.cancelled = threading.Event()
        server.finished = threading.Event()
        server.writer = None
        server.drop = False
        server.receipts = []
        server.ready = threading.Event()
        server.entered = threading.Event()
        server.release = threading.Event()
        thread = threading.Thread(target=server.serve_forever, args=(.02,))
        thread.start()
        try:
            yield server
        finally:
            server.release.set()
            server.shutdown()
            thread.join()


def address(port):
    return f"127.0.0.1:{port}"


def gateway_environment(**settings):
    env = {k: v for k, v in os.environ.items() if not k.startswith("GATEWAY_")}
    env.update(PRPL_THREADS="2", PRPL_OTEL_MODE="off")
    env.update(settings)
    return env


def tls_get(port, authority, host, path, headers):
    trust = ssl.create_default_context(cafile=str(authority.with_suffix(".pem")))
    for _ in range(150):
        with closing(http.client.HTTPSConnection(host, port, timeout=5, context=trust)) as client:
            try:
                client.connect()
            except ConnectionRefusedError:
                time.sleep(.02)
                continue
            client.request("GET", path, headers=headers)
            reply = client.getresponse()
            return reply.status, json.loads(reply.read())
    raise TimeoutError("TLS listener did not start")


class Lifecycle(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        work = Path(temp.name)
        cls.binary = work / "gateway"
        project = work / "source"
        with ZipFile(cls.archive) as archive:
            owner = ROOT / "examples/gateway"
            files = sorted(f.relative_to(owner).as_posix() for f in owner.rglob("*")
                           if f.suffix in {".md", ".prpl", ".toml"} or f.name in {"watch.py", "prpl_http_observer.h"})
            if sorted(archive.namelist()) != files:
                raise ValueError("Unexpected gateway archive members")
            for name in files:
                if archive.read(name) != (owner / name).read_bytes():
                    raise ValueError(f"Stale packaged gateway file {name}")
            archive.extractall(project)
        cls.service = work / "upstream"
        cls.project = project
        for src, binary in [("server.prpl", cls.binary), ("lookup/main.prpl", cls.service)]:
            subprocess.run([cls.cli, "build", src, "-o", binary],
                           check=True, timeout=120, cwd=project)

    @contextmanager
    def upstream(self, label, journal=None, reports=None):
        port = free_port()
        command = [self.service, str(port)]
        if journal:
            command.append(journal)
        if reports:
            if not journal:
                command.append("")
            command.append(reports)
        with subprocess.Popen(command, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, env=dict(os.environ, PRPL_THREADS="4")) as proc:
            try:
                with connect(port):
                    pass
                proc.server_port = port
                yield proc
            finally:
                proc.terminate()
                try:
                    output, err = proc.communicate(timeout=7)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
                    raise
                self.assertEqual(proc.returncode, 0, (label, output, err))

    @contextmanager
    def gateway(self, start=backend, **settings):
        with start("primary") as primary, start("backup") as backup:
            self.port = free_port()
            env = gateway_environment(**settings)
            command = [self.binary, address(self.port), address(primary.server_port), address(backup.server_port)]
            with subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                try:
                    with connect(self.port):
                        pass
                    yield proc, primary, backup
                finally:
                    if start is backend:
                        primary.release.set()
                        backup.release.set()
                    if proc.poll() is None:
                        proc.terminate()
                    try:
                        output, error = proc.communicate(timeout=7)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()
                        raise
                    self.assertEqual(proc.returncode, 0, (output, error))
                    self.assertRegex(output, rb"^gateway served [1-9][0-9]*\n$")
            with self.assertRaises(ConnectionRefusedError):
                socket.create_connection(("127.0.0.1", self.port), timeout=.5)

    def send(self, path):
        sock = connect(self.port)
        sock.sendall(f"GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n".encode())
        return sock

    def read(self, path):
        with self.send(path) as sock:
            return response(sock)

    def transfer(self, key=None, **changes):
        return post(self.port, json.dumps(TRANSFER | changes), key)

    def test_binary(self):
        with self.gateway() as (_, primary, backup):
            with closing(http.client.HTTPConnection(address(self.port), timeout=5)) as client:
                for kind in ("bytes", "chunked", "empty", "again"):
                    client.request("GET", "/assets/" + kind)
                    reply = client.getresponse()
                    self.assertEqual(reply.status, 200)
                    body = b"" if kind == "empty" else ASSET
                    self.assertEqual(reply.getheader("Content-Type"), "application/octet-stream")
                    self.assertEqual(reply.getheader("Content-Length"), str(len(body)))
                    self.assertEqual(reply.getheader("X-Request-ID"), "file-97")
                    self.assertEqual(reply.getheader("Cache-Control"), "public, max-age=60")
                    self.assertEqual(reply.getheader("X-Gateway-Upstream"), "primary")
                    self.assertIsNone(reply.getheader("Set-Cookie"))
                    self.assertIsNone(reply.getheader("Transfer-Encoding"))
                    self.assertEqual(reply.read(), body)
            self.assertEqual(len(primary.paths), 4)
            self.assertFalse(backup.paths)

    def test_cooldown(self):
        with self.gateway() as (_, primary, backup):
            backup.ready.set()
            path = "/v1/priority/19?q=08%2B1"

            def expect(label, attempts):
                with self.send(path) as sock:
                    reply = http.client.HTTPResponse(sock)
                    reply.begin()
                    self.assertEqual(reply.status, 200)
                    self.assertEqual(reply.getheader("X-Gateway-Upstream"), label)
                    self.assertEqual(reply.getheader("X-Gateway-Attempts"), str(attempts))
                    self.assertEqual(json.loads(reply.read()), {"service": label, "path": path})

            expect("backup", 2)
            primary.ready.set()
            expect("backup", 1)
            self.assertEqual(len(primary.paths), 1)
            self.assertEqual(len(backup.paths), 2)
            self.assertLess(primary.selected[0], backup.selected[0])
            self.assertLess(backup.selected[1] - primary.selected[0], 1_000_000_000)
            time.sleep(1.05)
            expect("primary", 1)
            self.assertGreaterEqual(primary.selected[1] - primary.selected[0], 1_000_000_000)
            print("priority selection times (ns)", primary.selected, backup.selected)

    def quota(self, token=None, tenant=None):
        headers = {}
        if token is not None:
            headers["Authorization"] = "Bearer " + token
        if tenant is not None:
            headers["X-Tenant"] = tenant
        with closing(http.client.HTTPConnection(address(self.port), timeout=5)) as client:
            client.request("GET", "/v1/quota", headers=headers)
            reply = client.getresponse()
            if reply.status == 429:
                self.assertEqual(reply.reason, "Too Many Requests")
                self.assertEqual(reply.getheader("Retry-After"), "1")
            return reply.status, json.loads(reply.read())

    def test_tenants(self):
        with self.gateway(GATEWAY_BLUE_TOKEN="blue-fixture", GATEWAY_GREEN_TOKEN="green-fixture") as (_, primary, backup):
            self.assertEqual(self.quota()[0], 401)
            self.assertEqual(self.quota("unknown")[0], 401)
            self.assertEqual(self.quota("blue-fixture", "green")[0], 403)
            with ThreadPoolExecutor(max_workers=8) as clients:
                results = list(clients.map(self.quota, ["blue-fixture"] * 12))
            self.assertEqual(sorted(d["remaining"] for status, d in results if status == 200), [0, 1, 2, 3])
            self.assertEqual(sum(status == 429 for status, _ in results), 8)
            self.assertTrue(all(d["tenant"] == "blue" for _, d in results))
            self.assertEqual(self.quota("green-fixture"), (200, {"tenant": "green", "remaining": 3}))
            self.assertEqual(self.quota("blue-fixture")[0], 429)
            time.sleep(1.05)
            self.assertEqual(self.quota("blue-fixture", "blue"), (200, {"tenant": "blue", "remaining": 3}))
            self.assertEqual(primary.paths + backup.paths, [])

    def test_ambiguous_identity(self):
        with self.gateway(GATEWAY_BLUE_TOKEN="shared", GATEWAY_GREEN_TOKEN="shared"):
            self.assertEqual(self.quota("shared")[0], 401)
            self.assertEqual(self.read("/health")[0], 200)

    def test_tls(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            certificates(root)
            dynamic = self.dynamic(root)
            for binary, missing in ((self.binary, None), (dynamic, "key"), (dynamic, "certificate")):
                env = gateway_environment(GATEWAY_TLS_CERT=str(root/"server.pem"), GATEWAY_TLS_KEY=str(root/"server.key"),
                                          GATEWAY_MAX_REQUESTS="1", PATH=str(Path(shutil.which("openssl")).parent))
                if missing:
                    env["GATEWAY_TLS_KEY" if missing == "key" else "GATEWAY_TLS_CERT"] = str(root/"missing")
                bad = subprocess.run([binary, address(free_port())], env=env, capture_output=True, timeout=5)
                self.assertNotEqual(bad.returncode, 0)
                self.assertIn(b"TLS listener failed", bad.stderr)
            self.tls_session(root, dynamic)

    def dynamic(self, root):
        source = root/"gateway.c"
        subprocess.run([self.cli, "build", "--emit-c", "server.prpl", "-o", source],
                       check=True, timeout=90, cwd=self.project)
        self.assertIn("#define PRPL_SANDBOX_ALLOW_EXEC 0", source.read_text())
        self.assertIn("#define PRPL_SANDBOX_ALLOW_FS_WRITE 0", source.read_text())
        subprocess.run(["gcc", "-O1", "-std=c11", source, "-lm", "-pthread", "-o", root/"gateway-gcc"],
                       check=True, timeout=120)
        return root/"gateway-gcc"

    def tls_session(self, root, binary):
        port = free_port()
        env = gateway_environment(GATEWAY_TLS_CERT=str(root/"server.pem"), GATEWAY_TLS_KEY=str(root/"server.key"),
                                  GATEWAY_BLUE_TOKEN="blue-fixture", GATEWAY_MAX_REQUESTS="5",
                                  PRPL_OTEL_MODE="stream", PATH=str(root))
        with subprocess.Popen([binary, address(port)], env=env, start_new_session=True,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            try:
                for host, ca in (("localhost", "other"), ("127.0.0.1", "local")):
                    with self.assertRaises(ssl.SSLCertVerificationError):
                        tls_get(port, root/ca, host, "/v1/quota", {})
                good = {"Authorization": "Bearer blue-fixture"}
                for path, headers, status in (
                    ("/v1/quota", {}, 401), ("/v1/quota", good | {"X-Tenant": "green"}, 403),
                    ("/v1/quota", good, 200), ("/v1/transfers", good, 404), ("/v1/quota", good, 200),
                ):
                    code, data = tls_get(port, root/"local", "localhost", path, headers)
                    self.assertEqual(code, status)
                    if code == 200:
                        self.assertEqual(data["tenant"], "blue")
                self.assertEqual(data["remaining"], 2)
                out, err = proc.communicate(timeout=10)
                self.assertEqual(proc.returncode, 0, err)
                self.assertEqual(out.strip(), b"gateway served 5")
                self.assertNotIn(b"blue-fixture", out+err)
            except TimeoutError:
                self.fail(f"TLS listener failed, exit={proc.poll()}, host={host}, trust={ca}")
            finally:
                if proc.poll() is None:
                    os.killpg(proc.pid, 9)

    def events(self, cursor=None, first_only=False):
        headers = {"Last-Event-ID": cursor} if cursor else {}
        with closing(http.client.HTTPConnection(address(self.port), timeout=5)) as client:
            client.request("GET", "/v1/events", headers=headers)
            reply = client.getresponse()
            with closing(reply):
                if reply.status != 200:
                    self.assertEqual(reply.status, 409)
                    self.assertEqual(json.loads(reply.read()), {"error": "event cursor unavailable"})
                    return None
                self.assertEqual(reply.getheader("Content-Type"), "text/event-stream")
                entries = []
                while line := reply.readline():
                    self.assertTrue(line.startswith(b"id: "))
                    event_id = line.decode().strip()[4:]
                    self.assertRegex(event_id, r"^[a-f0-9-]{36}$")
                    self.assertEqual(reply.readline(), b"event: selected\n")
                    data = reply.readline()
                    self.assertTrue(data.startswith(b"data: "))
                    entries.append((event_id, json.loads(data[6:])))
                    self.assertEqual(reply.readline(), b"\n")
                    if first_only:
                        self.assertGreater(reply.length, 0)
                        break
                return entries

    def test_event_resume(self):
        with self.gateway(self.upstream):
            self.assertEqual(self.events(), [])
            for n in range(3):
                self.assertEqual(self.read(f"/v1/priority/{n}")[0], 200)
            first, = self.events(first_only=True)
            self.assertEqual(self.read("/v1/priority/3")[0], 200)
            rest = self.events(first[0])
            self.assertEqual([first, *rest], self.events())
            self.assertEqual(len({entry[0] for entry in [first, *rest]}), 4)
            self.assertEqual([entry[1] for entry in [first, *rest]],
                             [dict(sequence=i, upstream="primary", attempts=1, status=200) for i in range(1, 5)])
            self.assertEqual(self.events(rest[-1][0]), [])
            self.assertIsNone(self.events("absent"))
            for n in range(4, 33):
                self.assertEqual(self.read(f"/v1/priority/{n}")[0], 200)
            self.assertIsNone(self.events(first[0]))
            self.assertEqual([event["sequence"] for _, event in self.events()], list(range(2, 34)))
            self.assertEqual([event["sequence"] for _, event in self.events(rest[-1][0])], list(range(5, 34)))

    def test_contract(self):
        with self.gateway(self.upstream):
            status, spec = self.read("/openapi.json")
            self.assertEqual((status, spec["openapi"]), (200, "3.1.0"))
            paths = spec["paths"]
            self.assertEqual(set(paths), {"/v1/transfers", "/v1/transactions/{int}", "/v1/priority/{int}", "/v1/reports/daily",
                                          "/assets/{wildcard}", "/items/{int}", "/v1/quota", "/v1/events",
                                          "/ready", "/health", "/openapi.json"})
            self.assertEqual(len({op["operationId"] for path in paths.values() for op in path.values()}), len(paths))
            self.check_transfer(paths["/v1/transfers"]["post"])
            self.check_documented_paths(paths)
            self.assertEqual(spec["components"]["securitySchemes"]["localToken"]["scheme"], "bearer")
            self.assertEqual(paths["/v1/quota"]["get"]["security"], [{"localToken": []}])
            self.assertEqual(paths["/v1/events"]["get"]["parameters"][0]["name"], "Last-Event-ID")
            self.assertEqual(paths["/assets/{wildcard}"]["get"]["parameters"][0]["name"], "wildcard")
            with self.send("/assets/swatch.bin") as sock:
                reply = http.client.HTTPResponse(sock)
                reply.begin()
                self.assertEqual(reply.read(), bytes.fromhex("00 ff 10 00"))
                self.assertEqual(reply.getheader("X-Request-ID"), "swatch")
                self.assertEqual(reply.getheader("Cache-Control"), "no-store")
                self.assertIn(reply.getheader("Content-Type"), paths["/assets/{wildcard}"]["get"]["responses"]["200"]["content"])

    def check_documented_paths(self, paths):
        for prefix in ("/items", "/v1/priority", "/v1/transactions"):
            get = paths[prefix + "/{int}"]["get"]
            self.assertEqual(get["parameters"][0]["schema"]["type"], "integer")
            self.assertEqual(set(get["responses"]), {"200", "400", "404", "503"})
            self.assertEqual(self.read(prefix + "/27?unit=EUR"), (200, {"path": prefix + "/27", "query": "unit=EUR"}))
            self.assertEqual(self.read(prefix + "/wrong")[0], 404)
        for path, codes in [("/health", [200]), ("/ready", [200, 503]),
                            ("/v1/quota", [200, 401, 403, 429]), ("/v1/events", [200, 409])]:
            self.assertTrue(set(map(str, codes)) <= set(paths[path]["get"]["responses"]))

    def check_transfer(self, operation):
        self.assertEqual(operation["parameters"][0]["name"], "Idempotency-Key")
        self.assertEqual(set(operation["responses"]), {"201", "400", "409", "502", "503"})
        schema = operation["requestBody"]["content"]["application/json"]["schema"]
        self.assertEqual(schema["title"], "Transfer")
        self.assertEqual(set(schema["required"]), set(TRANSFER))
        for name in TRANSFER:
            maximum = 1000000000 if name == "amount" else 1000000
            self.assertEqual(schema["properties"][name], dict(type="integer", minimum=1, maximum=maximum))

    @contextmanager
    def report(self, revision, state="current"):
        with self.send(DAILY) as sock:
            with closing(http.client.HTTPResponse(sock)) as reply:
                reply.begin()
                self.assertEqual(reply.status, 200)
                self.assertEqual(reply.getheader("X-Route-Revision"), str(revision))
                self.assertEqual(reply.getheader("X-Route-Reload"), state)
                self.assertEqual(reply.getheader("Content-Type"), "application/octet-stream")
                yield reply

    def test_switch_while_streaming(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work)/"route.json"
            replace_route(path, '{"revision":1,"backend":"primary"}')
            with self.gateway(GATEWAY_ROUTE_FILE=str(path)) as (_, primary, backup):
                primary.ready.set()
                backup.ready.set()
                with self.report(1) as first:
                    self.assertTrue(primary.entered.wait(2))
                    self.assertEqual(first.read(128), BLOCK[:128])
                    self.assertFalse(primary.finished.is_set())
                    replace_route(path, '{"revision":2,"backend":"backup"}')
                    with self.report(2) as second:
                        self.assertEqual(second.read(), ASSET)
                    for bad in ["{", "null", "[]", '{"revision":"3","backend":"primary"}',
                                '{"revision":3,"backend":"other"}', '{"revision":2,"backend":"primary"}',
                                '{"revision":1,"backend":"primary"}']:
                        replace_route(path, bad)
                        with self.report(2, "rejected") as current:
                            self.assertEqual(current.read(), ASSET)
                    self.assertEqual(self.read("/ready"), (200, {"status": "ready"}))
                    self.assertFalse(primary.finished.is_set())
                    primary.release.set()
                    self.assertEqual(first.read(), (BLOCK * primary.blocks)[128:])
                self.assertEqual(primary.paths.count(DAILY), 1)
                self.assertEqual(backup.paths.count(DAILY), 8)
                replace_route(path, '{"revision":3,"backend":"primary"}')
                with self.report(3) as final:
                    self.assertEqual(final.read(), BLOCK * primary.blocks)

    def test_cancel_report(self):
        with self.gateway() as (proc, primary, backup):
            self.assertEqual(self.read("/health")[0], 200)
            before = memory(proc.pid)
            primary.blocks = 16384
            primary.release.set()
            with self.report(1) as download:
                self.assertEqual(download.length, 256*1024*1024)
                self.assertEqual(download.read(len(BLOCK)*128), BLOCK*128)
                active = memory(proc.pid)
            self.assertTrue(primary.cancelled.wait(3))
            self.assertLess(primary.sent, primary.blocks)
            self.assertEqual(self.read("/health")[0], 200)
            self.assertEqual(backup.paths, [])
            after = memory(proc.pid)
            self.assertLess(after["VmHWM"] - before["VmHWM"], 8192)
            print("cancelled report, upstream bytes", primary.sent*len(BLOCK), "KiB", before, active, after)
            primary.blocks = 2
            primary.duplicate_length = True
            with self.send(DAILY) as sock:
                reply = http.client.HTTPResponse(sock)
                reply.begin()
                self.assertEqual(reply.status, 502)
                self.assertEqual(reply.read(), b"")
            primary.duplicate_length = False
            with self.report(1) as final:
                self.assertEqual(final.read(), BLOCK*2)

    def malformed_reports(self, primary):
        primary.blocks = 2
        primary.release.set()
        for header in [("Content-Type", "application/octet-stream"), ("Content-Encoding", "gzip"),
                       ("Content-Length", "0"), ("Transfer-Encoding", "chunked"),
                       ("Content-Length ", "0"), None]:
            primary.add_headers = [header] if header else []
            primary.length = None if header else f"+{2*len(BLOCK)}"
            with self.send(DAILY) as sock, closing(http.client.HTTPResponse(sock)) as reply:
                reply.begin()
                self.assertEqual(reply.status, 502, header)
                self.assertEqual(reply.read(), b"")
        primary.add_headers = []
        primary.length = str(len(BLOCK)*2 + 1)
        with self.report(1) as short:
            with self.assertRaises(http.client.IncompleteRead) as err:
                short.read()
            self.assertEqual(err.exception.partial, BLOCK * 2)
        primary.length = None
        with self.report(1) as recovered:
            self.assertEqual(recovered.read(), BLOCK * 2)

    def test_report_framing(self):
        with self.gateway() as (_, primary, backup):
            self.malformed_reports(primary)
            self.assertFalse(backup.paths)

    def test_vm_report(self):
        with backend("primary") as primary, backend("backup") as backup:
            self.port = free_port()
            path = self.project/"route.json"
            replace_route(path, '{"revision":1,"backend":"primary"}')
            command = [self.cli, "run", "--vm", "server.prpl", "--", address(self.port),
                       address(primary.server_port), address(backup.server_port), "12"]
            env = gateway_environment(GATEWAY_ROUTE_FILE=str(path))
            with subprocess.Popen(command, env=env, cwd=self.project, stdout=subprocess.PIPE) as proc:
                try:
                    self.malformed_reports(primary)
                    primary.cancelled.clear()
                    primary.blocks = 16384
                    before = memory(proc.pid)
                    with self.report(1) as download:
                        self.assertEqual(download.read(len(BLOCK)*128), BLOCK*128)
                    self.assertTrue(primary.cancelled.wait(3))
                    self.assertLess(memory(proc.pid)["VmHWM"] - before["VmHWM"], 8192)
                    replace_route(path, '{"revision":2,"backend":"backup"}')
                    with self.report(2) as new:
                        self.assertEqual(new.read(), ASSET)
                    replace_route(path, "null")
                    with self.report(2, "rejected") as current:
                        self.assertEqual(current.read(), ASSET)
                    self.assertEqual(self.read("/health")[0], 200)
                    self.assertEqual(proc.wait(timeout=5), 0)
                    self.assertEqual(backup.paths, [DAILY, DAILY])
                finally:
                    if proc.poll() is None:
                        proc.kill()

    def test_report_files(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root/"daily.bin").write_bytes(BLOCK*128)

            def serve(label):
                return self.upstream(label, reports=root)

            with self.gateway(serve):
                with self.report(1) as first:
                    self.assertEqual(first.read(), BLOCK*128)
                (root/"daily.bin").write_bytes(b"")
                with self.report(1) as empty:
                    self.assertEqual(empty.read(), b"")

    def test_bad_transfer_never_forwarded(self):
        with self.gateway() as (_, primary, backup):
            for value in [0, -1, 1000000001, 1.5, "12", None, True]:
                with self.subTest(amount=value):
                    self.assertEqual(self.transfer(amount=value)[0], 400)
            for key in ["", "../bad", "k" * 65]:
                with self.subTest(key=key):
                    self.assertEqual(self.transfer(key)[0], 400)
            self.assertEqual(self.transfer(destination=17)[0], 400)
            self.assertEqual(post(self.port, "{}", None)[0], 400)
            self.assertEqual(primary.paths + backup.paths, [])

    def test_lost_reply_and_restart(self):
        with self.gateway() as (_, primary, backup), tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            with self.upstream("writer", folder) as writer:
                primary.writer = writer.server_port
                primary.drop = True
                for key in [None, "batch-22"]:
                    status, payload = self.transfer(key)
                    self.assertEqual((status, json.loads(payload)), (502, {"status": "uncertain", "keyed": bool(key)}))
                self.assertEqual([x[1] for x in primary.paths], [None, "batch-22"])
                self.assertEqual([x[0] for x in primary.receipts], [201, 201], primary.receipts)
                self.assertEqual(backup.paths, [])
                snapshots = {p: p.read_bytes() for p in root.iterdir()}
                self.assertCountEqual(snapshots.values(), [x[1] for x in primary.receipts])
                self.assertEqual(len(snapshots), 2)
                for raw in snapshots.values():
                    entry = json.loads(raw)
                    self.assertEqual((entry["source"], entry["destination"]), (17, 22))
                    self.assertEqual((entry["debit"], entry["credit"]), (-1250, 1250))
            with self.upstream("restart", folder) as writer:
                primary.writer = writer.server_port
                primary.drop = False
                self.assertEqual(self.transfer("batch-22"), primary.receipts[1])
                self.assertEqual(self.transfer("batch-22", amount=1300)[0], 409)
                self.assertEqual(self.transfer("batch-22", source=9)[0], 409)
                self.assertEqual({p: p.read_bytes() for p in root.iterdir()}, snapshots)
                self.assertEqual(backup.paths, [])
                receipt = root / "key-batch-22.json"
                receipt.write_bytes(b"{}")
                self.assertEqual(self.transfer("batch-22")[0], 500)
                self.assertEqual(receipt.read_bytes(), b"{}")
                receipt.write_bytes(snapshots[receipt])
                self.assertEqual(self.transfer("batch-22"), primary.receipts[1])

    def test_concurrent_first_commit(self):
        with tempfile.TemporaryDirectory() as folder, self.upstream("writer", folder) as writer:
            def submit(_):
                return post(writer.server_port, json.dumps(TRANSFER), "parallel")

            with ThreadPoolExecutor(max_workers=8) as clients:
                results = list(clients.map(submit, range(16)))
            self.assertEqual(results[0][0], 201, results[0])
            self.assertEqual(results, [results[0]] * 16)
            self.assertEqual([p.read_bytes() for p in Path(folder).iterdir()], [results[0][1]])

    def test_packaged_services(self):
        with self.gateway(self.upstream) as (_, primary, backup):
            self.assertEqual(self.read("/ready"), (200, {"status": "ready"}))
            path = "/v1/transactions/27?unit=EUR"
            for name in ["backup", "primary"]:
                with self.send(path) as sock:
                    reply = http.client.HTTPResponse(sock)
                    reply.begin()
                    self.assertEqual(reply.status, 200)
                    self.assertEqual(reply.getheader("x-gateway-upstream"), name)
                    self.assertEqual(json.loads(reply.read()), {"path": "/v1/transactions/27", "query": "unit=EUR"})
                service = backup if name == "backup" else primary
                service.terminate()
                self.assertEqual(service.wait(timeout=3), 0)
            self.assertEqual(self.read("/ready"), (503, {"status": "unavailable"}))
            self.assertEqual(self.read("/health")[1]["status"], "ok")

    def test_notice_precedes_cutoff(self):
        with self.gateway() as (proc, primary, backup):
            self.assertEqual(self.read("/health")[1]["status"], "ok")
            self.assertEqual(self.read("/ready"), (503, {"status": "unavailable"}))
            backup.ready.set()
            self.assertEqual(self.read("/ready"), (200, {"status": "ready"}))
            backup.ready.clear()
            primary.ready.set()
            self.assertEqual(self.read("/ready"), (200, {"status": "ready"}))
            with self.send("/items/77") as client:
                self.assertTrue(primary.entered.wait(2))
                start = time.monotonic()
                proc.terminate()
                while time.monotonic() - start < 1:
                    if self.read("/ready") == (503, {"status": "draining"}):
                        break
                else:
                    self.fail("no draining notice")
                self.assertEqual(self.read("/health")[1]["status"], "ok")
                while time.monotonic() - start < 2:
                    try:
                        with socket.create_connection(("127.0.0.1", self.port), timeout=.2):
                            time.sleep(.02)
                    except ConnectionRefusedError:
                        break
                else:
                    self.fail("listener did not close")
                self.assertIsNone(proc.poll())
                primary.release.set()
                self.assertEqual(response(client), (200, {"service": "primary", "path": "/items/77"}))
                self.assertEqual(proc.wait(timeout=2), 0)
                self.assertEqual(primary.paths.count("/items/77"), 1)
                self.assertNotIn("/items/77", backup.paths)

    def test_timeout(self):
        with self.gateway() as (_, primary, backup):
            self.assertEqual(self.read("/items/87"), (200, {"service": "primary", "path": "/items/87"}))
            start = time.monotonic()
            self.assertEqual(self.read("/items/88"), (200, {"service": "backup", "path": "/items/88"}))
            elapsed = time.monotonic() - start
            self.assertGreaterEqual(elapsed, .7)
            self.assertLess(elapsed, 1.5)
            self.assertEqual(primary.paths, ["/items/87", "/items/88"])
            self.assertEqual(backup.paths, ["/items/88"])
            primary.release.set()
            self.assertEqual(self.read("/items/89"), (200, {"service": "primary", "path": "/items/89"}))


if __name__ == "__main__":
    Lifecycle.cli = str(Path(sys.argv.pop(1)).resolve())
    Lifecycle.archive = ROOT / "site/benchmarks/gateway.zip"
    if "--installed" in sys.argv:
        sys.argv.remove("--installed")
        Lifecycle.archive = Path(Lifecycle.cli).parents[1] / "share/prpl/examples/gateway.zip"
    unittest.main()
