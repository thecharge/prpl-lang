"""Build the locked vendored Z3 once and expose only a verified static archive."""

from collections.abc import Mapping
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib

from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal

PURPOSE = "vendored-z3"
RECIPE_INPUTS = (
    ".cargo/config.toml",
    "scripts/native_dependency.py",
    "scripts/build_release_cli.sh",
    "scripts/release_toolchain.sh",
)
NATIVE_MANIFEST_CRATES = frozenset(
    {
        "z3",
        "z3-sys",
        "z3-src",
        "rusqlite",
        "libsqlite3-sys",
        "native-tls",
        "openssl",
        "openssl-sys",
        "openssl-src",
    }
)
NATIVE_LOCK_CRATES = (
    "z3-sys",
    "z3-src",
    "libsqlite3-sys",
    "openssl-src",
    "openssl-sys",
)
TOOLCHAIN_BINARIES = ("cc", "c++", "ar", "cmake", "make")
LINKER_BINARIES = ("ld", "ld.lld", "lld", "mold")
BUILD_FLAG_ENV_KEYS = (
    "AR",
    "ARFLAGS",
    "CARGO_BUILD_TARGET",
    "CARGO_ENCODED_RUSTFLAGS",
    "CC",
    "CFLAGS",
    "CMAKE_FLAGS",
    "CMAKE_TOOLCHAIN_FILE",
    "CXX",
    "CXXFLAGS",
    "LD",
    "LDFLAGS",
    "RUSTFLAGS",
    "SYSROOT",
)


def scratch_parent():
    shm = Path("/dev/shm")
    if shm.is_dir() and os.access(shm, os.W_OK):
        return shm
    return None


def normalize_manifest(manifest: Mapping) -> dict:
    """Extract only build-relevant manifest sections, excluding release version and metadata."""
    workspace = manifest.get("workspace", {})
    package = workspace.get("package", {})
    deps = workspace.get("dependencies", {})
    profile = manifest.get("profile", {})
    native_deps = {name: spec for name, spec in deps.items() if name in NATIVE_MANIFEST_CRATES}
    return {
        "resolver": workspace.get("resolver"),
        "edition": package.get("edition"),
        "rust_version": package.get("rust-version"),
        "native_dependencies": native_deps,
        "profile_release": profile.get("release", {}),
        "features": manifest.get("features", {}),
        "patch": manifest.get("patch", {}),
    }


def _verify_registry_record(record: Mapping) -> Mapping:
    name = record.get("name", "<unknown>")
    if not record.get("checksum") or not record.get("source", "").startswith("registry+"):
        raise ValueError(f"Unverified native dependency {name}")
    return record


def locked_dependencies(tree, lock):
    """Include every resolved Z3 feature and checksum, excluding unrelated workspace crates."""
    selected = {}
    for line in tree.splitlines():
        name, version, *_ = line.split()
        (record,) = (p for p in lock["package"] if p["name"] == name and "v" + p["version"] == version)
        selected[line] = _verify_registry_record(record)
    if not any(k.startswith("z3-sys ") for k in selected):
        raise ValueError("Missing Z3 dependency")
    return selected


def locked_native_packages(lock: Mapping) -> dict:
    """Extract verified Cargo.lock entries and checksums for tracked native crates."""
    selected = {}
    for record in lock.get("package", ()):
        name = record.get("name")
        if name in NATIVE_LOCK_CRATES:
            key = f"{name} v{record['version']}"
            selected[key] = _verify_registry_record(record)
    if not any(k.startswith("z3-sys ") for k in selected):
        raise ValueError("Missing Z3 dependency")
    return selected


def _parse_host_triple(rustc_vv: str) -> str:
    for line in rustc_vv.splitlines():
        if line.startswith("host:"):
            return line.split(":", 1)[1].strip()
    raise ValueError("Missing host triple in rustc -vV output")


def _target_abi(triple: str) -> str:
    parts = triple.split("-")
    return parts[-1] if len(parts) >= 4 else "unknown"


def _resolve_tool(tool: str, search_path: str | None, required: bool) -> Path | None:
    found = shutil.which(tool, path=search_path)
    if found is None:
        if required:
            raise ValueError(f"Missing required build tool: {tool}")
        return None
    return Path(found).resolve()


def _probe_sysroot(cc_path: Path, env: Mapping[str, str]) -> dict:
    rustc_sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    cc_sysroot = env.get("SYSROOT") or subprocess.check_output([str(cc_path), "-print-sysroot"], text=True).strip()
    return {"rustc": rustc_sysroot, "cc": cc_sysroot}


def toolchain_identity(env: Mapping[str, str] | None = None) -> dict:
    """Capture target triple, ABI, compiler/linker/CMake binaries, sysroot, and build flags."""
    active_env = os.environ if env is None else env
    search_path = active_env.get("PATH")
    tools = {}
    cc_path = None
    for tool in TOOLCHAIN_BINARIES:
        resolved = _resolve_tool(tool, search_path, required=True)
        if tool == "cc":
            cc_path = resolved
        tools[tool] = digest(resolved)
    linkers = {}
    for linker in LINKER_BINARIES:
        resolved = _resolve_tool(linker, search_path, required=False)
        linkers[linker] = None if resolved is None else digest(resolved)
    cargo_vv = subprocess.check_output(["cargo", "-vV"], text=True)
    rustc_vv = subprocess.check_output(["rustc", "-vV"], text=True)
    host = _parse_host_triple(rustc_vv)
    target = active_env.get("CARGO_BUILD_TARGET") or host
    flags = {key: active_env[key] for key in BUILD_FLAG_ENV_KEYS if active_env.get(key)}
    return {
        "host": host,
        "target": target,
        "abi": _target_abi(target),
        "sysroot": _probe_sysroot(cc_path, active_env),
        "flags": flags,
        "tools": tools,
        "linkers": linkers,
        "cargo": cargo_vv,
        "rustc": rustc_vv,
    }


def _cargo_z3_tree(root: Path) -> str:
    return subprocess.check_output(
        [
            "cargo",
            "tree",
            "--locked",
            "--offline",
            "-p",
            "z3-sys",
            "--prefix",
            "none",
            "--format",
            "{p} {f}",
            "--no-dedupe",
        ],
        cwd=root,
        text=True,
    )


def recipe_inputs(
    root: Path | None = None,
    env: Mapping[str, str] | None = None,
    tree: str | None = None,
) -> dict:
    """Build the normalized native dependency recipe dictionary."""
    base = ROOT if root is None else Path(root)
    files = {name: digest(base / name) for name in RECIPE_INPUTS}
    manifest = tomllib.loads((base / "Cargo.toml").read_text(encoding="utf-8"))
    lock = tomllib.loads((base / "Cargo.lock").read_text(encoding="utf-8"))
    resolved_tree = _cargo_z3_tree(base) if tree is None else tree
    return {
        "files": files,
        "manifest": normalize_manifest(manifest),
        "locked_z3_tree": locked_dependencies(resolved_tree, lock),
        "locked_native": locked_native_packages(lock),
        "toolchain": toolchain_identity(env),
    }


def _existing_prpl_bin() -> str | None:
    env_bin = os.environ.get("PRPL_BIN", "").strip()
    if env_bin and Path(env_bin).is_file():
        return env_bin
    for rel in ("target/release/prpl", "target/debug/prpl"):
        cand = ROOT / rel
        if cand.is_file():
            return str(cand)
    return None


def _evidence_receipt_payload(inputs_digest: str, archive_digest: str) -> dict:
    return {
        "kind": PURPOSE,
        "evidence": "tested",
        "input_digest": inputs_digest,
        "verifier_digest": archive_digest,
        "policy_digest": PURPOSE,
        "compiler_digest": inputs_digest,
        "target_triple": "",
        "toolchain_digest": inputs_digest,
        "env_digest": inputs_digest,
    }


def _canonical_receipt_digest_v2(receipt: Mapping[str, str]) -> str:
    h = hashlib.sha256()
    h.update(b"receipt:v2:")
    for key in (
        "kind",
        "evidence",
        "input_digest",
        "verifier_digest",
        "policy_digest",
        "compiler_digest",
        "target_triple",
        "toolchain_digest",
        "env_digest",
    ):
        raw = str(receipt.get(key, "")).encode("utf-8")
        h.update(len(raw).to_bytes(8, "little"))
        h.update(raw)
    return h.hexdigest()


def _run_prpl_receipt(cli: str, args: list[str]) -> tuple[int, str, str]:
    with subprocess.Popen(
        [cli, "graph", "receipt", *args],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    ) as proc:
        out, err = proc.communicate()
        return proc.returncode, out.strip(), err


def compute_canonical_receipt_key(receipt: Mapping[str, str]) -> str:
    cli = _existing_prpl_bin()
    if cli:
        payload = json.dumps(dict(receipt), sort_keys=True, separators=(",", ":"))
        rc, out, _ = _run_prpl_receipt(cli, ["compute-key", payload])
        if rc == 0 and len(out) == 64:
            return out
    return _canonical_receipt_digest_v2(receipt)


def verify_canonical_receipt(receipt: Mapping[str, str], expected_digest: str) -> bool:
    if not isinstance(expected_digest, str) or len(expected_digest) != 64:
        return False
    cli = _existing_prpl_bin()
    if cli:
        doc = dict(receipt)
        doc["receipt_digest"] = expected_digest
        payload = json.dumps(doc, sort_keys=True, separators=(",", ":"))
        rc, _, err = _run_prpl_receipt(cli, ["verify", payload, expected_digest])
        if rc == 0:
            return True
        if "unknown graph subcommand" not in err.lower():
            return False
    return _canonical_receipt_digest_v2(receipt) == expected_digest


def identity(
    root: Path | None = None,
    env: Mapping[str, str] | None = None,
    tree: str | None = None,
) -> str:
    return fingerprint(recipe_inputs(root=root, env=env, tree=tree))


def verify(folder, expected_identity: str | None = None):
    receipt = load(folder / "result.json", PURPOSE)
    archive = folder / "libz3.a"
    if folder.is_symlink() or archive.stat().st_mode & 0o222:
        raise ValueError("Expected read-only vendored Z3")
    expected = identity() if expected_identity is None else expected_identity
    archive_digest = digest(archive)
    if (
        not isinstance(receipt, dict)
        or receipt.get("inputs") != expected
        or receipt.get("archive") != archive_digest
        or not set(receipt).issubset({"inputs", "archive", "receipt_digest"})
    ):
        raise ValueError("Changed vendored Z3 inputs or bytes")
    if "receipt_digest" in receipt:
        ev = _evidence_receipt_payload(expected, archive_digest)
        if not verify_canonical_receipt(ev, receipt["receipt_digest"]):
            raise ValueError("Invalid canonical EvidenceReceipt digest for vendored Z3")
    return folder


def prepare(folder):
    start = time.monotonic()
    folder.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="prpl-z3-", dir=scratch_parent()) as temp:
        build = Path(temp)
        subprocess.run(
            [
                "bash",
                "-ec",
                'ROOT=$PWD; source scripts/build_release_cli.sh; build_native_dependency "$1"',
                "prepare",
                str(build),
            ],
            cwd=ROOT,
            check=True,
        )
        (archive,) = (build / "release/build").glob("z3-sys-*/out/lib*/libz3.a")
        if folder.name != identity():
            raise ValueError("Native build inputs changed")
        folder.mkdir(exist_ok=True)
        if folder.is_symlink():
            raise ValueError("Unsafe dependency destination")
        with tempfile.TemporaryDirectory(dir=folder) as incoming:
            staged = Path(incoming) / "libz3.a"
            shutil.copyfile(archive, staged)
            if digest(staged) != digest(archive):
                raise ValueError("Native archive copy mismatch")
            staged.chmod(0o444)
            staged.replace(folder / "libz3.a")
        archive_digest = digest(folder / "libz3.a")
        receipt_digest = compute_canonical_receipt_key(
            _evidence_receipt_payload(folder.name, archive_digest)
        )
        seal(
            folder / "result.json",
            PURPOSE,
            {"inputs": folder.name, "archive": archive_digest, "receipt_digest": receipt_digest},
        )
    print(f"Prepared vendored Z3 in {time.monotonic() - start:.2f}s", file=sys.stderr)


def gc(cache_root: Path | None = None, keep: set[str] | None = None) -> list[Path]:
    """Explicitly prune non-retained native dependency cache directories."""
    base = (CACHE / PURPOSE) if cache_root is None else Path(cache_root)
    if not base.is_dir():
        return []
    retained = {identity()} if keep is None else set(keep)
    removed = []
    for entry in sorted(base.iterdir()):
        if entry.name not in retained and entry.is_dir() and not entry.is_symlink():
            shutil.rmtree(entry, ignore_errors=True)
            removed.append(entry)
    return removed


if __name__ == "__main__":
    current = identity()
    directory = CACHE / PURPOSE / current
    if sys.argv[1:] == ["prepare"]:
        prepare(directory)
        print(verify(directory, expected_identity=current))
    elif sys.argv[1:] == ["verify"]:
        print(verify(directory, expected_identity=current))
    elif sys.argv[1:] == ["gc"]:
        pruned = gc(CACHE / PURPOSE, keep={current})
        print(f"Pruned {len(pruned)} stale native dependency cache entries", file=sys.stderr)
    else:
        raise SystemExit("Expected prepare, verify, or gc")
