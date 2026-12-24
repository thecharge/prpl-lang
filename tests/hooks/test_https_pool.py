"""Exercise HTTPS identity, live trust rotation and connection reuse on both PRPL providers."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import ssl
import subprocess
import sys
import tempfile
import threading
import unittest


PROGRAM = """use `std/http`

fn main(args: text[]) {
    let port = args.get(0) or exit `port`
    let control = args.get(1) or exit `control`
    let host = `https://localhost:{port}`
    print(is_err(http.get(`https://127.0.0.1:{port}/wrong-name`)))
    let a = http.get(`{host}/first`) or exit `trusted`
    let b = http.get(`{host}/rotate`) or exit `rotation`
    print(a.status, a.body, b.status, b.body)
    print(is_err(http.get(`{host}/wrong-authority`)))
    let restored = http.get(`http://127.0.0.1:{control}/restore`) or exit `restore`
    print(restored.status)
    let c = http.get(`{host}/new`) or exit `fresh`
    let d = http.get(`{host}/close`) or exit `close`
    let e = http.get(`{host}/after`) or exit `reopen`
    print(c.body, d.body, e.body)
    print(is_err(http.fetch(`{host}/stall`, { method: `POST`, body: `once`, timeout_ms: 150 })))
    let f = http.get(`{host}/recovered`) or exit `recovery`
    print(f.body)
}
"""


def certificates(root):
    def generate(*args):
        subprocess.run(["openssl", *args], cwd=root, capture_output=True, check=True, timeout=30)

    for name in ["local", "other"]:
        generate("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                 "-keyout", name + ".key", "-out", name + ".pem", "-subj", "/CN=" + name,
                 "-addext", "basicConstraints=critical,CA:TRUE")
    generate("req", "-newkey", "rsa:2048", "-nodes", "-keyout", "server.key",
             "-out", "server.csr", "-subj", "/CN=localhost")
    (root / "extensions").write_text("subjectAltName=DNS:localhost\n"
                                     "basicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n")
    generate("x509", "-req", "-in", "server.csr", "-CA", "local.pem", "-CAkey", "local.key",
             "-CAcreateserial", "-out", "server.pem", "-days", "1", "-extfile", "extensions")


def select(root, name):
    temp = root / "new.pem"
    temp.write_bytes((root / (name + ".pem")).read_bytes())
    temp.replace(root / "trust.pem")


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def setup(self):
        super().setup()
        self.server.serial += 1
        self.serial = self.server.serial

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        self.server.requests.append((self.serial, self.path, body))
        if self.server.recovered.wait(1.5):
            return
        self.send_response(204)
        self.end_headers()

    def do_GET(self):
        self.server.requests.append((self.serial, self.path))
        if self.path == "/recovered":
            self.server.recovered.set()
        if self.path == "/rotate":
            select(self.server.root, "other")
        if self.path == "/restore":
            select(self.server.root, "local")
        body = self.path[1:].encode()
        self.send_response(200)
        if self.path == "/close":
            self.send_header("Connection", "close")
            self.close_connection = True
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


@contextmanager
def serve(root, secure):
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.root = root
        server.serial = 0
        server.requests = []
        server.recovered = threading.Event()
        if secure:
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            context.load_cert_chain(root / "server.pem", root / "server.key")
            server.socket = context.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever, args=(.02,))
        thread.start()
        try:
            yield server
        finally:
            server.shutdown()
            thread.join()


def clients(cli, root):
    yield "vm", [cli, "run", "--vm", "main.prpl", "--"]
    yield "native", [cli, "run", "main.prpl", "--"]
    if sys.platform.startswith("linux"):
        subprocess.run([cli, "build", "--emit-c", "main.prpl", "-o", "main.c"],
                       check=True, cwd=root, timeout=60)
        subprocess.run(["gcc", "-std=c11", "-O1", "-g", "-fsanitize=address,undefined",
                        "-fno-sanitize-recover=all", "-no-pie", "main.c", "-pthread", "-lm",
                        "-o", "client"], check=True, cwd=root, timeout=180)
        yield "libssl", [str(root / "client")]


class Trust(unittest.TestCase):
    def test_rotation(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            certificates(root)
            (root / "main.prpl").write_text(PROGRAM)
            (root / "pkg.toml").write_text('[package]\nname="secure"\nversion="1.0.0"\nlevel=2\n'
                                           '[capabilities]\nnet=true\n')
            for backend, command in clients(self.cli, root):
                with self.subTest(backend=backend), serve(root, True) as tls, serve(root, False) as control:
                    select(root, "local")
                    env = dict(os.environ, PRPL_HTTP_CA_FILE=str(root / "trust.pem"))
                    if backend == "libssl":
                        env["PATH"] = str(root)  # Cannot pass via the external OpenSSL helper.
                    run = subprocess.run([*command, str(tls.server_port), str(control.server_port)],
                                         text=True, capture_output=True, timeout=90, cwd=root, env=env)
                    self.assertEqual(run.returncode, 0, (run.stderr, run.stdout, tls.requests))
                    self.assertEqual(run.stdout.splitlines(),
                                     ["true", "200 first 200 rotate", "true", "200", "new close after",
                                      "true", "recovered"])
                    self.assertEqual(tls.requests, [(1, "/first"), (1, "/rotate"), (2, "/new"),
                                                    (2, "/close"), (3, "/after"), (3, "/stall", b"once"),
                                                    (4, "/recovered")])
                    self.assertEqual(control.requests, [(1, "/restore")])


if __name__ == "__main__":
    Trust.cli = str(Path(sys.argv.pop(1)).resolve())
    unittest.main()
