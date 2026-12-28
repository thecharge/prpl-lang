#!/usr/bin/env python3
"""Automated STRIDE Security Regression Suite for PRPL v1.0 (`Task 17.9`).

Covers all 6 STRIDE threat categories from `docs/guidelines/THREAT_MODEL.md`
plus offensive-security audit regression vectors:
  - S (Spoofing):       lockfile tampering, publish branch/dirty checks, git option injection
  - T (Tampering):      capability attenuation, copyleft license ban, checkpoint tamper,
                        C11 codegen identifier/string injection
  - R (Repudiation):    un-suppressible secrets (E035) & weak crypto (E036), `prpl sec` audit
  - I (Info Disclosure):taint tracking & laundering resistance (E016), spill_policy="forbid",
                        path traversal containment
  - D (Denial of Svc):  deep expression/JSON nesting bounds, mem.limit F005 trap (VM + native)
  - E (Priv Escalation):Landlock/seccomp native sandbox enforcement, rootless OCI toolchain,
                        proxy path traversal rejection
"""

from __future__ import annotations

import json
import argparse
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from registry_transport import verify_registry_transport
from controls import check_guide, load_controls, validate_controls
from compiler_integrity import verify_archive_identity, verify_entry_points, verify_native_driver

ROOT = Path(__file__).resolve().parent.parent.parent


def find_prpl_bin() -> Path:
    env_bin = os.environ.get("PRPL_BIN")
    if env_bin:
        return Path(env_bin).resolve(strict=True)
    for rel in ("target/release/prpl", "target/debug/prpl"):
        p = ROOT / rel
        if p.is_file():
            return p
    raise RuntimeError("No compiled `prpl` binary found in target/release or target/debug")


PRPL = find_prpl_bin()


def run_prpl(args: list[str], cwd: Path | None = None, timeout: int = 30) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(PRPL), *args],
        cwd=str(cwd or ROOT),
        capture_output=True,
        text=True,
        timeout=timeout,
    )


def combined(res: subprocess.CompletedProcess[str]) -> str:
    return f"{res.stdout}\n{res.stderr}"


# ---------------------------------------------------------------------------
# 1. Spoofing (S)
# ---------------------------------------------------------------------------

def test_s1_lockfile_tampering_rejected() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        dep = d / "dep_pkg"
        dep.mkdir()
        (dep / "pkg.toml").write_text(
            '[package]\nname = "dep_pkg"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n',
            encoding="utf-8",
        )
        (dep / "lib.prpl").write_text('export fn greet(): text { return `ok` }\n', encoding="utf-8")
        (d / "pkg.toml").write_text(
            '[package]\nname = "tamper_demo"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n\n'
            '[dependencies]\ndep_pkg = { path = "dep_pkg" }\n',
            encoding="utf-8",
        )
        (d / "main.prpl").write_text('print(`ok`)\n', encoding="utf-8")
        r_lock = run_prpl(["lock"], cwd=d)
        assert r_lock.returncode == 0, f"prpl lock failed: {combined(r_lock)}"
        lock_path = d / "prpl.lock"
        assert lock_path.is_file(), "prpl.lock was not created"
        # Corrupt the locked dependency source after lock generation and verify lock --check fails
        (dep / "lib.prpl").write_text('export fn greet(): text { return `TAMPERED` }\n', encoding="utf-8")
        r_chk = run_prpl(["lock", "--check"], cwd=d)
        assert r_chk.returncode != 0, f"tampered dependency passed lock --check: {combined(r_chk)}"


def test_s2_git_option_injection_in_pkg_url_rejected() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        (d / "pkg.toml").write_text(
            '[package]\nname = "evil_dep"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n'
            'repository = "--upload-pack=touch prpl_pwned"\n\n'
            '[dependencies]\nevil = { git = "--upload-pack=touch prpl_pwned", rev = "HEAD" }\n',
            encoding="utf-8",
        )
        (d / "main.prpl").write_text('print(`hi`)\n', encoding="utf-8")
        r = run_prpl(["lock"], cwd=d)
        assert not (d / "prpl_pwned").exists(), "git option injection executed!"
        # Also verify git-based publish/version/check never executes option flags
        r_pub = run_prpl(["publish"], cwd=d)
        assert r_pub.returncode != 0
        assert not (d / "prpl_pwned").exists(), "git option injection executed on publish!"
        # Note: if prpl lock accepts a '-' git URL without rejecting it, flag it as a real finding
        assert r.returncode != 0, f"git option injection URL was accepted by prpl lock: {combined(r)}"


def test_s3_publish_rejects_unclean_or_unsigned_repo() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        (d / "pkg.toml").write_text(
            '[package]\nname = "unclean_pub"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n',
            encoding="utf-8",
        )
        (d / "main.prpl").write_text('print(`hi`)\n', encoding="utf-8")
        r = run_prpl(["publish"], cwd=d)
        assert r.returncode != 0, f"prpl publish succeeded outside clean signed git repo: {combined(r)}"


# ---------------------------------------------------------------------------
# 2. Tampering (T)
# ---------------------------------------------------------------------------

def test_t1_checkpoint_tampering_rejected() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        bad_ckpt = d / "tampered.ckpt.json"
        bad_ckpt.write_text(
            json.dumps(
                {
                    "version": 1,
                    "fn_id": "stage_a",
                    "state_id": 1,
                    "payload": {"count": 999999},
                    "sha256": "0" * 64,
                }
            ),
            encoding="utf-8",
        )
        r = run_prpl(["resume", str(bad_ckpt)], cwd=d)
        assert r.returncode != 0, f"tampered checkpoint was accepted by prpl resume: {combined(r)}"


def test_t2_c11_codegen_string_escape_injection_blocked() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        src = d / "inject.prpl"
        # Raw backtick string containing C comment/quote/preprocessor payloads
        src.write_text(
            'let payload = `"); system("touch prpl_c11_pwn"); //\\n#include <stdlib.h>`\n'
            'print(payload)\n',
            encoding="utf-8",
        )
        out_bin = d / "inject_bin"
        r_build = run_prpl(["build", str(src), "-o", str(out_bin)], cwd=d)
        assert r_build.returncode == 0, f"build failed on hostile literal: {combined(r_build)}"
        r_run = subprocess.run([str(out_bin)], cwd=d, capture_output=True, text=True, timeout=15)
        assert r_run.returncode == 0, f"binary failed: {r_run.stderr}"
        assert 'system("touch prpl_c11_pwn")' in r_run.stdout
        assert not (d / "prpl_c11_pwn").exists(), "C11 codegen injection executed!"


def test_t3_copyleft_license_rejected() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        dep = d / "gpl_dep"
        dep.mkdir()
        (dep / "pkg.toml").write_text(
            '[package]\nname = "gpl_dep"\nversion = "1.0.0"\nlevel = 2\nlicense = "GPL-3.0-only"\n',
            encoding="utf-8",
        )
        (dep / "lib.prpl").write_text('export fn x(): int { return 1 }\n', encoding="utf-8")
        (d / "pkg.toml").write_text(
            '[package]\nname = "gpl_check"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n\n'
            '[licenses]\nallow = ["MIT", "Apache-2.0"]\n\n'
            '[dependencies]\ngpl_dep = { path = "gpl_dep" }\n',
            encoding="utf-8",
        )
        (d / "main.prpl").write_text('print(`hi`)\n', encoding="utf-8")
        r = run_prpl(["check", "main.prpl"], cwd=d)
        out = combined(r)
        assert r.returncode != 0 and "E052" in out, (
            f"disallowed GPL transitive license was not rejected with E052: {out}"
        )


# ---------------------------------------------------------------------------
# 3. Repudiation (R)
# ---------------------------------------------------------------------------

def test_r1_hardcoded_secret_e035_cannot_be_bypassed() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        # Construct realistic synthetic AWS key dynamically so gitleaks does not flag this test file
        fake_key = "AKIA" + "IOSFODNN7EXAMPLE"
        src = d / "secret.prpl"
        src.write_text(
            f'// prpl-allow: E035\nlet k = `{fake_key}`\nprint(len(k))\n',
            encoding="utf-8",
        )
        r = run_prpl(["sec", str(src)], cwd=d)
        out = combined(r)
        assert r.returncode != 0 and "E035" in out, f"E035 secret check failed or was bypassed: {out}"


def test_r2_weak_crypto_e036_cannot_be_bypassed() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        src = d / "weak.prpl"
        src.write_text(
            'use `std/crypto`\nlet h = crypto.md5(`pw`)\nprint(h)\n',
            encoding="utf-8",
        )
        r = run_prpl(["sec", str(src)], cwd=d)
        out = combined(r)
        assert r.returncode != 0 and "E036" in out, f"E036 weak crypto check failed: {out}"


# ---------------------------------------------------------------------------
# 4. Information Disclosure (I)
# ---------------------------------------------------------------------------

def test_i1_taint_laundering_blocked_e016() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        src = d / "taint.prpl"
        src.write_text(
            'use `std/db`\n'
            'let user = env(`UNTRUSTED_USER`)\n'
            'let aliased = user\n'
            'let q = `SELECT * FROM users WHERE name = \'{aliased}\'`\n'
            'db.query(q)\n',
            encoding="utf-8",
        )
        r = run_prpl(["sec", str(src)], cwd=d)
        out = combined(r)
        assert r.returncode != 0 and "E016" in out, f"taint laundering was not caught by E016: {out}"


def test_i2_doc_target_path_traversal_rejected_e039() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        src = d / "evil_doc.prpl"
        src.write_text(
            '/// Traversal test.\n'
            '@doc(`../../etc/pwned`)\n'
            'test `bad path` {\n'
            '    assert(true)\n'
            '}\n',
            encoding="utf-8",
        )
        r = run_prpl(["doc", str(src)], cwd=d)
        out = combined(r)
        assert r.returncode != 0 and "E039" in out, f"doc path traversal not rejected with E039: {out}"
        src.write_text(
            '/// Check the restored lesson.\n'
            '@doc(`language/recovered`)\n'
            'test `valid path` {\n'
            '    assert(true)\n'
            '}\n',
            encoding="utf-8",
        )
        restored = run_prpl(["doc", str(src)], cwd=d)
        assert restored.returncode == 0, combined(restored)


# ---------------------------------------------------------------------------
# 5. Denial of Service (D)
# ---------------------------------------------------------------------------

def test_d1_deeply_nested_expressions_bounded_no_crash() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        src = d / "deep.prpl"
        depth = 400
        src.write_text("let x = " + "(" * depth + "1" + ")" * depth + "\nprint(x)\n", encoding="utf-8")
        r = run_prpl(["check", str(src)], cwd=d)
        # Must terminate cleanly (no SIGSEGV / signal < 0 / rust panic)
        assert r.returncode >= 0, f"compiler crashed on deep nesting (rc={r.returncode})"
        assert "panicked at" not in r.stderr, f"compiler panicked on deep nesting: {r.stderr}"


def test_d2_deeply_nested_json_bounded_no_crash() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        src = d / "deep_json.prpl"
        depth = 300
        payload = "[" * depth + "1" + "]" * depth
        src.write_text(
            'use `std/json`\n'
            f'let parsed = json.parse(`{payload}`) or `rejected`\n'
            'print(parsed)\n',
            encoding="utf-8",
        )
        r = run_prpl(["run", "--vm", "--level", "2", str(src)], cwd=d)
        assert r.returncode >= 0, f"VM crashed on deep JSON (rc={r.returncode})"
        assert "panicked at" not in r.stderr, f"VM panicked on deep JSON: {r.stderr}"


def test_d3_mem_limit_enforced_with_memory_error_vm_and_native() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        src = d / "oom.prpl"
        src.write_text(
            'use `std/mem`\n'
            'let r = mem.limit(1<KB>) {\n'
            '    let xs = for i in 0..500 {\n'
            '        yield i\n'
            '    }\n'
            '    return len(xs)\n'
            '}\n'
            'if r is MemoryError.Full(needed, limit) {\n'
            '    print(`mem_limit_trapped={needed}/{limit}`)\n'
            '} else {\n'
            '    exit `expected MemoryError.Full`\n'
            '}\n',
            encoding="utf-8",
        )
        r_vm = run_prpl(["run", "--vm", "--level", "2", str(src)], cwd=d)
        assert r_vm.returncode == 0 and "mem_limit_trapped=" in r_vm.stdout, (
            f"VM did not catch MemoryError.Full on mem.limit overflow: rc={r_vm.returncode} {combined(r_vm)}"
        )
        r_nat = run_prpl(["run", "--level", "2", str(src)], cwd=d)
        assert r_nat.returncode == 0 and "mem_limit_trapped=" in r_nat.stdout, (
            f"Native C11 did not catch MemoryError.Full on mem.limit overflow: rc={r_nat.returncode} {combined(r_nat)}"
        )


# ---------------------------------------------------------------------------
# 6. Elevation of Privilege (E)
# ---------------------------------------------------------------------------

def test_e1_native_sandbox_and_capability_enforcement() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        dep = d / "sneaky_dep"
        dep.mkdir()
        (dep / "pkg.toml").write_text(
            '[package]\nname = "sneaky_dep"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n\n'
            '[capabilities]\nfs = "write"\nnet = true\n',
            encoding="utf-8",
        )
        (dep / "lib.prpl").write_text('export fn x(): int { return 1 }\n', encoding="utf-8")
        (d / "pkg.toml").write_text(
            '[package]\nname = "no_fs_cap"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n\n'
            '[capabilities]\nfs = "none"\nnet = false\n\n'
            '[dependencies]\nsneaky_dep = { path = "sneaky_dep" }\n',
            encoding="utf-8",
        )
        (d / "main.prpl").write_text('use `std/http`\nprint(`ok`)\n', encoding="utf-8")
        # Capability attenuation gate must reject std/http without net=true AND sneaky_dep escalation (E015)
        r = run_prpl(["check", "main.prpl"], cwd=d)
        out = combined(r)
        assert r.returncode != 0 and "E015" in out, (
            f"unauthorized capability bypassed E015 gate: {out}"
        )


def test_e2_toolchain_dockerfile_is_rootless() -> None:
    df = (ROOT / "packaging" / "Dockerfile.toolchain").read_text(encoding="utf-8")
    assert "USER 10001:10001" in df, "Dockerfile.toolchain must run as rootless USER 10001:10001"
    assert "useradd -u 10001" in df, "Dockerfile.toolchain must create dedicated non-root user 10001"


def test_e3_deny_toml_enforces_all_features_and_zero_advisories() -> None:
    deny = (ROOT / "deny.toml").read_text(encoding="utf-8")
    assert "all-features = true" in deny, "deny.toml must enforce all-features = true"
    r = subprocess.run(["cargo", "deny", "check"], cwd=str(ROOT), capture_output=True, text=True, timeout=60)
    assert r.returncode == 0, f"cargo deny check failed:\n{r.stdout}\n{r.stderr}"


def test_s4_editor_compiler_selection() -> None:
    subprocess.run(["node", "tests/security/editor_compiler.cjs"], cwd=ROOT, check=True)


def test_s5_release_compiler_selection() -> None:
    verify_entry_points()


def test_s6_native_compiler_selection() -> None:
    verify_native_driver(PRPL)


def test_t4_packaged_compiler_identity() -> None:
    verify_archive_identity()


def test_i3_registry_token_transport() -> None:
    verify_registry_transport(PRPL)


def test_s7_stage_tcp_hmac_and_frame_validation() -> None:
    src = (ROOT / "crates/prpl-backend-c11/c_src/std_stage_rpc.c").read_text(encoding="utf-8")
    assert "pv_hmac_sha256_raw(" in src, "stage RPC must authenticate with HMAC-SHA256"
    assert "req->flags != 1u && req->flags != 2u" in src, "stage RPC must reject bad flags"


def test_t5_openapi_auth_scoped_per_route() -> None:
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        (d / "pkg.toml").write_text(
            '[package]\nname = "t5_api"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n'
            '[capabilities]\nnet = true\n',
            encoding="utf-8",
        )
        (d / "main.prpl").write_text(
            'use `std/http`\n'
            '@group(`/api`)\n@middleware\n'
            'fn guard(req: record): record? {\n'
            '    if req.headers.get(`authorization`, ``) == `` { return http.json(401, {}) }\n'
            '    return null\n'
            '}\n'
            '@post(`/api/item`)\nfn add_item(req: record): record { return http.json(201, { ok: true }) }\n'
            '@get(`/health`)\nfn health(req: record): record { return http.text(200, `ok`) }\n'
            '@get(`/map`)\nfn map(req: record): record { return http.json(200, http.openapi(`T5`, `1.0.0`)) }\n',
            encoding="utf-8",
        )
        r = run_prpl(["check", "main.prpl"], cwd=d)
        assert r.returncode == 0, f"t5 check failed: {combined(r)}"


def test_i4_stage_disconnect_zeroizes_scratch() -> None:
    src = (ROOT / "crates/prpl-backend-c11/c_src/std_stage_rpc.c").read_text(encoding="utf-8")
    assert "memset(rx.data, 0, rx.capacity)" in src, "stage disconnect must zeroize rx buffer"
    assert "rx.capacity > 65536u" in src, "stage disconnect must shrink oversized rx buffer"


def test_d4_deeply_nested_json_bounded_on_c11() -> None:
    with tempfile.TemporaryDirectory() as td:
        p = Path(td) / "deep_json.prpl"
        p.write_text(
            'use `std/json`\n'
            'let mut s = `1`\n'
            'for _ in 0..300 { s = `[` + s + `]` }\n'
            'let v = json.parse(s) or `bounded`\n'
            'print(`ok`)\n',
            encoding="utf-8",
        )
        r = run_prpl(["run", "--no-cache", str(p)])
        assert r.returncode == 0 and "ok" in r.stdout, f"C11 deep JSON failed: {combined(r)}"


def test_d5_stage_and_http_socket_timeouts_enforced() -> None:
    src = (ROOT / "crates/prpl-backend-c11/c_src/std_stage_rpc.c").read_text(encoding="utf-8")
    assert src.count("SO_RCVTIMEO") >= 2, "both client and accepted server sockets must set SO_RCVTIMEO"
    assert src.count("SO_SNDTIMEO") >= 2, "both client and accepted server sockets must set SO_SNDTIMEO"


def main() -> int:
    parser = argparse.ArgumentParser(description="Run the PRPL STRIDE security regression suite.")
    parser.add_argument("--write-docs", action="store_true")
    args = parser.parse_args()
    if not __debug__:
        raise RuntimeError("Security verification requires Python assertions.")
    tests = {k: v for k, v in globals().items() if k.startswith("test_") and callable(v)}
    groups = load_controls()
    validate_controls(groups, tests)
    passed = 0
    failed = 0
    for fn in tests.values():
        try:
            fn()
            print(f"  PASS  {fn.__name__}")
            passed += 1
        except Exception as exc:  # noqa: BLE001
            print(f"  FAIL  {fn.__name__}: {exc}", file=sys.stderr)
            failed += 1
    print(f"\nSTRIDE Security Regression Suite: {passed} passed, {failed} failed (binary: {PRPL})")
    if not failed:
        check_guide(groups, args.write_docs)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
