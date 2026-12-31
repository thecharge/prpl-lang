"""Regression tests for native_dependency.py recipe identity and immutable caching."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import sys
import tempfile
import tomllib
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import native_dependency as nd  # noqa: E402
import release_receipts as rr  # noqa: E402

SAMPLE_TREE = "\n".join(
    [
        "z3-sys v0.14.4 vendored",
        "pkg-config v0.3.34 ",
        "z3-src v505.0.0 ",
        "cmake v0.1.58 ",
        "cc v1.16.0 ",
        "find-msvc-tools v0.1.18 ",
        "shlex v2.0.1 default,std",
    ]
)

CLEAN_ENV = {"PATH": os.environ.get("PATH", "")}


def _clone_recipe_workspace(dest: Path) -> Path:
    """Copy only the manifest, lockfile, and native build scripts into dest."""
    for rel in (*nd.RECIPE_INPUTS, "Cargo.toml", "Cargo.lock"):
        src = ROOT / rel
        dst = dest / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
    return dest


def _replace_checksum(lock_text: str, crate_name: str, new_checksum: str) -> str:
    """Replace the checksum of the named crate in a Cargo.lock string."""
    lines = lock_text.splitlines(keepends=True)
    in_pkg = False
    replaced = False
    for idx, line in enumerate(lines):
        if line.strip() == "[[package]]":
            in_pkg = False
        elif line.strip() == f'name = "{crate_name}"':
            in_pkg = True
        elif in_pkg and line.startswith('checksum = "'):
            lines[idx] = f'checksum = "{new_checksum}"\n'
            replaced = True
            break
    if not replaced:
        raise AssertionError(f"Checksum line not found for crate {crate_name}")
    return "".join(lines)


class NativeDependencyIdentityTest(unittest.TestCase):
    """Verify native dependency identity stability and fail-closed invalidation."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory(prefix="prpl-nd-test-")
        self.base = Path(self._tmp.name)
        self.workspace = _clone_recipe_workspace(self.base / "ws")
        self.baseline = nd.identity(root=self.workspace, env=CLEAN_ENV, tree=SAMPLE_TREE)

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def test_version_only_bump_and_metadata_edit_preserve_identity(self) -> None:
        cargo_toml = self.workspace / "Cargo.toml"
        cargo_lock = self.workspace / "Cargo.lock"
        original_toml = cargo_toml.read_text(encoding="utf-8")
        self.assertIn('version = "1.0.0-alpha.8.9"', original_toml)

        bumped_toml = original_toml.replace("1.0.0-alpha.8.9", "1.0.0-alpha.8.10")
        bumped_toml = bumped_toml.replace(
            'authors = ["Radoslav Sandov"]',
            'authors = ["Updated Author"]\ndescription = "Metadata-only change"\nreadme = "README.md"',
        )
        bumped_toml = bumped_toml.replace(
            'homepage = "https://sndv.xyz"',
            'homepage = "https://example.invalid/prpl"',
        )
        bumped_toml = bumped_toml.replace(
            'repository = "https://github.com/thecharge/prpl-lang"',
            'repository = "https://example.invalid/repo"',
        )
        cargo_toml.write_text(bumped_toml, encoding="utf-8")

        bumped_lock = cargo_lock.read_text(encoding="utf-8").replace(
            'version = "1.0.0-alpha.8.9"',
            'version = "1.0.0-alpha.8.10"',
        )
        cargo_lock.write_text(bumped_lock, encoding="utf-8")

        after_bump = nd.identity(root=self.workspace, env=CLEAN_ENV, tree=SAMPLE_TREE)
        self.assertEqual(self.baseline, after_bump)

    def test_lockfile_native_checksum_changes_invalidate_identity(self) -> None:
        lock_path = self.workspace / "Cargo.lock"
        original = lock_path.read_text(encoding="utf-8")
        for crate in ("z3-src", "z3-sys", "libsqlite3-sys", "openssl-src"):
            with self.subTest(crate=crate):
                mutated = _replace_checksum(original, crate, "0" * 64)
                lock_path.write_text(mutated, encoding="utf-8")
                changed = nd.identity(root=self.workspace, env=CLEAN_ENV, tree=SAMPLE_TREE)
                self.assertNotEqual(self.baseline, changed)
                lock_path.write_text(original, encoding="utf-8")

    def test_unverified_native_lock_entry_fails_closed(self) -> None:
        lock = tomllib.loads((self.workspace / "Cargo.lock").read_text(encoding="utf-8"))
        for pkg in lock["package"]:
            if pkg["name"] == "z3-src":
                pkg.pop("checksum", None)
                break
        with self.assertRaises(ValueError):
            nd.locked_native_packages(lock)

    def test_profile_release_and_native_dep_changes_invalidate_identity(self) -> None:
        cargo_toml = self.workspace / "Cargo.toml"
        original = cargo_toml.read_text(encoding="utf-8")

        profile_changed = original.replace("codegen-units = 4", "codegen-units = 1")
        cargo_toml.write_text(profile_changed, encoding="utf-8")
        self.assertNotEqual(
            self.baseline,
            nd.identity(root=self.workspace, env=CLEAN_ENV, tree=SAMPLE_TREE),
        )

        feature_changed = original.replace(
            'z3 = { version = "0.25", features = ["vendored"] }',
            'z3 = { version = "0.25", features = ["vendored", "gh-release"] }',
        )
        cargo_toml.write_text(feature_changed, encoding="utf-8")
        self.assertNotEqual(
            self.baseline,
            nd.identity(root=self.workspace, env=CLEAN_ENV, tree=SAMPLE_TREE),
        )

        resolver_changed = original.replace('resolver = "2"', 'resolver = "3"')
        cargo_toml.write_text(resolver_changed, encoding="utf-8")
        self.assertNotEqual(
            self.baseline,
            nd.identity(root=self.workspace, env=CLEAN_ENV, tree=SAMPLE_TREE),
        )

    def test_target_abi_sysroot_and_compiler_flags_invalidate_identity(self) -> None:
        variants = {
            "target_triple_and_abi": {**CLEAN_ENV, "CARGO_BUILD_TARGET": "aarch64-unknown-linux-musl"},
            "cflags": {**CLEAN_ENV, "CFLAGS": "-O3 -march=native"},
            "cxxflags": {**CLEAN_ENV, "CXXFLAGS": "-O3 -fno-exceptions"},
            "ldflags": {**CLEAN_ENV, "LDFLAGS": "-Wl,--as-needed"},
            "rustflags": {**CLEAN_ENV, "RUSTFLAGS": "-C target-cpu=native"},
            "cmake_flags": {**CLEAN_ENV, "CMAKE_FLAGS": "-DZ3_SINGLE_THREADED=ON"},
            "sysroot": {**CLEAN_ENV, "SYSROOT": "/opt/prpl-sysroot"},
        }
        for name, env in variants.items():
            with self.subTest(variant=name):
                changed = nd.identity(root=self.workspace, env=env, tree=SAMPLE_TREE)
                self.assertNotEqual(self.baseline, changed)


class NativeDependencyCacheImmutabilityTest(unittest.TestCase):
    """Verify prepare preserves sibling cache identities and gc prunes only on demand."""

    def test_prepare_preserves_sibling_identities_and_gc_prunes_explicitly(self) -> None:
        with tempfile.TemporaryDirectory(prefix="prpl-nd-cache-") as temp:
            cache_root = Path(temp) / nd.PURPOSE
            sibling_id = "a" * 64
            new_id = "b" * 64
            sibling_dir = cache_root / sibling_id
            sibling_dir.mkdir(parents=True)
            sibling_archive = sibling_dir / "libz3.a"
            sibling_archive.write_bytes(b"sibling-archive-bytes")
            sibling_archive.chmod(0o444)
            rr.seal(
                sibling_dir / "result.json",
                nd.PURPOSE,
                {"inputs": sibling_id, "archive": rr.digest(sibling_archive)},
            )

            target_dir = cache_root / new_id

            def fake_build(cmd, cwd, check):
                build_dir = Path(cmd[-1])
                out = build_dir / "release/build/z3-sys-deadbeef/out/lib"
                out.mkdir(parents=True, exist_ok=True)
                (out / "libz3.a").write_bytes(b"new-archive-bytes")

            with patch.object(nd.subprocess, "run", side_effect=fake_build), patch.object(
                nd, "identity", return_value=new_id
            ):
                nd.prepare(target_dir)

            self.assertEqual(nd.verify(target_dir, expected_identity=new_id), target_dir)
            self.assertEqual(nd.verify(sibling_dir, expected_identity=sibling_id), sibling_dir)
            self.assertEqual(sibling_archive.read_bytes(), b"sibling-archive-bytes")

            removed = nd.gc(cache_root=cache_root, keep={new_id})
            self.assertEqual(removed, [sibling_dir])
            self.assertFalse(sibling_dir.exists())
            self.assertEqual(nd.verify(target_dir, expected_identity=new_id), target_dir)


if __name__ == "__main__":
    unittest.main()
