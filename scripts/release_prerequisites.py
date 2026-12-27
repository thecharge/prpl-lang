"""Report missing release tools before starting a compiler or mutation campaign."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from release_graph import snapshot, validate
from release_receipts import ROOT
from toolchain_cache import resolve

HOST = {
    "source": "git bash sh python3 gitleaks vale uv openspec awk mktemp mkdir readlink rm realpath",
    "Rust": "cargo rustc rustdoc rustfmt clippy-driver cargo-deny cargo-nextest",
    "mutations": "mutastic cargo-mutants taskset",
    "native": "cc c++ gcc ar cmake make mold clang-format zig strace nm setarch perl objdump readelf size",
    "HTTP": "go podman lscpu openssl",
    "frontend": "node npm npx code wasm-bindgen",
    "distribution": "docker tar gzip sha256sum strip timeout jq rg pwsh gh curl unzip dpkg-deb",
    "utilities": "basename cat chmod cmp cp cut date df dirname du env find grep head ldd ln nproc sed sort stat tail tee tr",
}
IMAGE = "zig clang python3 z3 cvc5 carcara quint alive vulkaninfo wasmtime qemu-aarch64 qemu-riscv64 qemu-arm-static qemu-riscv32-static qemu-riscv64-static clang-16 llvm-profdata-16 cbmc mull-runner"
WEB = ("web/node_modules/.bin/stryker", "web/node_modules/playwright-core/package.json",
       "web/node_modules/typescript/lib/_tsc.js", "web/node_modules/dompurify/dist/purify.min.js")


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True, timeout=30).strip()


def hip_ready():
    # Keep the same installed-tool and local extraction choices as verify_hip.sh.
    search = os.environ.get("PATH", os.defpath)
    if os.access("/usr/lib/llvm-18/bin/clang++", os.X_OK):
        search = "/usr/lib/llvm-18/bin" + os.pathsep + search
    installed = all(shutil.which(name, path=search) for name in ("clang++", "llvm-readobj", "ld.lld"))
    return installed or bool(shutil.which("apt-get") and shutil.which("dpkg-deb"))


def editor_errors():
    browser = os.environ.get("CHROME_PATH")
    paths = [browser] if browser else ["/usr/bin/" + name for name in ("google-chrome", "chromium", "chromium-browser")]
    if not any(Path(path).is_file() and os.access(path, os.X_OK) for path in paths):
        yield "Install Chromium or set CHROME_PATH"
    for path in WEB:
        if not (ROOT / path).is_file() or ("/.bin/" in path and not os.access(ROOT / path, os.X_OK)):
            yield f"Missing {path}. Run npm ci --prefix web"
    if not (os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")):
        yield "VS Code needs a graphical session"


def check_web(web):
    packages = json.loads((web / "package-lock.json").read_bytes())["packages"]
    for name in packages[""]["devDependencies"]:
        entry = "node_modules/" + name
        expected = packages[entry]["version"]
        installed = json.loads((web / entry / "package.json").read_bytes())
        if installed.get("name") != name or installed.get("version") != expected:
            raise ValueError(f"Expected {name} {expected}. Run npm ci --prefix web")


def host_errors():
    for phase, commands in HOST.items():
        absent = [name for name in commands.split() if not shutil.which(name)]
        if absent:
            yield f"{phase} needs {', '.join(absent)}"
    yield from editor_errors()
    if not hip_ready():
        yield "HIP needs clang++, llvm-readobj and ld.lld or apt-get and dpkg-deb"
    if not os.access("/usr/bin/time", os.X_OK):
        yield "Install GNU time"
    if sys.flags.optimize or os.environ.get("PRPL_SKIP_MUTANTS") == "1":
        yield "Enable assertions and all mutations"
    if os.environ.get("PRPL_EXCLUDE_TESTS") or os.environ.get("PRPL_BENCH_MODE", "all") != "all":
        yield "Full release requires every test and benchmark"


def check_coverage():
    host = output("rustc", "-vV").split("host: ")[1].splitlines()[0]
    llvm = Path(output("rustc", "--print", "sysroot")) / "lib/rustlib" / host / "bin"
    for name in ("llvm-cov", "llvm-profdata"):
        if not os.access(llvm / name, os.X_OK):
            raise ValueError(f"Missing {name}. Install llvm-tools-preview for {host}")


def check_http():
    # The HTTP gate uses a separate rootless image store and fixed CPU sets.
    if output("podman", "info", "--format", "{{.Host.Security.Rootless}} {{.Host.CgroupsVersion}}") != "true v2":
        raise ValueError("HTTP needs rootless Podman with cgroup v2")
    output("podman", "image", "inspect", "--format", "{{.Id}}", "ubuntu:24.04")
    missing = {2, 4, 6, 8, 10, 12} - os.sched_getaffinity(0)
    if missing:
        raise ValueError(f"HTTP benchmark CPUs unavailable: {sorted(missing)}")


def check_sdk():
    # Reuse the board's archive, ROM and compiler checks without building or
    # touching any device. Keep IDF environment changes inside the child.
    base = Path(os.environ.get("PRPL_C61_SDK") or ROOT / "target/c61-sdk").resolve(strict=True)
    subprocess.run([sys.executable, "-B", "-c",
                    "from pathlib import Path; import sys; from build import sdk_environment; "
                    "sdk_environment(Path(sys.argv[1]))", str(base)],
                   cwd=ROOT / "runtime/esp32c61", check=True, timeout=30)


def check_containers():
    if "name=rootless" not in json.loads(output("docker", "info", "--format", "{{json .SecurityOptions}}")):
        raise ValueError("A rootless Docker daemon is required")
    output("docker", "compose", "version")
    output("docker", "buildx", "version")
    output("docker", "image", "inspect", "ubuntu:24.04", "--format", "{{.Id}}")
    image = resolve()
    owner = os.environ.get("PRPL_RELEASE_ID", "standalone")
    output("docker", "run", "--rm", "--label", f"io.prpl.release={owner}", "--network", "none",
           "--pull", "never", image, "bash", "-ec",
           'for name; do command -v "$name" || { echo "Missing $name" >&2; exit 1; }; done\n'
           'test -r /usr/lib/mull-ir-frontend-16 || { echo "Missing Mull compiler plugin" >&2; exit 1; }',
           "verify", *IMAGE.split())


def verify():
    graph = validate(snapshot())
    issues = list(host_errors())
    if issues:
        raise ValueError("\n".join(issues))
    check_web(ROOT / "web")
    check_coverage()
    check_http()
    check_containers()
    check_sdk()
    print(f"Verified prerequisites for {len(graph['dist'])} distribution stages and {len(graph['check'])} checks.")


if __name__ == "__main__":
    try:
        verify()
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"Release prerequisites failed\n{error}")
