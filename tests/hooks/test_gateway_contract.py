"""Verify the live OpenAPI document, including a recompiled change to the typed handler."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

from jsonschema import Draft202012Validator
from openapi_spec_validator import validate

from test_gateway_lifecycle import ROOT, TRANSFER, address, connect, free_port, gateway_environment, response

CLI = Path(sys.argv.pop(1)).resolve()


def serve(root, native):
    port = free_port()
    command = [CLI, "run", "--vm", "server.prpl", "--"]
    if native:
        subprocess.run([CLI, "build", "server.prpl", "-o", "gateway"], cwd=root, check=True, timeout=120)
        command = [root/"gateway"]
    args = [address(port), address(1), address(2), "1"]
    with subprocess.Popen(command+args, cwd=root, env=gateway_environment(), stdout=subprocess.PIPE) as proc:
        try:
            with connect(port) as sock:
                sock.sendall(b"GET /openapi.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                status, doc = response(sock)
            if proc.wait(timeout=10) or status != 200:
                raise RuntimeError("Could not retrieve OpenAPI contract")
        finally:
            if proc.poll() is None:
                proc.kill()
    validate(doc)
    return doc


def request_schema(document):
    operation = document["paths"]["/v1/transfers"]["post"]
    return Draft202012Validator(operation["requestBody"]["content"]["application/json"]["schema"])


class Contract(unittest.TestCase):
    def test_handler_controls_schema(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            for name in ("server.prpl", "pkg.toml"):
                shutil.copyfile(ROOT/"examples/gateway"/name, root/name)
            original = serve(root, False)
            self.assertEqual(original, serve(root, True))
            schema = request_schema(original)
            for amount in [1, 1250, 1000000000]:
                self.assertTrue(schema.is_valid(TRANSFER | {"amount": amount}))
            for amount in [None, True, 1.5, "12", 0, 1000000001]:
                self.assertFalse(schema.is_valid(TRANSFER | {"amount": amount}))
            for name in TRANSFER:
                self.assertFalse(schema.is_valid({k: v for k, v in TRANSFER.items() if k != name}))
            source = root/"server.prpl"
            saved = source.read_text()
            source.write_text(saved.replace("amount: int(1, 1000000000)", "amount: int(1, 99)"))
            changed = request_schema(serve(root, False))
            self.assertTrue(changed.is_valid(TRANSFER | {"amount": 99}))
            self.assertFalse(changed.is_valid(TRANSFER | {"amount": 100}))
            source.write_text(saved)
            self.assertEqual(serve(root, False), original)


if __name__ == "__main__":
    unittest.main()
