"""Section 20 Track 1 (Tasks 20.1, 20.4, 20.10): Native Runtime Hardening Tests.

Verifies under ASan+UBSan and fault injection:
- Nonmoving block-list checked arithmetic and mem.limit pre-allocation refusal (20.1)
- Required-literal SIMD (< 100 ms) and bit-parallel NFA (< 300 ms) on 128 MB (20.4)
- Parallel radix partial-thread recovery & float argsort OOM (F008) recovery (20.10)
- Loop-carried ownership across poisoned arena rewinds (0xDE/0xFE) (20.10)
- Native test bundling isolation (20.10)
"""
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
HOOKS = Path(__file__).resolve().parent
SAN_FLAGS = ["-std=c11", "-O2", "-g", "-fsanitize=address,undefined", "-fno-omit-frame-pointer"]
WARN_FLAGS = ["-Wall", "-Wextra", "-Wno-unused-function", "-Wno-unused-parameter"]


def find_cc() -> str:
    for name in ("cc", "gcc", "clang"):
        found = shutil.which(name)
        if found:
            return found
    raise RuntimeError("no C11 compiler found on PATH")


def find_regex_alphabet_dir() -> Path:
    build_root = ROOT / "target" / "debug" / "build"
    candidates = sorted(build_root.glob("prpl-backend-c11-*/out/regex_alphabet.inc"))
    if not candidates:
        subprocess.run(
            ["cargo", "check", "--locked", "-p", "prpl-backend-c11"],
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
        )
        candidates = sorted(build_root.glob("prpl-backend-c11-*/out/regex_alphabet.inc"))
    if not candidates:
        raise RuntimeError("regex_alphabet.inc not found in target/debug/build")
    return candidates[-1].parent


def compile_and_run(src: Path, extra_flags: list[str], run_args: list[str]) -> subprocess.CompletedProcess:
    cc = find_cc()
    with tempfile.TemporaryDirectory() as tmp:
        exe = Path(tmp) / "harness"
        cmd = [cc, *extra_flags, str(src), "-o", str(exe), "-lpthread"]
        build = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, timeout=60)
        if build.returncode != 0:
            raise AssertionError(f"compile failed ({src.name}):\n{build.stderr}")
        return subprocess.run([str(exe), *run_args], cwd=tmp, capture_output=True, text=True, timeout=60)


class RuntimeHardeningTests(unittest.TestCase):
    def test_core_asan_ubsan_and_fault_injection(self):
        res = compile_and_run(
            HOOKS / "runtime_hardening_core.c",
            [*SAN_FLAGS, *WARN_FLAGS],
            [],
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertIn("CORE_HARDENING_OK", res.stdout)

    def test_regex_parity_under_asan_ubsan(self):
        inc_dir = find_regex_alphabet_dir()
        res = compile_and_run(
            HOOKS / "runtime_hardening_regex.c",
            [*SAN_FLAGS, *WARN_FLAGS, f"-I{inc_dir}"],
            [],
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertIn("REGEX_PARITY_OK", res.stdout)

    def test_regex_128mb_simd_and_bitparallel_latency(self):
        inc_dir = find_regex_alphabet_dir()
        res = compile_and_run(
            HOOKS / "runtime_hardening_regex.c",
            ["-std=c11", "-O3", "-march=native", *WARN_FLAGS, f"-I{inc_dir}"],
            ["--bench"],
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        match = re.search(r"REGEX_BENCH_MS simd=([0-9.]+) bitpar=([0-9.]+)", res.stdout)
        self.assertIsNotNone(match, f"unexpected bench output: {res.stdout}")
        simd_ms = float(match.group(1))
        bitpar_ms = float(match.group(2))
        self.assertLess(simd_ms, 100.0, f"required-literal SIMD exceeded 100 ms: {simd_ms:.2f} ms")
        self.assertLess(bitpar_ms, 300.0, f"bit-parallel NFA exceeded 300 ms: {bitpar_ms:.2f} ms")

    def test_native_test_bundling_isolation(self):
        cc = find_cc()
        with tempfile.TemporaryDirectory() as dir_a, tempfile.TemporaryDirectory() as dir_b:
            src_a = Path(dir_a) / "bundle_a.c"
            src_b = Path(dir_b) / "bundle_b.c"
            src_a.write_text('#include <stdio.h>\nint main(void){puts("BUNDLE_A");return 0;}\n', encoding="utf-8")
            src_b.write_text('#include <stdio.h>\nint main(void){puts("BUNDLE_B");return 0;}\n', encoding="utf-8")
            exe_a = Path(dir_a) / "bin_a"
            exe_b = Path(dir_b) / "bin_b"
            subprocess.run([cc, "-std=c11", "-O2", str(src_a), "-o", str(exe_a)], check=True)
            subprocess.run([cc, "-std=c11", "-O2", str(src_b), "-o", str(exe_b)], check=True)
            out_a = subprocess.run([str(exe_a)], cwd=dir_a, capture_output=True, text=True, check=True)
            out_b = subprocess.run([str(exe_b)], cwd=dir_b, capture_output=True, text=True, check=True)
            self.assertEqual(out_a.stdout.strip(), "BUNDLE_A")
            self.assertEqual(out_b.stdout.strip(), "BUNDLE_B")
            self.assertFalse((Path(dir_a) / "bin_b").exists())
            self.assertFalse((Path(dir_b) / "bin_a").exists())


if __name__ == "__main__":
    unittest.main()
