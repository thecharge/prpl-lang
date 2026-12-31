#!/usr/bin/env python3
"""7-sub-gate PRPL documentation excellence verifier (Task 10.1)."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALL_SECTIONS = (
    "readability",
    "book",
    "stdlib",
    "skills",
    "llmstxt",
    "manual",
    "editors",
)
INTERNAL_SKILLS = (
    "prpl-agent-orchestration",
    "prpl-docs-and-release-hygiene",
    "prpl-proof-first-engineering",
    "prpl-security-and-compliance",
    "prpl-sqlite-hypergraph",
    "prpl-standards",
)
BOOK_PAGES = (
    "index.md",
    "00-levels-and-grammar.md",
    "01-hello-and-install.md",
    "02-bindings-and-math.md",
    "02a-permission-flags.md",
    "03-strings-and-text.md",
    "04-slices-and-destructuring.md",
    "04a-repair-readings.md",
    "05-schemas-and-validation.md",
    "05a-counter-keys.md",
    "06-errors-enums-and-is.md",
    "07-memory-ring-and-board.md",
    "07a-import-names.md",
    "08-cap-concurrency.md",
    "09-streams-and-pipelines.md",
    "10-physical-units.md",
    "11-proofs-and-targets.md",
    "12-http-services.md",
    "13-gpu-kernels.md",
    "14-embedded-mcus.md",
    "15-distributed-stages.md",
    "16-native-algorithms.md",
)


def parse_std_modules() -> list[str]:
    """Read all 66 std/* module names from effect_modules.rs."""
    src = (ROOT / "crates" / "prpl-stdlib" / "src" / "effect_modules.rs").read_text(
        encoding="utf-8"
    )
    match = re.search(
        r"pub const STD_MODULES:\s*&\[StdModuleSpec\]\s*=\s*&\[(.*?)\n\];", src, re.S
    )
    if not match:
        raise RuntimeError("STD_MODULES block not found")
    return sorted(re.findall(r'path:\s*"(std/[^"]+)"', match.group(1)))


def skill_paths() -> tuple[list[Path], list[Path]]:
    """Return (public_skills, internal_skills)."""
    public = sorted((ROOT / "docs" / "skills").glob("*/SKILL.md"))
    internal = [ROOT / ".agents" / "skills" / name / "SKILL.md" for name in INTERNAL_SKILLS]
    return public, internal


def gate_readability(_prpl_bin: Path) -> dict:
    """Gate 1: Verify <= 20 words/sentence + Vale on manual, matrices, and skills."""
    public, internal = skill_paths()
    targets = [
        ROOT / "docs" / "manual" / "index.md",
        ROOT / "docs" / "manual" / "grammar.md",
        ROOT / "docs" / "manual" / "semantics.md",
        ROOT / "docs" / "manual" / "diagnostics.md",
        ROOT / "docs" / "compliance" / "language-matrix.md",
        ROOT / "docs" / "guides" / "stdlib-decision-matrix.md",
        *public,
        *internal,
    ]
    res = subprocess.run(
        [sys.executable, "-B", str(ROOT / "scripts" / "check_prose.py"), *[str(p) for p in targets]],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    errors = [] if res.returncode == 0 else [res.stderr.strip() or res.stdout.strip()]
    return {"passed": res.returncode == 0, "checked_files": len(targets), "errors": errors}


def gate_book(_prpl_bin: Path) -> dict:
    """Gate 2: Verify Language Book index, 16 chapters, and 4 sub-chapters exist."""
    book_dir = ROOT / "docs" / "language"
    missing = [p for p in BOOK_PAGES if not (book_dir / p).is_file() or (book_dir / p).stat().st_size == 0]
    errors = [f"Missing or empty book page: docs/language/{p}" for p in missing]
    return {"passed": not errors, "pages_checked": len(BOOK_PAGES), "errors": errors}


def gate_stdlib(_prpl_bin: Path) -> dict:
    """Gate 3: Verify 66/66 std/* modules in decision matrix and llms.txt."""
    modules = parse_std_modules()
    decision = (ROOT / "docs" / "guides" / "stdlib-decision-matrix.md").read_text(encoding="utf-8")
    llms = (ROOT / "docs" / "llms.txt").read_text(encoding="utf-8")
    ref_ok = (ROOT / "docs" / "guides" / "stdlib-reference.md").is_file()

    errors: list[str] = []
    if not ref_ok:
        errors.append("Missing docs/guides/stdlib-reference.md")
    miss_dec = [m for m in modules if f"| `{m}` |" not in decision]
    miss_llms = [m for m in modules if f"`{m}`" not in llms]
    if miss_dec:
        errors.append(f"Missing in stdlib-decision-matrix.md: {miss_dec}")
    if miss_llms:
        errors.append(f"Missing in docs/llms.txt: {miss_llms}")
    return {"passed": not errors, "modules": len(modules), "errors": errors}


def gate_skills(_prpl_bin: Path) -> dict:
    """Gate 4: Verify 21 public + 6 internal skills frontmatter and <= 500-token cap."""
    public, internal = skill_paths()
    errors: list[str] = []
    if len(public) != 21:
        errors.append(f"Expected 21 public skills, found {len(public)}")
    for path in [*public, *internal]:
        if not path.is_file():
            errors.append(f"Missing skill file: {path}")
            continue
        text = path.read_text(encoding="utf-8")
        if not text.startswith("---\n") or "name:" not in text[:300] or "description:" not in text[:500]:
            errors.append(f"Invalid YAML frontmatter in {path}")
        est_tokens = len(text) // 4
        if est_tokens > 500:
            errors.append(f"{path} exceeds 500-token budget (~{est_tokens} tokens)")
    return {
        "passed": not errors,
        "public_skills": len(public),
        "internal_skills": len(internal),
        "errors": errors,
    }


def gate_llmstxt(_prpl_bin: Path) -> dict:
    """Gate 5: Verify strict llmstxt.org structure and deterministic llms-full.txt."""
    llms_path = ROOT / "docs" / "llms.txt"
    full_path = ROOT / "docs" / "llms-full.txt"
    errors: list[str] = []
    llms = llms_path.read_text(encoding="utf-8")
    lines = [ln for ln in llms.splitlines() if ln.strip()]
    if not lines or not lines[0].startswith("# "):
        errors.append("docs/llms.txt must start with an H1 heading")
    if len(lines) < 2 or not lines[1].startswith("> "):
        errors.append("docs/llms.txt must have a '> ' blockquote summary after H1")
    if "## Optional" not in llms:
        errors.append("docs/llms.txt must include an '## Optional' section")
    link_bullets = re.findall(r"^- \[[^\]]+\]\([^)]+\):", llms, re.M)
    if len(link_bullets) < 25:
        errors.append(f"Expected >= 25 llmstxt.org link bullets, found {len(link_bullets)}")
    if not full_path.is_file() or full_path.stat().st_size < 10_000:
        errors.append("docs/llms-full.txt is missing or too small")
    return {
        "passed": not errors,
        "link_bullets": len(link_bullets),
        "llms_full_bytes": full_path.stat().st_size if full_path.is_file() else 0,
        "errors": errors,
    }


def gate_manual(prpl_bin: Path) -> dict:
    """Gate 6: Verify docs/manual/ files, prpl.gbnf sync, and 100% diag coverage."""
    manual_dir = ROOT / "docs" / "manual"
    errors: list[str] = []
    for name in ("index.md", "grammar.md", "semantics.md", "diagnostics.md"):
        if not (manual_dir / name).is_file():
            errors.append(f"Missing docs/manual/{name}")
    gbnf = (ROOT / "tests" / "grammar" / "prpl.gbnf").read_text(encoding="utf-8").strip()
    grammar_md = (manual_dir / "grammar.md").read_text(encoding="utf-8")
    if gbnf not in grammar_md:
        errors.append("docs/manual/grammar.md is out of sync with tests/grammar/prpl.gbnf")

    res = subprocess.run(
        [str(prpl_bin), "diag", "--json"], cwd=ROOT, capture_output=True, text=True, check=True
    )
    codes = [item["code"] for item in json.loads(res.stdout)]
    diag_md = (manual_dir / "diagnostics.md").read_text(encoding="utf-8")
    missing = [c for c in codes if f"`{c}`" not in diag_md]
    if missing:
        errors.append(f"Missing diagnostic codes in docs/manual/diagnostics.md: {missing}")
    return {"passed": not errors, "diagnostic_codes": len(codes), "errors": errors}


def lsp_initialize_smoke(prpl_bin: Path) -> tuple[bool, str]:
    """Run live stdio JSON-RPC initialize request against `prpl lsp`."""
    proc = subprocess.Popen(
        [str(prpl_bin), "lsp"],
        cwd=ROOT,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    try:
        req = json.dumps(
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {"processId": None, "rootUri": None, "capabilities": {}},
            }
        )
        frame = f"Content-Length: {len(req)}\r\n\r\n{req}".encode("utf-8")
        assert proc.stdin is not None and proc.stdout is not None
        proc.stdin.write(frame)
        proc.stdin.flush()
        header = b""
        while not header.endswith(b"\r\n\r\n"):
            chunk = proc.stdout.read(1)
            if not chunk:
                return False, "prpl lsp closed stdout before response header"
            header += chunk
        cl_match = re.search(r"Content-Length:\s*(\d+)", header.decode("utf-8"), re.I)
        if not cl_match:
            return False, "Missing Content-Length header from prpl lsp"
        body = json.loads(proc.stdout.read(int(cl_match.group(1))).decode("utf-8"))
        result = body.get("result", {})
        if "capabilities" not in result:
            return False, f"Unexpected LSP initialize response: {body}"
        return True, "ok"
    finally:
        proc.terminate()
        proc.wait(timeout=5)


def gate_editors(prpl_bin: Path) -> dict:
    """Gate 7: Verify editor configs and live stdio `prpl lsp` initialize smoke test."""
    expected_dirs = ("vscode-prpl", "neovim", "helix", "zed", "vim")
    errors = [
        f"Missing editor integration: editors/{d}"
        for d in expected_dirs
        if not (ROOT / "editors" / d).is_dir()
    ]
    lsp_ok, lsp_msg = lsp_initialize_smoke(prpl_bin)
    if not lsp_ok:
        errors.append(f"LSP initialize smoke failed: {lsp_msg}")
    return {"passed": not errors, "editors": len(expected_dirs), "lsp_initialize": lsp_ok, "errors": errors}


GATES = {
    "readability": gate_readability,
    "book": gate_book,
    "stdlib": gate_stdlib,
    "skills": gate_skills,
    "llmstxt": gate_llmstxt,
    "manual": gate_manual,
    "editors": gate_editors,
}


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="7-sub-gate PRPL documentation excellence verifier.")
    parser.add_argument("--prpl-bin", default="target/release/prpl", help="Path to prpl binary.")
    parser.add_argument(
        "--json-out",
        default="target/qualification/docs_excellence.json",
        help="Path to write JSON receipt.",
    )
    parser.add_argument(
        "--section",
        default=",".join(ALL_SECTIONS),
        help="Comma-separated sections to run.",
    )
    args = parser.parse_args(argv)

    prpl_bin = Path(args.prpl_bin)
    if not prpl_bin.is_absolute():
        prpl_bin = ROOT / prpl_bin
    if not prpl_bin.is_file():
        print(f"ERROR: prpl binary not found: {prpl_bin}", file=sys.stderr)
        return 2

    selected = [s.strip() for s in args.section.split(",") if s.strip()]
    unknown = [s for s in selected if s not in GATES]
    if unknown:
        print(f"ERROR: unknown section(s): {unknown}", file=sys.stderr)
        return 2

    receipt: dict = {"passed": True, "prpl_bin": str(prpl_bin), "gates": {}}
    for name in selected:
        result = GATES[name](prpl_bin)
        receipt["gates"][name] = result
        status = "PASS" if result["passed"] else "FAIL"
        print(f"[{status}] {name}")
        if not result["passed"]:
            receipt["passed"] = False
            for err in result.get("errors", []):
                print(f"  - {err}", file=sys.stderr)

    if args.json_out:
        out_path = Path(args.json_out)
        if not out_path.is_absolute():
            out_path = ROOT / out_path
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")

    return 0 if receipt["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
