"""Section 20 Track 4 (20.9 & 20.12): Toolchain/gate hygiene & target matrix assurance."""

from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SIMPLE_SRC = "fn answer(): int {\n    return 42\n}\nprint(answer())\n"
GPU_SRC = "@gpu\nfn step(x: int): int {\n    return x * 3 + 5\n}\n"
MCU_SRC = "fn pulse(x: int): int {\n    return x + 1\n}\nprint(pulse(1))\n"


def resolve_cli() -> Path:
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv.pop(1)).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


CLI = resolve_cli()


def run_cli(*args, cwd=None, env=None, cli=None):
    exe = str(cli or CLI)
    return subprocess.run(
        [exe, *(str(a) for a in args)],
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        timeout=90,
    )


def parse_custom_sections(wasm: bytes) -> dict[str, bytes]:
    sections = {}
    offset = 8
    while offset < len(wasm):
        sec_id = wasm[offset]
        offset += 1
        sec_len, offset = _uleb128(wasm, offset)
        end = offset + sec_len
        if sec_id == 0:
            name_len, pos = _uleb128(wasm, offset)
            name = wasm[pos : pos + name_len].decode("utf-8", errors="replace")
            sections[name] = wasm[pos + name_len : end]
        offset = end
    return sections


def _uleb128(data: bytes, offset: int) -> tuple[int, int]:
    value, shift = 0, 0
    while True:
        byte = data[offset]
        offset += 1
        value |= (byte & 0x7F) << shift
        if (byte & 0x80) == 0:
            return value, offset
        shift += 7


class ToolchainGateHygieneTests(unittest.TestCase):
    """Task 20.9: Backend/target precedence, fmt unreadable subtrees, spell config & empty scans."""

    def test_backend_target_precedence_rejects_conflicts(self):
        with tempfile.TemporaryDirectory() as work:
            prog = Path(work) / "app.prpl"
            prog.write_text(SIMPLE_SRC, encoding="utf-8")
            conflicts = [
                ("--target", "wasm32-wasip2", "--backend", "wasm-lite"),
                ("--target", "wasm32-wasip1", "--backend", "gpu"),
                ("--target", "wasm32-wasip1", "--backend", "c11"),
                ("--target", "wasm32-unknown-unknown", "--backend", "wasm-lite"),
                ("--target", "x86_64-linux-gnu", "--backend", "gpu"),
                ("--target", "x86_64-linux-gnu", "--backend", "wasm-lite"),
                ("--mcu", "stm32f4", "--backend", "gpu"),
                ("--target", "wasm32-wasip1", "--mcu", "stm32f4"),
            ]
            for idx, flags in enumerate(conflicts):
                with self.subTest(flags=flags):
                    out = Path(work) / f"bad_{idx}.out"
                    res = run_cli("build", *flags, prog, "-o", out)
                    self.assertEqual(res.returncode, 3, res)
                    self.assertFalse(out.exists(), f"should not emit output for {flags}")

    def test_fmt_rejects_unreadable_subtree_and_recovers(self):
        if os.geteuid() == 0:
            self.skipTest("root bypasses chmod 000 directory permissions")
        with tempfile.TemporaryDirectory() as work:
            base = Path(work)
            (base / "ok.prpl").write_text(SIMPLE_SRC, encoding="utf-8")
            locked = base / "locked"
            locked.mkdir()
            (locked / "hidden.prpl").write_text(SIMPLE_SRC, encoding="utf-8")
            locked.chmod(0o000)
            try:
                res_check = run_cli("fmt", "--check", base)
                self.assertEqual(res_check.returncode, 3, res_check)
                self.assertTrue(res_check.stderr.strip())
                res_write = run_cli("fmt", base)
                self.assertEqual(res_write.returncode, 3, res_write)
            finally:
                locked.chmod(0o755)
            recovered = run_cli("fmt", "--check", base)
            self.assertEqual(recovered.returncode, 0, recovered.stderr)

    def test_spell_config_absent_malformed_and_empty_scan(self):
        with tempfile.TemporaryDirectory() as work:
            base = Path(work)
            empty_dir = base / "empty"
            empty_dir.mkdir()
            empty_res = run_cli("spell", "--json", empty_dir)
            self.assertEqual(empty_res.returncode, 0, empty_res.stderr)
            payload = json.loads(empty_res.stdout)
            self.assertEqual(payload["files_checked"], 0)
            self.assertEqual(payload["issues"], [])

            pkg = base / "proj"
            pkg.mkdir()
            (pkg / "clean.prpl").write_text(SIMPLE_SRC, encoding="utf-8")
            absent_res = run_cli("spell", "--check", pkg)
            self.assertEqual(absent_res.returncode, 0, absent_res.stderr)

            manifest = pkg / "pkg.toml"
            manifest.write_text("[spell\nbroken = true\n", encoding="utf-8")
            bad_toml = run_cli("spell", "--check", pkg)
            self.assertEqual(bad_toml.returncode, 3, bad_toml)
            self.assertTrue(bad_toml.stderr.strip())

            manifest.write_text('[spell]\nenabled = "not-a-bool"\n', encoding="utf-8")
            bad_type = run_cli("spell", "--check", pkg)
            self.assertEqual(bad_type.returncode, 3, bad_type)
            self.assertTrue(bad_type.stderr.strip())

            manifest.write_text("[spell]\nenabled = true\n", encoding="utf-8")
            recovered = run_cli("spell", "--check", pkg)
            self.assertEqual(recovered.returncode, 0, recovered.stderr)


class TargetMatrixAssuranceTests(unittest.TestCase):
    """Task 20.12: LLVM vs C11, cache identity, WASM P2 vs P1 vs lite/browser, MCU & GPU."""

    def test_llvm_vs_c11_distinct_emission_and_cache_identity(self):
        with tempfile.TemporaryDirectory() as work:
            base = Path(work)
            prog = base / "app.prpl"
            prog.write_text(SIMPLE_SRC, encoding="utf-8")
            c11_bin = base / "app_c11"
            llvm_bin = base / "app_llvm"
            cache_dir = base / "xdg_cache"
            env = {**os.environ, "XDG_CACHE_HOME": str(cache_dir)}
            env.pop("PRPL_NO_CACHE", None)

            r_c11 = run_cli("build", "--backend", "c11", prog, "-o", c11_bin, env=env)
            self.assertEqual(r_c11.returncode, 0, r_c11.stderr)
            r_llvm = run_cli("build", "--backend", "llvm", "--no-lto", prog, "-o", llvm_bin, env=env)
            self.assertEqual(r_llvm.returncode, 0, r_llvm.stderr)
            self.assertIn("Tier-2 LLVM binary", r_llvm.stdout)

            self.assertEqual(subprocess.check_output([str(c11_bin)], text=True), "42\n")
            self.assertEqual(subprocess.check_output([str(llvm_bin)], text=True), "42\n")
            self.assertNotEqual(
                sha256(c11_bin.read_bytes()).hexdigest(),
                sha256(llvm_bin.read_bytes()).hexdigest(),
            )

            cas = cache_dir / "prpl" / "cas"
            bins_after_first = sorted(p.name for p in cas.glob("*.bin"))
            self.assertGreaterEqual(len(bins_after_first), 1)

            r_hit = run_cli("build", "--backend", "llvm", "--no-lto", prog, "-o", base / "hit", env=env)
            self.assertEqual(r_hit.returncode, 0, r_hit.stderr)
            self.assertEqual(sorted(p.name for p in cas.glob("*.bin")), bins_after_first)

            alt_cli = base / "prpl_alt"
            shutil.copy2(CLI, alt_cli)
            with alt_cli.open("ab") as fh:
                fh.write(b"\x00")
            alt_cli.chmod(0o755)
            r_alt = run_cli("build", "--backend", "llvm", "--no-lto", prog, "-o", base / "alt", env=env, cli=alt_cli)
            self.assertEqual(r_alt.returncode, 0, r_alt.stderr)
            bins_after_alt = sorted(p.name for p in cas.glob("*.bin"))
            self.assertGreater(len(bins_after_alt), len(bins_after_first))

    def test_wasi_p2_component_vs_p1_and_wasm_lite_vs_browser(self):
        with tempfile.TemporaryDirectory() as work:
            base = Path(work)
            prog = base / "wasm_app.prpl"
            prog.write_text(SIMPLE_SRC, encoding="utf-8")
            p1 = base / "p1.wasm"
            p2 = base / "p2.wasm"
            browser = base / "browser.wasm"
            lite = base / "lite.wasm"

            for args, out in [
                (("--target", "wasm32-wasip1"), p1),
                (("--target", "wasm32-wasip2"), p2),
                (("--target", "wasm32-unknown-unknown"), browser),
                (("--backend", "wasm-lite"), lite),
            ]:
                res = run_cli("build", *args, prog, "-o", out)
                self.assertEqual(res.returncode, 0, f"{args}: {res.stderr}")

            p1_bytes, p2_bytes = p1.read_bytes(), p2.read_bytes()
            browser_bytes, lite_bytes = browser.read_bytes(), lite.read_bytes()
            self.assertTrue(p1_bytes.startswith(b"\x00asm\x01\x00\x00\x00"))
            self.assertTrue(p2_bytes.startswith(b"\x00asm\x0d\x00\x01\x00"))
            self.assertNotEqual(p1_bytes[:8], p2_bytes[:8])
            self.assertTrue(browser_bytes.startswith(b"\x00asm\x01\x00\x00\x00"))
            self.assertTrue(lite_bytes.startswith(b"\x00asm\x01\x00\x00\x00"))
            self.assertNotEqual(lite_bytes, browser_bytes)
            self.assertEqual(parse_custom_sections(lite_bytes).get("prpl.backend"), b"wasm-lite")
            self.assertIsNone(parse_custom_sections(browser_bytes).get("prpl.backend"))

            # Manifest build.backend = "wasm-lite" must not substitute P1 for --target wasm32-wasip2
            (base / "pkg.toml").write_text('[build]\nbackend = "wasm-lite"\n', encoding="utf-8")
            p2_manifest = base / "p2_manifest.wasm"
            r_p2m = run_cli("build", "--target", "wasm32-wasip2", prog, "-o", p2_manifest)
            self.assertEqual(r_p2m.returncode, 0, r_p2m.stderr)
            self.assertTrue(p2_manifest.read_bytes().startswith(b"\x00asm\x0d\x00\x01\x00"))

    def test_mcu_board_conflict_and_gpu_shader_limits(self):
        with tempfile.TemporaryDirectory() as work:
            base = Path(work)
            board = (ROOT / "boards" / "esp32c61_devkitc1_v2.toml").resolve()
            mcu_dir = base / "mcu"
            mcu_dir.mkdir()
            (mcu_dir / "pkg.toml").write_text(
                f'[package]\nname = "mcu_gate"\nversion = "0.1.0"\n\n'
                f'[build]\nboard = "{board}"\n\n'
                f'[memory]\nsupported = ["fixed_slab"]\npreferred = "fixed_slab"\n',
                encoding="utf-8",
            )
            mcu_src = mcu_dir / "main.prpl"
            mcu_src.write_text(MCU_SRC, encoding="utf-8")
            conflict = run_cli("build", "--mcu", "stm32f4", "--emit-c", mcu_src)
            self.assertEqual(conflict.returncode, 3, conflict)
            self.assertIn("conflicts with this board", conflict.stderr)
            matched = run_cli("build", "--mcu", "esp32c61", "--emit-c", mcu_src)
            self.assertEqual(matched.returncode, 0, matched.stderr)

            gpu_src = base / "kernel.prpl"
            gpu_src.write_text(GPU_SRC, encoding="utf-8")
            spv = base / "kernel.spv"
            r_spv = run_cli("build", "--level", "3", "--backend", "gpu", "--gpu-format", "spirv", gpu_src, "-o", spv)
            self.assertEqual(r_spv.returncode, 0, r_spv.stderr)
            self.assertEqual(spv.read_bytes()[:4], b"\x03\x02\x23\x07")

            for bad_args in [
                ("--gpu-format", "spirv", "--arch", "sm_80"),
                ("--gpu-format", "ptx", "--arch", "sm_999"),
                ("--gpu-format", "bogus"),
            ]:
                r_bad = run_cli("build", "--level", "3", "--backend", "gpu", *bad_args, gpu_src)
                self.assertEqual(r_bad.returncode, 3, f"{bad_args}: {r_bad}")

            bad_gpu = base / "bad_kernel.prpl"
            bad_gpu.write_text("@gpu\nfn bad(i: int, j: int): int {\n    return j * 2 + 1\n}\n", encoding="utf-8")
            r_unsup = run_cli("build", "--level", "3", "--backend", "gpu", "--gpu-format", "spirv", bad_gpu)
            self.assertEqual(r_unsup.returncode, 3, r_unsup)
            self.assertIn("E022", r_unsup.stderr)


if __name__ == "__main__":
    unittest.main()
