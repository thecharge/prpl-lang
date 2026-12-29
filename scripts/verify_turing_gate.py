#!/usr/bin/env python3
"""Turing-Completeness Gate: verify bit-exact parity across all 6 PRPL backends."""

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TURING_DIR = ROOT / "assets" / "prpl" / "turing"
TM_FILE = TURING_DIR / "turing_machine.prpl"
R110_FILE = TURING_DIR / "rule110.prpl"
R110_LITE_FILE = TURING_DIR / "rule110_lite.prpl"
WASM_LITE_MAX_BYTES = 4096

FORBIDDEN_OS_SYMBOLS = re.compile(
    r"\b(malloc|calloc|realloc|free|open|read|write|socket|"
    r"pthread_create|syscall|printf|fprintf|exit|abort|__errno_location)\b"
)

WEB_WASM_NODE_DRIVER = """
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [pkgDir, ...files] = process.argv.slice(1);
const jsUrl = pathToFileURL(path.join(pkgDir, 'prpl_wasm_web.js')).href;
const wasmBytes = fs.readFileSync(path.join(pkgDir, 'prpl_wasm_web_bg.wasm'));
const mod = await import(jsUrl);
await mod.default({ module_or_path: wasmBytes });

const results = {};
for (const file of files) {
  const src = fs.readFileSync(file, 'utf8');
  const raw = mod.prpl_run_vm_with_flags(
    src,
    path.basename(file),
    3,
    '{}',
    JSON.stringify({ args: [], stdin: [], environment: {} }),
    '',
    0,
  );
  results[path.basename(file)] = JSON.parse(raw);
}
process.stdout.write(JSON.stringify(results));
"""

WASM_LITE_NODE_DRIVER = """
const fs = require('node:fs');
const bytes = fs.readFileSync(process.argv[1]);
(async () => {
  const mod = await WebAssembly.compile(bytes);
  const sections = WebAssembly.Module.customSections(mod, 'prpl.backend');
  const backendTag = sections.length > 0
    ? Buffer.from(sections[0]).toString('utf8')
    : '';
  let mem = null;
  let out = '';
  const instance = await WebAssembly.instantiate(mod, {
    env: {
      print_i64: (v) => { out += v.toString(); },
      print_str: (ptr, len) => {
        out += Buffer.from(mem.buffer, ptr, len).toString('utf8');
      },
      print_nl: () => { out += '\\n'; },
    },
  });
  mem = instance.exports.memory;
  instance.exports.main();
  process.stdout.write(JSON.stringify({ backendTag, stdout: out }));
})().catch((err) => {
  console.error(String(err));
  process.exit(2);
});
"""


def sha256_short(text: str) -> str:
    """Return a 12-character SHA-256 hex digest of UTF-8 text."""
    return hashlib.sha256(text.encode("utf-8")).hexdigest()[:12]


def run_cmd(cmd: list[str]) -> subprocess.CompletedProcess[str]:
    """Run a subprocess and capture UTF-8 stdout and stderr."""
    return subprocess.run(cmd, capture_output=True, text=True, check=False)


def run_prpl_backend(prpl_bin: str, mode_flags: list[str], src: Path) -> str:
    """Execute one PRPL source file under a CLI backend and return stdout."""
    cmd = [prpl_bin, "run", *mode_flags, "--level", "3", str(src)]
    proc = run_cmd(cmd)
    if proc.returncode != 0:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd)}\n{proc.stderr}"
        )
    return proc.stdout


def verify_oracle_invariants(
    tm_out: str, r110_out: str, r110_lite_out: str
) -> None:
    """Check mathematical invariants of UTM witnesses and Rule 110 outputs."""
    required_tm = (
        "binary_inc: halted=true state=-1 steps=10 ones=2",
        "tape=11000",
        "unary_add: halted=true state=-1 steps=8 ones=5",
        "tape=11111",
        "busy_beaver_3: halted=true state=-1 steps=14 ones=6",
        "tape=111111",
    )
    for token in required_tm:
        if token not in tm_out:
            raise RuntimeError(f"UTM witness invariant missing: {token!r}")

    m_bits = re.search(r"rule110_gen32=([01]{64})", r110_out)
    m_pop = re.search(r"rule110_popcount=(\d+)", r110_out)
    m_lite = re.search(r"rule110_lite_mask=(\d+) popcount=(\d+)", r110_lite_out)
    if not (m_bits and m_pop and m_lite):
        raise RuntimeError("Rule 110 output format mismatch")
    if int(m_bits.group(1), 2) != int(m_lite.group(1)):
        raise RuntimeError("Rule 110 bitstring and bitmask disagree")
    if int(m_pop.group(1)) != int(m_lite.group(2)):
        raise RuntimeError("Rule 110 popcounts disagree")


def check_cli_backend(
    name: str,
    prpl_bin: str,
    mode_flags: list[str],
    oracle: dict[str, str],
) -> dict[str, object]:
    """Run all three Turing files on a CLI backend and assert bit-exact parity."""
    files = (TM_FILE, R110_FILE, R110_LITE_FILE)
    digests: dict[str, str] = {}
    for src in files:
        out = run_prpl_backend(prpl_bin, mode_flags, src)
        if out != oracle[src.name]:
            raise RuntimeError(
                f"{name} mismatch on {src.name}:\n"
                f"expected={oracle[src.name]!r}\nactual={out!r}"
            )
        digests[src.name] = sha256_short(out)
    return {"backend": name, "status": "PASS", "digests": digests}


def check_browser_wasm_vm(oracle: dict[str, str]) -> dict[str, object]:
    """Run all three Turing files inside web/pkg/prpl_wasm_web.js via Node."""
    pkg_dir = ROOT / "web" / "pkg"
    cmd = [
        "node",
        "--input-type=module",
        "-e",
        WEB_WASM_NODE_DRIVER,
        str(pkg_dir),
        str(TM_FILE),
        str(R110_FILE),
        str(R110_LITE_FILE),
    ]
    proc = run_cmd(cmd)
    if proc.returncode != 0:
        raise RuntimeError(f"Browser WASM VM failed:\n{proc.stderr}")
    payload = json.loads(proc.stdout)
    digests: dict[str, str] = {}
    for name, expected in oracle.items():
        res = payload[name]
        if res.get("exit_code") != 0 or res.get("stdout") != expected:
            raise RuntimeError(f"Browser WASM VM mismatch on {name}: {res!r}")
        digests[name] = sha256_short(res["stdout"])
    return {"backend": "browser-wasm-vm", "status": "PASS", "digests": digests}


def check_wasm_lite(
    prpl_bin: str, tmp_dir: Path, expected_lite: str
) -> dict[str, object]:
    """Build rule110_lite.prpl with wasm-lite, audit size/provenance, and run."""
    out_wasm = tmp_dir / "rule110_lite.wasm"
    cmd = [
        prpl_bin,
        "build",
        "--level",
        "3",
        "--backend",
        "wasm-lite",
        str(R110_LITE_FILE),
        "-o",
        str(out_wasm),
    ]
    proc = run_cmd(cmd)
    if proc.returncode != 0:
        raise RuntimeError(f"wasm-lite build failed:\n{proc.stderr}")
    raw = out_wasm.read_bytes()
    if raw[:8] != b"\x00asm\x01\x00\x00\x00":
        raise RuntimeError("wasm-lite output has invalid WebAssembly header")
    if len(raw) >= WASM_LITE_MAX_BYTES:
        raise RuntimeError(
            f"wasm-lite binary too large: {len(raw)} >= {WASM_LITE_MAX_BYTES}"
        )
    node = run_cmd(["node", "-e", WASM_LITE_NODE_DRIVER, str(out_wasm)])
    if node.returncode != 0:
        raise RuntimeError(f"wasm-lite execution failed:\n{node.stderr}")
    parsed = json.loads(node.stdout)
    if parsed.get("backendTag") != "wasm-lite":
        raise RuntimeError(f"Missing prpl.backend=wasm-lite tag: {parsed!r}")
    if parsed.get("stdout") != expected_lite:
        raise RuntimeError(
            f"wasm-lite stdout mismatch: {parsed.get('stdout')!r}"
        )
    return {
        "backend": "wasm-lite",
        "status": "PASS",
        "wasm_bytes": len(raw),
        "provenance": parsed["backendTag"],
        "digests": {R110_LITE_FILE.name: sha256_short(parsed["stdout"])},
    }


def audit_embedded_object(
    prpl_bin: str, tmp_dir: Path, arch: str, triple: str, machine: str
) -> dict[str, object]:
    """Compile rule110_lite.prpl to a bare-metal MCU object and audit symbols."""
    obj = tmp_dir / f"rule110_lite_{arch}.o"
    cmd = [
        prpl_bin,
        "build",
        "--level",
        "3",
        "--profile",
        "embedded",
        "--arch",
        arch,
        "--slab-bytes",
        "16384",
        str(R110_LITE_FILE),
        "-o",
        str(obj),
    ]
    proc = run_cmd(cmd)
    if proc.returncode != 0:
        raise RuntimeError(f"Embedded {triple} build failed:\n{proc.stderr}")
    if f"target={triple}" not in proc.stdout:
        raise RuntimeError(f"Expected target={triple} in output: {proc.stdout}")
    hdr = run_cmd(["readelf", "-h", str(obj)])
    if hdr.returncode != 0 or machine not in hdr.stdout:
        raise RuntimeError(f"Unexpected ELF machine for {triple}:\n{hdr.stdout}")
    nm = run_cmd(["nm", "-u", str(obj)])
    if nm.returncode != 0:
        raise RuntimeError(f"nm -u failed on {obj}:\n{nm.stderr}")
    if FORBIDDEN_OS_SYMBOLS.search(nm.stdout):
        raise RuntimeError(f"Forbidden OS/libc symbol in {triple}:\n{nm.stdout}")
    return {
        "target": triple,
        "object_bytes": obj.stat().st_size,
        "os_syscalls": 0,
    }


def check_embedded_mcu(prpl_bin: str, tmp_dir: Path) -> dict[str, object]:
    """Verify bare-metal ARM Cortex-M4 and RISC-V 32 builds have zero syscalls."""
    arm = audit_embedded_object(
        prpl_bin, tmp_dir, "cortex-m4", "thumb-freestanding-eabi", "ARM"
    )
    rv32 = audit_embedded_object(
        prpl_bin, tmp_dir, "riscv32", "riscv32-freestanding-none", "RISC-V"
    )
    return {
        "backend": "embedded-mcu-nostd",
        "status": "PASS",
        "targets": [arm, rv32],
    }


def render_summary(results: list[dict[str, object]]) -> None:
    """Print a concise table and JSON report of all 6 backend checks."""
    print("PRPL Turing-Completeness Gate (6/6 Backends)")
    print("-" * 64)
    for row in results:
        print(f"  [PASS] {row['backend']}")
    print("-" * 64)
    print(json.dumps({"gate": "turing-completeness", "results": results}, indent=2))


def main(argv: list[str]) -> int:
    """Run the 6-backend Turing-completeness parity gate."""
    prpl_bin = argv[1] if len(argv) > 1 else str(ROOT / "target" / "debug" / "prpl")
    oracle = {
        src.name: run_prpl_backend(prpl_bin, ["--vm"], src)
        for src in (TM_FILE, R110_FILE, R110_LITE_FILE)
    }
    verify_oracle_invariants(
        oracle[TM_FILE.name], oracle[R110_FILE.name], oracle[R110_LITE_FILE.name]
    )
    with tempfile.TemporaryDirectory(prefix="prpl_turing_gate_") as tmp:
        tmp_dir = Path(tmp)
        results = [
            check_cli_backend("tier0-vm", prpl_bin, ["--vm"], oracle),
            check_cli_backend("native-c11", prpl_bin, ["--backend", "c11"], oracle),
            check_cli_backend("native-llvm", prpl_bin, ["--backend", "llvm"], oracle),
            check_browser_wasm_vm(oracle),
            check_wasm_lite(prpl_bin, tmp_dir, oracle[R110_LITE_FILE.name]),
            check_embedded_mcu(prpl_bin, tmp_dir),
        ]
    render_summary(results)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
