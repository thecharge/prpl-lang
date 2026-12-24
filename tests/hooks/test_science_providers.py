"""Linux release boundary for hosted numerical runtimes and optimizer comparisons."""

from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest


CLI = Path(sys.argv.pop(1)).resolve()
FIXTURES = Path("tests/language/modules").resolve()
STDLIB = {"prpl-constants", "prpl-diag", "serde", "serde_json", "serde_yaml_ng", "libm", "csv"}
LIBM = "b6d2cec3eae94f9f509c767b45932f1ada8350c4bdb85af2fcab4a3c14807981"
DYNAMIC = {"c11": set(), "llvm": {"libc.so.6", "libm.so.6"}}


def run(*args, cwd=None):
    return subprocess.check_output(args, cwd=cwd, text=True, timeout=120,
                                   env={**os.environ, "LC_ALL": "C"})


def check_binary(path, backend):
    dynamic = run("readelf", "--wide", "-d", path)
    names = re.findall(r"\(NEEDED\).*?\[([^\]]+)\]", dynamic)
    if len(names) != dynamic.count("(NEEDED)"):
        raise ValueError("unreadable dependency")
    unexpected = set(names) - DYNAMIC[backend]
    if unexpected:
        raise ValueError(f"{backend} linked undeclared dependencies {sorted(unexpected)}")
    if any(tag in dynamic for tag in ("(RPATH)", "(RUNPATH)", "(FILTER)", "(AUXILIARY)")):
        raise ValueError("unexpected loader configuration")
    return sorted(names)


class Providers(unittest.TestCase):
    def notice(self, path, digest):
        self.assertEqual(sha256(path.read_bytes()).hexdigest(), digest, path)

    def test_vm(self):
        lock = tomllib.loads(Path("Cargo.lock").read_text())
        packages = [p for p in lock["package"] if p["name"] == "libm"]
        self.assertEqual([(p["version"], p["checksum"]) for p in packages], [("0.2.16", LIBM)])
        metadata = json.loads(run("cargo", "metadata", "--locked", "--offline",
                                  "--filter-platform", "x86_64-unknown-linux-gnu",
                                  "--format-version", "1"))
        packages = {p["name"]: p for p in metadata["packages"]}
        std = packages["prpl-stdlib"]
        self.assertEqual({d["name"] for d in std["dependencies"] if d["kind"] != "dev"}, STDLIB)
        self.assertEqual((std["license"], packages["libm"]["license"]), ("MIT", "MIT"))
        self.notice(Path("LICENSE"), "a796e95ee24bb2d78b9e6f325babe060393897094ac164cefbc0b9b9b4a929e4")
        libm = Path(packages["libm"]["manifest_path"]).parent
        self.notice(libm / "LICENSE.txt", "3823dda7cf046602f4b4e77ec8e227863dc4736037cc85bb33d9f19febe16bb7")

    def test_native_toolchain(self):
        env = json.loads(run("zig", "env"))
        self.assertEqual(env["version"], "0.14.0")
        root = Path(env["lib_dir"])
        musl = root / "libc/musl"
        self.assertEqual((musl / "src/internal/version.h").read_text().strip(), '#define VERSION "1.2.5"')
        self.notice(root.parent / "LICENSE", "5c537d6853e005298a285d508cff9ac7192cea23576c840d485b2b586a7ff177")
        self.notice(musl / "COPYRIGHT", "f9bc4423732350eb0b3f7ed7e91d530298476f8fec0c6c427a1c04ade22655af")

    def test_runtime(self):
        with tempfile.TemporaryDirectory() as work:
            exe = Path(work) / "sample"
            src = Path(work) / "sample.c"
            src.write_text("int main(void) { return 0; }\n")
            control = Path(work) / "control"
            run("cc", "-shared", "-fPIC", src, "-o", Path(work) / "libprobe.so")
            run("cc", src, "-L", work, "-Wl,--no-as-needed", "-lprobe", "-o", control)
            for backend in DYNAMIC:
                with self.assertRaisesRegex(ValueError, "libprobe"):
                    check_binary(control, backend)
                for module in ("array", "math", "plot", "optimize", "integrate", "ndimage", "spatial", "sparse", "interpolate", "linalg", "fft", "signal", "stats"):
                    with self.subTest(module=module, backend=backend):
                        program = FIXTURES / (module + ".prpl")
                        run(CLI, "build", "--level", "2", "--backend", backend,
                            "--optimize", program, "-o", exe, cwd=work)
                        print(module, backend, check_binary(exe, backend))
                        self.assertTrue(run(exe, cwd=work).strip())


if __name__ == "__main__":
    unittest.main()
