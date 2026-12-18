"""Exercise the actual lock command without making any network requests."""

from pathlib import Path
import subprocess
import tempfile

MANIFEST = """[package]
name = "client"
version = "1.0.0"
license = "MIT"
[dependencies]
helper = { version = "1.0.0", registry = "local" }
[registries]
local = "%s/packages"
[auth.local]
token_env = "PRPL_TEST_TOKEN"
"""


def verify_registry_transport(compiler):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        curl = root / "curl"
        curl.write_text("#!/bin/sh\n: > invoked\nexit 1\n")
        curl.chmod(0o700)
        token = "synthetic-registry-fixture"
        env = {"PATH": work, "PRPL_TEST_TOKEN": token}
        for address, permitted in (
            ("http://localhost.invalid", False),
            ("http://127.0.0.10", False),
            ("http://localhost:8000", True),
            ("https://registry.invalid", True),
        ):
            marker = root / "invoked"
            marker.unlink(missing_ok=True)
            (root / "pkg.toml").write_text(MANIFEST % address)
            result = subprocess.run([compiler, "lock"], cwd=root, env=env, timeout=10,
                                    capture_output=True, text=True)
            output = result.stdout + result.stderr
            assert result.returncode and token not in output
            assert marker.exists() == permitted, address
            assert ("E035" in output) != permitted, output
