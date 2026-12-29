#!/usr/bin/env python3
"""Gate: verify a small local LLM (1B-3B via Ollama) can author & pass PRPL using only docs/skills."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SKILL_PATHS = (
    ROOT / "docs" / "skills" / "prpl-syntax-types" / "SKILL.md",
    ROOT / "docs" / "skills" / "prpl-testing" / "SKILL.md",
)
OLLAMA_URL = os.environ.get("OLLAMA_HOST", "http://127.0.0.1:11434").rstrip("/")
RECEIPT_PATH = ROOT / "target" / "qualification" / "agent_skills_1b.json"

TASK_PROMPT = r"""Write a complete, valid PRPL source file (output ONLY raw PRPL code inside a single ```prpl fenced block, no prose) that:
1. Declares `type Port = int(1, 65535)`.
2. Declares `enum Status { Ok(Port), Err(text) }`.
3. Declares `fn classify_port(p: int): Status` that converts `p` to `Port` with `let port: Port = p as Port or return Status.Err(`out of range`)` and returns `Status.Ok(port)`.
4. Declares a `@unit` `test` block that binds `let res = classify_port(8080)` and `let err = classify_port(0)`, then checks `if res is Status.Ok(port) { assert(port == 8080, `ok`) } else { assert(false, `expected Ok`) }` and `if err is Status.Err(msg) { assert(msg == `out of range`, `err`) } else { assert(false, `expected Err`) }`.
Remember: PRPL uses backticks (`...`) for ALL text strings, NEVER single or double quotes."""


def resolve_prpl_bin() -> Path:
    """Return PRPL_BIN or the newest built prpl binary (release or debug)."""
    override = os.environ.get("PRPL_BIN", "").strip()
    if override and Path(override).is_file():
        return Path(override)
    existing = [ROOT / rel for rel in ("target/release/prpl", "target/debug/prpl") if (ROOT / rel).is_file()]
    if existing:
        return max(existing, key=lambda p: p.stat().st_mtime)
    raise RuntimeError("prpl binary not found in target/release/prpl or target/debug/prpl")


def pick_small_model() -> str:
    """Select PRPL_AGENT_SKILL_MODEL or the smallest installed 1B-3B Ollama model."""
    override = os.environ.get("PRPL_AGENT_SKILL_MODEL", "").strip()
    if override:
        return override
    req = urllib.request.Request(f"{OLLAMA_URL}/api/tags", method="GET")
    with urllib.request.urlopen(req, timeout=10) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    models = [m.get("name", "") for m in data.get("models", [])]
    candidates = [m for m in models if "embed" not in m.lower() and m]
    for tag in ("1b", "1.5b", "2b", "3b"):
        for name in candidates:
            if tag in name.lower():
                return name
    if candidates:
        return candidates[0]
    raise RuntimeError("No generative Ollama model installed (run `ollama pull qwen2.5:1.5b` or `qwen2.5:3b`)")


def load_skills_context() -> str:
    """Load the official PRPL skills from docs/skills/."""
    parts = []
    for path in SKILL_PATHS:
        parts.append(f"=== {path.relative_to(ROOT)} ===\n{path.read_text(encoding='utf-8')}")
    return "\n\n".join(parts)


def extract_prpl_code(raw: str) -> str:
    """Extract the first fenced PRPL/code block, or return stripped raw text."""
    match = re.search(r"```(?:prpl)?\s*\n(.*?)```", raw, flags=re.DOTALL)
    if match:
        return match.group(1).strip() + "\n"
    return raw.strip() + "\n"


def ollama_generate(model: str, prompt: str) -> str:
    """Call Ollama /api/generate deterministically (temperature=0)."""
    payload = json.dumps(
        {
            "model": model,
            "prompt": prompt,
            "stream": False,
            "options": {"temperature": 0, "num_predict": 512},
        }
    ).encode("utf-8")
    req = urllib.request.Request(
        f"{OLLAMA_URL}/api/generate",
        data=payload,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=120) as resp:
        body = json.loads(resp.read().decode("utf-8"))
    return str(body.get("response", ""))


def run_prpl(prpl_bin: Path, args: list[str]) -> tuple[int, str]:
    """Run a prpl subcommand and return (returncode, combined_output)."""
    proc = subprocess.run(
        [str(prpl_bin), *args],
        cwd=str(ROOT),
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    combined = (proc.stdout + "\n" + proc.stderr).strip()
    return proc.returncode, combined


def verify_model_loop(prpl_bin: Path, model: str, skills_ctx: str, max_turns: int = 2) -> dict:
    """Run zero-shot + bounded self-heal verify loop against prpl check & prpl test --vm."""
    start = time.monotonic()
    history: list[dict] = []
    prompt = f"You are a PRPL developer. Follow these official PRPL skills strictly.\n\n{skills_ctx}\n\n{TASK_PROMPT}\n"

    with tempfile.TemporaryDirectory(prefix="prpl_agent_1b_") as tmp:
        src_path = Path(tmp) / "agent_skill_test.prpl"
        for turn in range(1, max_turns + 1):
            t0 = time.monotonic()
            raw = ollama_generate(model, prompt)
            code = extract_prpl_code(raw)
            src_path.write_text(code, encoding="utf-8")

            check_rc, check_out = run_prpl(prpl_bin, ["check", "--level", "2", str(src_path)])
            test_rc, test_out = (1, "")
            if check_rc == 0:
                test_rc, test_out = run_prpl(prpl_bin, ["test", "--vm", "--level", "2", str(src_path)])

            history.append(
                {
                    "turn": turn,
                    "elapsed_ms": int((time.monotonic() - t0) * 1000),
                    "check_rc": check_rc,
                    "test_rc": test_rc,
                    "check_out": check_out[:600],
                    "test_out": test_out[:600],
                    "code": code,
                }
            )
            if check_rc == 0 and test_rc == 0:
                return {
                    "passed": True,
                    "model": model,
                    "turns": turn,
                    "total_ms": int((time.monotonic() - start) * 1000),
                    "history": history,
                }
            diag = check_out if check_rc != 0 else test_out
            prompt = (
                f"You are fixing a PRPL file using the compiler diagnostics below.\n\n"
                f"Previous code:\n```prpl\n{code}```\n\n"
                f"Compiler/test output:\n{diag}\n\n"
                f"Fix every error (replace any literal inside `Enum.Variant(...)` with a variable name like `msg`, "
                f"use `if res is Enum.Variant(v) {{ assert(...) }}` instead of putting a literal inside `Variant(...)`, "
                f"and use backticks `...` for all strings). "
                f"Output ONLY raw PRPL code inside a single ```prpl block (no line numbers).\n"
            )

    return {
        "passed": False,
        "model": model,
        "turns": max_turns,
        "total_ms": int((time.monotonic() - start) * 1000),
        "history": history,
    }


def main() -> int:
    """Entry point for gate-agent-skills."""
    try:
        prpl_bin = resolve_prpl_bin()
        model = pick_small_model()
        skills_ctx = load_skills_context()
        receipt = verify_model_loop(prpl_bin, model, skills_ctx, max_turns=3)
    except (RuntimeError, urllib.error.URLError, TimeoutError) as exc:
        print(f"FAIL gate-agent-skills: {exc}", file=sys.stderr)
        return 1

    RECEIPT_PATH.parent.mkdir(parents=True, exist_ok=True)
    RECEIPT_PATH.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")

    status = "PASS" if receipt["passed"] else "FAIL"
    print(
        f"{status} gate-agent-skills: model={receipt['model']} turns={receipt['turns']} "
        f"total_ms={receipt['total_ms']} receipt={RECEIPT_PATH.relative_to(ROOT)}"
    )
    if not receipt["passed"]:
        last = receipt["history"][-1]
        print(f"Last check_rc={last['check_rc']} test_rc={last['test_rc']}\n{last['check_out']}\n{last['test_out']}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
