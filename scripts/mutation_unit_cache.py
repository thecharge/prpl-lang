"""Per-package content-addressed incremental mutation receipt cache."""

from pathlib import Path
import shutil
import tempfile

from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal
from stage_cache import collect_inputs

PKG_PURPOSE = "rust-mutations-pkg"


def package_key(package, mutant_names, tools, policy_digest, extra_inputs=()):
    crate_dir = ROOT / "crates" / package
    paths = [str(crate_dir), "Cargo.toml", "Cargo.lock", *extra_inputs]
    manifest = {
        "package": package,
        "inputs": collect_inputs(paths),
        "mutants": sorted(mutant_names),
        "tools": tools,
        "policy": policy_digest,
    }
    return fingerprint(manifest)


def package_cache_dir(package, key):
    return CACHE / PKG_PURPOSE / package / key


def try_reuse_package(package, key, dest_folder):
    cache_dir = package_cache_dir(package, key)
    receipt = cache_dir / "verified.json"
    if not receipt.is_file():
        return None
    try:
        record = load(receipt, f"{PKG_PURPOSE}:{package}")
    except Exception:
        return None
    if record.get("key") != key or record.get("package") != package:
        return None
    src = cache_dir / "mutants.out"
    if not src.is_dir():
        return None
    dest = Path(dest_folder)
    if dest.exists():
        shutil.rmtree(dest)
    shutil.copytree(src, dest)
    return record


def store_package(package, key, src_folder, mutant_count):
    cache_dir = package_cache_dir(package, key)
    receipt = cache_dir / "verified.json"
    if receipt.is_file():
        return
    cache_dir.mkdir(parents=True, exist_ok=True)
    dest = cache_dir / "mutants.out"
    if dest.exists():
        shutil.rmtree(dest)
    shutil.copytree(src_folder, dest)
    with tempfile.TemporaryDirectory(dir=cache_dir) as staging:
        pending = Path(staging) / "pending.json"
        seal(
            pending,
            f"{PKG_PURPOSE}:{package}",
            {"package": package, "key": key, "count": int(mutant_count)},
        )
        pending.replace(receipt)
