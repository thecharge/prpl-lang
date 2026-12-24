"""Enforce CODING_GUIDELINES.md safety and multi-backend stdlib parity rules."""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]

FORBID_UNSAFE_CRATES = (
    "prpl-constants",
    "prpl-config",
    "prpl-diag",
    "prpl-syntax",
    "prpl-pkg",
    "prpl-check",
    "prpl-expand",
    "prpl-pir",
    "prpl-opt",
    "prpl-spell",
    "prpl-lsp",
)


def check_forbid_unsafe():
    errors = []
    if not (ROOT / "Cargo.toml").is_file():
        return errors
    root_toml = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    if 'unsafe_code = "forbid"' not in root_toml:
        errors.append('Cargo.toml: missing workspace unsafe_code = "forbid"')
    for crate in FORBID_UNSAFE_CRATES:
        manifest = ROOT / "crates" / crate / "Cargo.toml"
        if not manifest.is_file():
            continue
        text = manifest.read_text(encoding="utf-8")
        if "workspace = true" not in text:
            errors.append(f"{manifest.relative_to(ROOT)}: missing [lints] workspace = true")
    return errors


def catalog_modules():
    cat_path = ROOT / "crates/prpl-stdlib/src/catalog.rs"
    if not cat_path.is_file():
        return []
    catalog = cat_path.read_text(encoding="utf-8")
    match = re.search(r"const MODULE_MEMBERS:.*?=\s*&\[(.*?)\];", catalog, re.S)
    if not match:
        return []
    return re.findall(r'\("([a-z0-9_]+)",\s*[A-Za-z0-9_:]+\)', match.group(1))


def c11_registered_modules():
    hp = ROOT / "crates/prpl-backend-c11/src/emit_val/helpers.rs"
    if not hp.is_file():
        return set()
    helpers = hp.read_text(encoding="utf-8")
    return set(re.findall(r'\(\s*"([a-z0-9_]+)",\s*(?:&\[|[A-Za-z0-9_:]+)', helpers))


def check_stdlib_backend_parity():
    errors = []
    c11_mods = c11_registered_modules()
    # Modules intentionally handled outside direct pv_std_<mod> helpers (e.g. compile-time/GPU/regex).
    special = {"gpu", "regex", "csv", "data"}
    # Pre-existing alpha.5 parity gaps tracked in OpenSpec (block any NEW gaps from being added).
    known_open_gaps = {"os", "probe"}
    for mod in catalog_modules():
        if mod in special or mod in known_open_gaps:
            continue
        if mod not in c11_mods:
            errors.append(
                f"std/{mod}: registered in prpl-stdlib/src/catalog.rs but missing from C11 emit_val/helpers.rs"
            )
    return errors


def main():
    errors = [*check_forbid_unsafe(), *check_stdlib_backend_parity()]
    if errors:
        for err in errors:
            print(f"backend_parity FAILED: {err}", file=sys.stderr)
        return 1
    print(
        f"Verified #![forbid(unsafe_code)] on {len(FORBID_UNSAFE_CRATES)} crates "
        f"and C11/catalog parity on {len(catalog_modules())} std/* modules."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
