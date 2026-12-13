"""Exercise local package publication against the actual candidate, outside Git."""

from concurrent.futures import ThreadPoolExecutor
import hashlib
import hmac
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile

PRPL = Path(os.environ.get("PRPL_BIN", "target/release/prpl")).resolve()


def main():
    with tempfile.TemporaryDirectory(prefix="prpl-publish-") as tmp:
        base = Path(tmp)
        pkg = base / "demo"
        pkg.mkdir()
        registry = base / "registry"
        release = registry / "demo" / "0.1.0"
        manifest = """[package]
name = "demo"
version = "0.1.0"
license = "MIT"
owner = "PRPL"
authors = [{ name = "Fixture" }]
description = "Local packaging test."
"""
        (pkg / "pkg.toml").write_text(manifest)
        src = pkg / "lib.prpl"
        src.write_text("export fn value(): int { return 7 }\n")
        for stray in [".env", "private.key", "hello", ".gitignore", "secrets.txt"]:
            (pkg / stray).write_text("private fixture")
        clean = {"PATH": os.environ["PATH"], "HOME": str(base)}
        key = os.urandom(32).hex()
        env = {**clean, "PRPL_SIGNING_KEY": key}
        cmd = [str(PRPL), "publish", "--require-signature", "--branch", "main", "--registry", str(registry)]

        def publish(environment):
            return subprocess.run(cmd, cwd=pkg, env=environment, capture_output=True, check=False)

        missing = publish(clean)
        assert missing.returncode and b"PRPL_SIGNING_KEY" in missing.stderr, missing
        assert not list(registry.rglob("artifact.tar.gz"))
        tools = base / "tools"
        tools.mkdir()
        tar = tools / "tar"
        tar.write_text('#!/bin/sh\nprintf partial > "$2"\nexit 1\n')
        tar.chmod(0o700)
        failed = publish({**env, "PATH": f"{tools}:{env['PATH']}"})
        assert failed.returncode and b"archiving failed" in failed.stderr, failed
        assert not release.exists() and not list(registry.rglob("artifact.tar.gz"))
        with ThreadPoolExecutor(2) as pool:
            outcomes = list(pool.map(publish, [env, env]))
        assert sum(r.returncode == 0 for r in outcomes) == 1, [r.stderr for r in outcomes]
        archive = release / "artifact.tar.gz"
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        with tarfile.open(archive) as bundle:
            assert sorted(m.name for m in bundle if m.isfile()) == ["./lib.prpl", "./pkg.toml"]
        sig = json.loads((release / "signature.json").read_text())
        assert digest == sig["archive_sha256"]
        assert hashlib.sha256((release / "sbom.cdx.json").read_bytes()).hexdigest() == sig["sbom_sha256"]
        payload = "prpl-release-v2\n" + "".join(
            f"{k}={sig[k]}\n" for k in ("archive_sha256", "name", "version", "tree_sha256", "api_sha256", "sbom_sha256")
        )
        assert hmac.new(key.encode(), payload.encode(), hashlib.sha256).hexdigest() == sig["signature"]
        src.write_text("export fn value(): int { return 8 }\n")
        assert publish(env).returncode
        assert hashlib.sha256(archive.read_bytes()).hexdigest() == digest
        (pkg / "pkg.toml").write_text(manifest.replace("0.1.0", "0.1.1"))
        assert publish(env).returncode == 0
        assert (release.parent / "0.1.1/artifact.tar.gz").is_file()
        print(f"Verified package filtering, signing, interruption, race and recovery. Archive SHA-256 {digest}")


if __name__ == "__main__":
    main()
