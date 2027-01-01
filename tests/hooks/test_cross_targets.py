"""Real multi-architecture and multi-OS cross-compilation verification suite."""

from pathlib import Path
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import yaml

ROOT = Path(__file__).resolve().parents[2]
PRPL_BIN = Path(os.environ.get("PRPL_BIN", str(ROOT / "target/debug/prpl")))
ZIG_BIN_DIR = (
    Path(os.environ["ZIG_BIN_DIR"])
    if os.environ.get("ZIG_BIN_DIR")
    else (Path.home() / ".local/bin")
)
REQUIRE_QEMU_CLI = False
EXAMPLE_PROGRAM = ROOT / "tests/language/bit_patterns.prpl"
CROSS_BEHAVIOR_SUITE = ROOT / "tests/cross_behavior/suite.prpl"
CROSS_BEHAVIOR_32BIT = ROOT / "tests/cross_behavior/core_32bit.prpl"

# (triple, qemu_user_binary, expected_format, expected_machine, suite_path)
QEMU_BEHAVIOR_TARGETS = [
    ("aarch64-linux-musl", "qemu-aarch64", "ELF64", 183, CROSS_BEHAVIOR_SUITE),
    ("armv7-linux-musleabihf", "qemu-arm", "ELF32", 40, CROSS_BEHAVIOR_32BIT),
    ("riscv64-linux-musl", "qemu-riscv64", "ELF64", 243, CROSS_BEHAVIOR_SUITE),
]

# (triple, suffix, expected_format, expected_machine, machine_name)
LINKABLE_TARGETS = [
    ("x86_64-linux-musl", "", "ELF64", 62, "EM_X86_64"),
    ("aarch64-linux-musl", "", "ELF64", 183, "EM_AARCH64"),
    ("armv7-linux-musleabihf", "", "ELF32", 40, "EM_ARM"),
    ("riscv64-linux-musl", "", "ELF64", 243, "EM_RISCV"),
    ("x86_64-windows-gnu", ".exe", "PE32+", 0x8664, "IMAGE_FILE_MACHINE_AMD64"),
    ("aarch64-windows-gnu", ".exe", "PE32+", 0xAA64, "IMAGE_FILE_MACHINE_ARM64"),
    ("aarch64-macos", "", "Mach-O 64", 0x0100000C, "CPU_TYPE_ARM64"),
    ("x86_64-macos", "", "Mach-O 64", 0x01000007, "CPU_TYPE_X86_64"),
]

# BSD targets recognized by CrossTarget; Zig 0.14 requires an external BSD sysroot for libc.
BSD_TARGETS = [
    ("x86_64-freebsd", "ELF64", 62),
    ("aarch64-freebsd", "ELF64", 183),
    ("x86_64-netbsd", "ELF64", 62),
    ("x86_64-openbsd", "ELF64", 62),
]


def build_env():
    env = os.environ.copy()
    path_entries = env.get("PATH", "").split(os.pathsep) if env.get("PATH") else []
    if ZIG_BIN_DIR.is_dir() and str(ZIG_BIN_DIR) not in path_entries:
        env["PATH"] = os.pathsep.join([str(ZIG_BIN_DIR), *path_entries])
    return env


def require_qemu_enabled():
    env_flag = os.environ.get("PRPL_REQUIRE_QEMU", "").strip().lower()
    return REQUIRE_QEMU_CLI or env_flag in {"1", "true", "yes"}


def find_host_qemu(qemu_bin):
    for candidate in (qemu_bin, f"{qemu_bin}-static"):
        found = shutil.which(candidate)
        if found:
            return found
    return None


def preferred_toolchain_image():
    scripts_dir = str(ROOT / "scripts")
    if scripts_dir not in sys.path:
        sys.path.insert(0, scripts_dir)
    try:
        import toolchain_cache  # noqa: PLC0415

        return toolchain_cache.image_name()
    except Exception:
        return None


def find_docker_toolchain_image():
    if not shutil.which("docker"):
        return None
    try:
        res = subprocess.run(
            ["docker", "images", "prpl-ci-toolchain", "--format", "{{.Repository}}:{{.Tag}}"],
            capture_output=True,
            text=True,
            timeout=10,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if res.returncode != 0:
        return None
    images = [
        line.strip()
        for line in res.stdout.splitlines()
        if line.strip() and "<none>" not in line
    ]
    if not images:
        return None
    preferred = preferred_toolchain_image()
    if preferred and preferred in images:
        return preferred
    return images[0]


def run_with_qemu(qemu_bin, binary_path, docker_image):
    host_qemu = find_host_qemu(qemu_bin)
    if host_qemu:
        res = subprocess.run(
            [host_qemu, str(binary_path)],
            capture_output=True,
            text=True,
            timeout=30,
        )
        return res, f"host:{Path(host_qemu).name}"
    if not docker_image:
        return None, None
    mount_dir = binary_path.parent
    mount_dir.chmod(0o755)
    binary_path.chmod(0o755)
    container_qemu = f"{qemu_bin}-static"
    cmd = [
        "docker",
        "run",
        "--rm",
        "--network=none",
        "-v",
        f"{mount_dir}:{mount_dir}:ro",
        docker_image,
        container_qemu,
        str(binary_path),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    return res, f"docker:{container_qemu}"


def parse_elf_header(data):
    if len(data) < 20 or data[:4] != b"\x7fELF":
        raise ValueError("not an ELF binary")
    ei_class, ei_data, _ei_ver, ei_osabi = data[4], data[5], data[6], data[7]
    fmt = "ELF32" if ei_class == 1 else "ELF64" if ei_class == 2 else f"ELF?({ei_class})"
    endian = "<" if ei_data == 1 else ">"
    e_type, e_machine = struct.unpack_from(f"{endian}HH", data, 16)
    return {
        "format": fmt,
        "endian": "LE" if ei_data == 1 else "BE",
        "osabi": ei_osabi,
        "type": e_type,
        "machine": e_machine,
    }


def parse_pe_header(data):
    if len(data) < 0x40 or data[:2] != b"MZ":
        raise ValueError("not a PE binary (missing MZ)")
    pe_offset = struct.unpack_from("<I", data, 0x3C)[0]
    if len(data) < pe_offset + 26 or data[pe_offset : pe_offset + 4] != b"PE\x00\x00":
        raise ValueError("not a PE binary (missing PE signature)")
    machine = struct.unpack_from("<H", data, pe_offset + 4)[0]
    opt_magic = struct.unpack_from("<H", data, pe_offset + 24)[0]
    fmt = "PE32+" if opt_magic == 0x20B else "PE32" if opt_magic == 0x10B else f"PE?({opt_magic:#x})"
    return {
        "format": fmt,
        "endian": "LE",
        "osabi": "Windows",
        "machine": machine,
    }


def parse_macho_header(data):
    if len(data) < 16:
        raise ValueError("truncated Mach-O binary")
    magic, cputype, cpusubtype, filetype = struct.unpack_from("<IIII", data, 0)
    if magic != 0xFEEDFACF:
        raise ValueError(f"unexpected Mach-O magic {magic:#x}")
    return {
        "format": "Mach-O 64",
        "endian": "LE",
        "osabi": "Darwin",
        "machine": cputype,
        "cpusubtype": cpusubtype,
        "filetype": filetype,
    }


def parse_binary_header(data):
    if data[:4] == b"\x7fELF":
        return parse_elf_header(data)
    if data[:2] == b"MZ":
        return parse_pe_header(data)
    if len(data) >= 4 and struct.unpack_from("<I", data, 0)[0] == 0xFEEDFACF:
        return parse_macho_header(data)
    raise ValueError(f"unrecognized binary magic: {data[:4]!r}")


class CrossTargetTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not PRPL_BIN.is_file():
            raise unittest.SkipTest(f"PRPL binary not found at {PRPL_BIN}")
        cls.env = build_env()
        cls.temp = tempfile.TemporaryDirectory(prefix="prpl_cross_test_")
        cls.addClassCleanup(cls.temp.cleanup)
        cls.work = Path(cls.temp.name)
        cls.src = EXAMPLE_PROGRAM

    def build_target(self, triple, suffix=""):
        out = self.work / f"fib_{triple}{suffix}"
        res = subprocess.run(
            [str(PRPL_BIN), "build", "--target", triple, "-o", str(out), str(self.src)],
            env=self.env,
            capture_output=True,
            text=True,
            timeout=60,
        )
        return out, res

    def test_all_zero_sdk_cross_targets_emit_valid_binaries(self):
        rows = []
        for triple, suffix, exp_fmt, exp_machine, machine_name in LINKABLE_TARGETS:
            with self.subTest(target=triple):
                out, res = self.build_target(triple, suffix)
                self.assertEqual(res.returncode, 0, f"{triple} failed:\n{res.stderr}")
                self.assertTrue(out.is_file(), f"missing binary for {triple}")
                data = out.read_bytes()
                self.assertGreater(len(data), 0)
                hdr = parse_binary_header(data)
                self.assertEqual(hdr["format"], exp_fmt, f"{triple}: {hdr}")
                self.assertEqual(hdr["endian"], "LE", f"{triple}: {hdr}")
                self.assertEqual(hdr["machine"], exp_machine, f"{triple}: {hdr}")
                rows.append((triple, len(data), hdr["format"], f"{machine_name} ({exp_machine:#x})"))

        host_bin = self.work / "fib_x86_64-linux-musl"
        run = subprocess.run([str(host_bin)], capture_output=True, text=True, timeout=15)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(
            run.stdout.strip().splitlines(),
            ["8", "-3", "1", "-2", "-9223372036854775808", "0"],
        )

        print("\nVerified Cross-Compilation Matrix:")
        print(f"{'Target Triple':<24} {'Bytes':>10} {'Format':<12} {'Machine ID'}")
        for triple, size, fmt, mach in rows:
            print(f"{triple:<24} {size:>10} {fmt:<12} {mach}")

    def test_bsd_targets_are_recognized_by_driver(self):
        spy_dir = self.work / "zig_spy_bin"
        spy_dir.mkdir(exist_ok=True)
        spy_log = self.work / "zig_spy_argv.json"
        spy_zig = spy_dir / "zig"
        spy_zig.write_text(
            "#!/usr/bin/env python3\n"
            "import json, pathlib, sys\n"
            "args = sys.argv[1:]\n"
            f"pathlib.Path({str(spy_log)!r}).write_text(json.dumps(args), encoding='utf-8')\n"
            "if '-o' in args:\n"
            "    out = pathlib.Path(args[args.index('-o') + 1])\n"
            "    out.parent.mkdir(parents=True, exist_ok=True)\n"
            "    out.write_bytes(b'BSD_DRIVER_VERIFIED')\n"
            "sys.exit(0)\n",
            encoding="utf-8",
        )
        spy_zig.chmod(0o755)
        spy_env = dict(self.env, PRPL_NO_CACHE="1", PATH=f"{spy_dir}:{self.env.get('PATH', '')}")

        for triple, _exp_fmt, _exp_machine in BSD_TARGETS:
            with self.subTest(target=triple):
                if spy_log.exists():
                    spy_log.unlink()
                out = self.work / f"bsd_{triple}"
                res = subprocess.run(
                    [str(PRPL_BIN), "build", "--target", triple, "-o", str(out), str(self.src)],
                    env=spy_env,
                    capture_output=True,
                    text=True,
                    timeout=60,
                )
                self.assertEqual(res.returncode, 0, f"{triple} driver failed:\n{res.stderr}")
                self.assertTrue(spy_log.is_file(), f"{triple}: driver did not invoke zig")
                argv = json.loads(spy_log.read_text(encoding="utf-8"))
                self.assertEqual(argv[0], "cc", argv)
                self.assertIn("-target", argv, argv)
                self.assertEqual(argv[argv.index("-target") + 1], triple, argv)
                self.assertIn("-std=c11", argv, argv)
                self.assertIn("-lm", argv, argv)
                self.assertNotIn("-ldl", argv, argv)
                self.assertTrue(out.is_file() and out.read_bytes() == b"BSD_DRIVER_VERIFIED")

    def test_invalid_target_fails_closed(self):
        out = self.work / "fib_invalid"
        res = subprocess.run(
            [str(PRPL_BIN), "build", "--target", "bogus-unknown-os", "-o", str(out), str(self.src)],
            env=self.env,
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertNotEqual(res.returncode, 0, "invalid target must fail closed")
        self.assertFalse(out.exists(), "invalid target must not emit output file")
        self.assertTrue(res.stderr.strip(), "invalid target must report an error")

    def _run_vm_suite(self, suite_path):
        vm_run = subprocess.run(
            [str(PRPL_BIN), "run", "--vm", "--level", "2", str(suite_path)],
            env=self.env,
            capture_output=True,
            text=True,
            timeout=60,
        )
        self.assertEqual(vm_run.returncode, 0, f"VM {suite_path} failed:\n{vm_run.stderr}")
        return vm_run.stdout

    def _build_behavior_binary(self, triple, suite_path):
        out = self.work / f"behavior_{triple}"
        build = subprocess.run(
            [
                str(PRPL_BIN),
                "build",
                "--level",
                "2",
                "--target",
                triple,
                "-o",
                str(out),
                str(suite_path),
            ],
            env=self.env,
            capture_output=True,
            text=True,
            timeout=60,
        )
        self.assertEqual(build.returncode, 0, f"{triple} build failed:\n{build.stderr}")
        return out

    def _verify_qemu_target(self, target_spec, expected_stdout, docker_image):
        triple, qemu_bin, exp_fmt, exp_machine, suite_path = target_spec
        vm_ref = (
            expected_stdout
            if suite_path == CROSS_BEHAVIOR_SUITE
            else self._run_vm_suite(suite_path)
        )
        out = self._build_behavior_binary(triple, suite_path)
        hdr = parse_binary_header(out.read_bytes())
        self.assertEqual(hdr["format"], exp_fmt, f"{triple}: {hdr}")
        self.assertEqual(hdr["machine"], exp_machine, f"{triple}: {hdr}")
        qrun, backend = run_with_qemu(qemu_bin, out, docker_image)
        if qrun is None:
            return False, f"{triple} ({qemu_bin} not installed and no prpl-ci-toolchain image)"
        self.assertEqual(qrun.returncode, 0, f"{backend} failed for {triple}:\n{qrun.stderr}")
        self.assertEqual(qrun.stdout, vm_ref, f"{triple} ({backend}) != VM")
        return True, backend

    def test_cross_behavior_suite_parity_and_qemu_execution(self):
        self.assertTrue(CROSS_BEHAVIOR_SUITE.is_file(), f"missing {CROSS_BEHAVIOR_SUITE}")
        expected_stdout = self._run_vm_suite(CROSS_BEHAVIOR_SUITE)

        host_out = self._build_behavior_binary("x86_64-linux-musl", CROSS_BEHAVIOR_SUITE)
        host_run = subprocess.run([str(host_out)], capture_output=True, text=True, timeout=30)
        self.assertEqual(host_run.returncode, 0, host_run.stderr)
        self.assertEqual(host_run.stdout, expected_stdout, "x86_64-linux-musl != VM")

        docker_image = find_docker_toolchain_image()
        compile_verified = []
        qemu_executed = []
        qemu_backends = {}
        qemu_absent = []
        for target_spec in QEMU_BEHAVIOR_TARGETS:
            triple = target_spec[0]
            with self.subTest(target=triple):
                compile_verified.append(triple)
                ran, detail = self._verify_qemu_target(
                    target_spec, expected_stdout, docker_image
                )
                if ran:
                    qemu_executed.append(triple)
                    qemu_backends[triple] = detail
                else:
                    qemu_absent.append(detail)

        require_qemu = require_qemu_enabled()
        receipt = {
            "host_parity": "x86_64-linux-musl == VM",
            "mode": "require_qemu" if require_qemu else "compile_only_fallback",
            "compile_verified": compile_verified,
            "qemu_executed": qemu_executed,
            "qemu_backends": qemu_backends,
            "qemu_absent": qemu_absent,
        }
        print(f"\nCross-behavior parity receipt: {json.dumps(receipt)}")
        if require_qemu and qemu_absent:
            self.fail(
                "QEMU qualification failed (PRPL_REQUIRE_QEMU=1 / --require-qemu): "
                f"missing emulators for {qemu_absent}"
            )


class PackagingManifestTests(unittest.TestCase):
    def test_repo_manifests_and_workflow_have_zero_drift(self):
        script = ROOT / "scripts/render_package_manifests.py"
        res = subprocess.run(
            [sys.executable, str(script), "--check"],
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(res.returncode, 0, res.stderr)

        wf = yaml.safe_load((ROOT / ".github/workflows/cross-release.yml").read_text(encoding="utf-8"))
        triggers = wf.get("on", wf.get(True))
        self.assertEqual(set(triggers.keys()), {"workflow_dispatch"})
        wf_text = (ROOT / ".github/workflows/cross-release.yml").read_text(encoding="utf-8")
        for bundled in ("prpl-task", "prpl-jq", "prpl-grep", "man/prpl.1"):
            self.assertIn(bundled, wf_text)
        self.assertNotIn("publish-homebrew-tap", wf["jobs"])
        self.assertNotIn("gh release upload", wf_text)

    def test_drift_check_fails_closed_when_workflow_or_manifest_changes(self):
        script = ROOT / "scripts/render_package_manifests.py"
        with tempfile.TemporaryDirectory(prefix="prpl_drift_test_") as td:
            work = Path(td)
            render = subprocess.run(
                [
                    sys.executable,
                    str(script),
                    "--allow-placeholders",
                    "--render-workflow",
                    "--root",
                    str(work),
                ],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertEqual(render.returncode, 0, render.stderr)
            wf_out = work / ".github/workflows/cross-release.yml"
            wf_out.write_text(wf_out.read_text(encoding="utf-8") + "\n# drifted\n", encoding="utf-8")
            drifted = subprocess.run(
                [sys.executable, str(script), "--check", "--root", str(work)],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertNotEqual(drifted.returncode, 0)
            self.assertIn("DRIFT:", drifted.stderr)

    def test_render_and_validate_all_package_manifests(self):
        script = ROOT / "scripts/render_package_manifests.py"
        version = (ROOT / "VERSION").read_text(encoding="utf-8").strip()
        tag = f"v{version}"
        shas = {
            "macos-aarch64.tar.gz": "1" * 64,
            "macos-x86_64.tar.gz": "2" * 64,
            "linux-aarch64.tar.gz": "3" * 64,
            "linux-x86_64.tar.gz": "4" * 64,
            "windows-x86_64.zip": "a" * 64,
        }
        with tempfile.TemporaryDirectory(prefix="prpl_pkg_test_") as td:
            work = Path(td)
            sums = work / "SHA256SUMS.txt"
            sums.write_text(
                "\n".join(f"{digest}  prpl-{tag}-{suffix}" for suffix, digest in shas.items()) + "\n",
                encoding="utf-8",
            )
            res = subprocess.run(
                [sys.executable, str(script), "--tag", tag, "--checksums", str(sums), "--root", str(work)],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertEqual(res.returncode, 0, res.stderr)

            formula_path = work / "Formula/prpl.rb"
            formula = formula_path.read_text(encoding="utf-8")
            self.assertIn("class Prpl < Formula", formula)
            self.assertIn("livecheck do", formula)
            self.assertIn("strategy :github_releases", formula)
            self.assertIn('bin.install "prpl-task"', formula)
            self.assertIn(f'version "{version}"', formula)
            for key in ("macos-aarch64.tar.gz", "macos-x86_64.tar.gz", "linux-aarch64.tar.gz", "linux-x86_64.tar.gz"):
                self.assertIn(shas[key], formula)
            if shutil.which("ruby"):
                rb = subprocess.run(["ruby", "-c", str(formula_path)], capture_output=True, text=True)
                self.assertEqual(rb.returncode, 0, rb.stderr)

            scoop = json.loads((work / "bucket/prpl.json").read_text(encoding="utf-8"))
            self.assertEqual(scoop["version"], version)
            self.assertEqual(scoop["architecture"]["64bit"]["hash"], shas["windows-x86_64.zip"])
            self.assertEqual(
                scoop["bin"],
                ["prpl.exe", "prpl-task.exe", "prpl-jq.exe", "prpl-grep.exe"],
            )
            self.assertEqual(scoop["autoupdate"]["hash"]["url"], "$baseurl/SHA256SUMS.txt")

            winget = yaml.safe_load((work / "packaging/winget/thecharge.prpl.yaml").read_text(encoding="utf-8"))
            self.assertEqual(winget["PackageIdentifier"], "thecharge.prpl")
            self.assertEqual(winget["PackageVersion"], version)
            self.assertEqual(winget["Installers"][0]["InstallerSha256"], shas["windows-x86_64.zip"].upper())

            ps1 = (work / "packaging/windows/install.ps1").read_text(encoding="utf-8")
            self.assertIn(tag, ps1)
            self.assertIn(shas["windows-x86_64.zip"], ps1)
            self.assertIn("Get-FileHash", ps1)
            self.assertIn("SHA-256 verification required", ps1)
            self.assertNotIn('-not $ExpectedSha256.StartsWith("REPLACE_WITH_")', ps1)

            snap = yaml.safe_load((work / "packaging/snap/snapcraft.yaml").read_text(encoding="utf-8"))
            self.assertEqual(snap["name"], "prpl")
            self.assertEqual(snap["version"], version)
            self.assertEqual(snap["grade"], "devel" if "-" in version else "stable")
            self.assertEqual(snap["parts"]["prpl"]["plugin"], "dump")
            self.assertIn("prpl", snap["apps"])
            self.assertIn("prpl-task", snap["apps"])
            self.assertIn("amd64", snap["platforms"])
            self.assertIn("arm64", snap["platforms"])
            checksums = snap["parts"]["prpl"]["source-checksum"]
            self.assertIn({"on amd64": f"sha256/{shas['linux-x86_64.tar.gz']}"}, checksums)
            self.assertIn({"on arm64": f"sha256/{shas['linux-aarch64.tar.gz']}"}, checksums)

    def test_missing_checksums_fails_closed(self):
        script = ROOT / "scripts/render_package_manifests.py"
        version = (ROOT / "VERSION").read_text(encoding="utf-8").strip()
        with tempfile.TemporaryDirectory(prefix="prpl_pkg_bad_") as td:
            work = Path(td)
            sums = work / "SHA256SUMS.txt"
            sums.write_text("0" * 64 + f"  prpl-v{version}-linux-x86_64.tar.gz\n", encoding="utf-8")
            res = subprocess.run(
                [sys.executable, str(script), "--checksums", str(sums), "--out-dir", str(work / "out")],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("missing checksums", res.stderr)


if __name__ == "__main__":
    if "--require-qemu" in sys.argv:
        REQUIRE_QEMU_CLI = True
        sys.argv.remove("--require-qemu")
    unittest.main()
