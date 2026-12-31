"""Executable STRIDE regressions for the v1.0.0-alpha.8.9 security audit."""

from __future__ import annotations

import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def _run_cargo_test(package: str, target: str, filters: list[str] | None = None) -> None:
    cmd = ["cargo", "test", "--locked", "-p", package, "--test", target]
    if filters:
        cmd.append("--")
        cmd.extend(filters)
    res = subprocess.run(cmd, cwd=str(ROOT), capture_output=True, text=True, timeout=180)
    assert res.returncode == 0, f"{' '.join(cmd)} failed:\n{res.stdout}\n{res.stderr}"


def verify_pqc_trust_root_and_jwt_spoofing() -> None:
    """Verify PQC/HMAC trust-root downgrade and JWT claim spoofing fail closed."""
    _run_cargo_test("prpl-pkg", "pqc_signature", ["adversarial_"])
    _run_cargo_test("prpl-stdlib", "jwt_claim_spoofing")


def verify_licm_and_hdl_soundness() -> None:
    """Verify LICM impure range bounds, CSE keys, and HDL lowering soundness."""
    _run_cargo_test("prpl-opt", "licm_and_cse_soundness")
    _run_cargo_test("prpl-backend-hdl", "hdl_backend")


def verify_mcp_prove_fail_closed_and_cbom(prpl_bin: Path) -> None:
    """Verify MCP prove fails closed on Unknown and CLI emits CycloneDX 1.6 CBOM."""
    _run_cargo_test(
        "prpl-mcp",
        "security_regressions",
        [
            "tool_prove_fails_closed_on_unknown_smt_outcome",
            "format_prove_outcomes_only_accepts_proved",
        ],
    )
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        (d / "pkg.toml").write_text(
            '[package]\nname = "cbom_demo"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n',
            encoding="utf-8",
        )
        (d / "main.prpl").write_text(
            "use `std/crypto`\nlet h = crypto.sha256(`ok`)\nprint(h)\n",
            encoding="utf-8",
        )
        cbom_path = d / "cbom.json"
        res = subprocess.run(
            [str(prpl_bin), "sec", "--cbom", str(cbom_path), str(d)],
            cwd=str(d),
            capture_output=True,
            text=True,
            timeout=30,
        )
        assert res.returncode == 0, f"prpl sec --cbom failed:\n{res.stdout}\n{res.stderr}"
        doc = json.loads(cbom_path.read_text(encoding="utf-8"))
        assert doc.get("bomFormat") == "CycloneDX", f"unexpected bomFormat: {doc.get('bomFormat')}"
        assert doc.get("specVersion") == "1.6", f"unexpected specVersion: {doc.get('specVersion')}"


def verify_mcp_manifest_symlink_jail() -> None:
    """Verify MCP resources/read rejects symlinked pkg.toml escapes outside root."""
    _run_cargo_test(
        "prpl-mcp",
        "security_regressions",
        ["resources_read_manifest_rejects_symlink_escape_outside_root"],
    )


def verify_snapshot_codec_and_vm_oom_bounds() -> None:
    """Verify snapshot codec and VM seek/stdin read OOM guards reject huge sizes."""
    _run_cargo_test("prpl-query", "snapshot_codec_dos")
    _run_cargo_test(
        "prpl-vm",
        "sandbox_and_dos_security",
        ["huge_seek_and_stdin_read_bytes_fail_without_oom"],
    )


def verify_taint_sinks_os_run_and_fs_e016(prpl_bin: Path) -> None:
    """Verify tainted os.run, variable shells, pipes, and fs.* sinks trigger E016."""
    snippets = [
        "os.run(tainted, [])",
        "let sh = `sh`\nos.run(sh, [`-c`, tainted])",
        "tainted |> os.run([])",
        "fs.remove(tainted)",
        "fs.write(tainted, `ok`)",
    ]
    with tempfile.TemporaryDirectory() as td:
        d = Path(td)
        for idx, snippet in enumerate(snippets):
            src = d / f"taint_{idx}.prpl"
            src.write_text(
                f"let tainted = env(`USER_INPUT`) or `safe`\n{snippet}\n",
                encoding="utf-8",
            )
            res = subprocess.run(
                [str(prpl_bin), "sec", str(src)],
                cwd=str(d),
                capture_output=True,
                text=True,
                timeout=30,
            )
            out = f"{res.stdout}\n{res.stderr}"
            assert res.returncode != 0 and "E016" in out, (
                f"expected E016 for snippet `{snippet}`, got rc={res.returncode}:\n{out}"
            )
    _run_cargo_test("prpl-check", "adversarial_taint_security")


def verify_vm_sandbox_and_temp_file_traversal() -> None:
    """Verify VM sandbox_fs isolation and fs.temp_file path traversal rejection."""
    _run_cargo_test(
        "prpl-vm",
        "sandbox_and_dos_security",
        [
            "sandbox_fs_blocks_all_host_fs_operations",
            "sandbox_fs_blocks_os_exec_chdir_exit_and_host_env_all",
            "temp_file_rejects_path_traversal_prefixes",
        ],
    )
