"""Enforce CODING_GUIDELINES.md safety and multi-backend stdlib parity rules."""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
STDLIB_SRC = ROOT / "crates/prpl-stdlib/src"
STDLIB_META_SRC = ROOT / "crates/prpl-stdlib-meta/src"

FORBID_UNSAFE_CRATES = (
    "prpl-constants",
    "prpl-config",
    "prpl-diag",
    "prpl-syntax",
    "prpl-types",
    "prpl-stdlib-meta",
    "prpl-pkg",
    "prpl-check",
    "prpl-expand",
    "prpl-pir",
    "prpl-opt",
    "prpl-spell",
    "prpl-lsp",
)

# Methods expanded at compile time by prpl-expand before C11 emission.
COMPILE_TIME_METHODS = {
    ("http", "app"),
    ("http", "openapi"),
}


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


def _read_stdlib_file(mod_path: str) -> str:
    if not mod_path:
        return (STDLIB_META_SRC / "catalog.rs").read_text(encoding="utf-8")
    p1 = STDLIB_META_SRC / f"{mod_path}.rs"
    p2 = STDLIB_META_SRC / mod_path / "mod.rs"
    if p1.is_file():
        return p1.read_text(encoding="utf-8")
    if p2.is_file():
        return p2.read_text(encoding="utf-8")
    for sci in ("sci_a.rs", "sci_b.rs", "sci_c.rs"):
        text = (STDLIB_META_SRC / sci).read_text(encoding="utf-8")
        m = re.search(rf"pub mod {re.escape(mod_path)} \{{(.*?)\n\}}", text, re.S)
        if m:
            return m.group(1)
    p3 = STDLIB_SRC / f"{mod_path}.rs"
    p4 = STDLIB_SRC / mod_path / "mod.rs"
    if p3.is_file():
        return p3.read_text(encoding="utf-8")
    return p4.read_text(encoding="utf-8")


def _extract_macro_methods(text: str) -> list[str]:
    block = re.search(r"(?:methods|members)!\s*\{(.*?)\n[ \t]*\}", text, re.S)
    if block:
        return re.findall(r"\(\s*([A-Za-z0-9_]+)\s*,", block.group(1))
    sc = re.search(r"scalar_catalog!\s*\{(.*?)\n[ \t]*\}", text, re.S)
    if sc:
        names = []
        for name in re.findall(r"\(\s*([A-Za-z0-9_]+)\s*,", sc.group(1)):
            names.extend([name, f"{name}_f32"])
        return names
    return []


def catalog_module_methods() -> dict[str, list[str]]:
    cat_path = STDLIB_META_SRC / "catalog.rs"
    if not cat_path.is_file():
        return {}
    catalog = cat_path.read_text(encoding="utf-8")
    match = re.search(r"const MODULE_MEMBERS:.*?=\s*&\[(.*?)\];", catalog, re.S)
    if not match:
        return {}
    result: dict[str, list[str]] = {}
    for mod, ref in re.findall(r'\("([a-z0-9_]+)",\s*([A-Za-z0-9_:]+)\)', match.group(1)):
        if "::" not in ref:
            text, cname = catalog, ref
        else:
            parts = ref.replace("crate::", "").split("::")
            cname = parts[-1]
            text = _read_stdlib_file("/".join(parts[:-1]))
        cm = re.search(rf"const\s+{cname}\s*:\s*&\[StdMemberSpec\]\s*=\s*&\[(.*?)\];", text, re.S)
        if cm:
            entries = re.findall(r'std_m\(\s*"([^"]+)"\s*,\s*"([^"]+)"', cm.group(1))
            methods = [name for name, sig in entries if "(" in sig]
            if "stringify!" in cm.group(1):
                methods = _extract_macro_methods(text) + methods
            result[mod] = methods
        else:
            result[mod] = _extract_macro_methods(text)
    return result


def _resolve_const_str_slice(ref: str) -> set[str]:
    parts = ref.replace("prpl_stdlib_meta::", "").replace("prpl_stdlib::", "").split("::")
    cname = parts[-1]
    mod_path = "/".join(parts[:-1])
    if mod_path:
        text = _read_stdlib_file(mod_path)
    else:
        text = ""
        for root_dir in (STDLIB_META_SRC, STDLIB_SRC):
            for path in sorted(root_dir.rglob("*.rs")):
                candidate = path.read_text(encoding="utf-8")
                if f"const {cname}" in candidate:
                    text = candidate
                    break
            if text:
                break
    cm = re.search(rf"const\s+{cname}\s*:\s*&\[&str\]\s*=\s*&\[(.*?)\];", text, re.S)
    if cm:
        literals = set(re.findall(r'"([^"]+)"', cm.group(1)))
        if "stringify!" in cm.group(1):
            literals.discard("_f32")
            return literals | set(_extract_macro_methods(text))
        return literals
    if cname == "NAMES":
        return set(_extract_macro_methods(text))
    return set()


def c11_registered_methods() -> dict[str, set[str]]:
    hp = ROOT / "crates/prpl-backend-c11/src/emit_val/helpers.rs"
    if not hp.is_file():
        return {}
    helpers = hp.read_text(encoding="utf-8")
    km = re.search(
        r"const KNOWN_STD_METHODS:.*?=\s*&\[(.*?)\];\s*\n\npub\(super\) fn native_module_methods",
        helpers,
        re.S,
    )
    if not km:
        return {}
    c11_map: dict[str, set[str]] = {}
    for mod, rhs in re.findall(
        r'\(\s*"([a-z0-9_]+)",\s*(&\[.*?\]|[A-Za-z0-9_:]+)\s*,?\s*\)',
        km.group(1),
        re.S,
    ):
        if rhs.startswith("&["):
            c11_map[mod] = set(re.findall(r'"([^"]+)"', rhs))
        else:
            c11_map[mod] = _resolve_const_str_slice(rhs)
    expr_path = ROOT / "crates/prpl-backend-c11/src/emit_val/expr.rs"
    if expr_path.is_file():
        expr_src = expr_path.read_text(encoding="utf-8")
        if 'mname == "mem" && method == "limit"' in expr_src:
            c11_map.setdefault("mem", set()).add("limit")
        if 'mname == "gpu" && matches!(method, "run" | "dispatch")' in expr_src:
            c11_map.setdefault("gpu", set()).update({"run", "dispatch"})
    return c11_map


def check_stdlib_backend_parity():
    errors = []
    catalog = catalog_module_methods()
    c11_mods = c11_registered_methods()
    for mod, methods in sorted(catalog.items()):
        if not methods:
            errors.append(f"std/{mod}: failed to extract catalog methods")
            continue
        if mod not in c11_mods:
            errors.append(
                f"std/{mod}: registered in prpl-stdlib/src/catalog.rs but missing from C11 emit_val/helpers.rs"
            )
            continue
        for method in methods:
            if (mod, method) in COMPILE_TIME_METHODS:
                continue
            if method not in c11_mods[mod]:
                errors.append(
                    f"std/{mod}.{method}: registered in prpl-stdlib catalog but missing from C11 emit_val/helpers.rs"
                )
    return errors


def main():
    catalog = catalog_module_methods()
    total_methods = sum(len(m) for m in catalog.values())
    errors = [*check_forbid_unsafe(), *check_stdlib_backend_parity()]
    if errors:
        for err in errors:
            print(f"backend_parity FAILED: {err}", file=sys.stderr)
        return 1
    print(
        f"Verified #![forbid(unsafe_code)] on {len(FORBID_UNSAFE_CRATES)} crates "
        f"and C11/catalog method-level parity on {len(catalog)} std/* modules ({total_methods} methods)."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
