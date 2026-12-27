"""Conservative dependency sets for local release checks. Unknown jobs always execute."""

import os
from pathlib import Path
import platform
import shutil
import subprocess

import toolchain_cache
from distribution_reuse import tools
from qualification_identity import cpu
from release_receipts import ROOT, digest, fingerprint

# Only reuse checks whose downstream consumer needs their verdict or the named files.
# Keep external services, benchmarks, publication and live installation fresh.
SHARED = (".cargo", ".config", ".agents/skills/lang-bench-360", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "crates", "runtime",
          "scripts", "tooling/standards", "tests", "examples", "docker", "packaging", "Taskfile.yml")
DOMAINS = {
    "runtime-mutations": (),
    "deep-formal": ("specs", "formal"),
    "deep-runtime-c11": ("formal",),
    "deep-embedded": ("boards",),
    "deep-fuzz-smoke": ("fuzz",),
    "deep-wasm": ("web",),
    "delivery-spelling": ("docs", "README.md", "web"),
    "differential": ("docs",),
    "language-inventory": ("web", "docs", "benchmarks", "lang-bench-360"),
    "generated-parity": ("web", "docs", "benchmarks", "lang-bench-360"),
}
FULL = {"coverage", "deep-nextest"}
VOLATILE = {"PRPL_RELEASE_ID", "PRPL_RELEASE_EVIDENCE", "PRPL_STAGE_CACHE", "TMPDIR", "TMP", "TEMP",
            "_", "SHLVL", "OLDPWD", "PRPL_TASK_TRACE_DIR", "PRPL_TASK_PARENT", "PRPL_TASK_TRACE_ID"}


def environment(compiler):
    values = {k: v for k, v in os.environ.items() if k not in VOLATILE}
    if compiler and values.get("PRPL_BIN") == str(compiler):
        values["PRPL_BIN"] = "<COMPILER>"
    return fingerprint(values)


def tracked(stage):
    if subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=all"], cwd=ROOT):
        raise ValueError("Release cache requires a clean checkout")
    paths = () if stage in FULL else (*SHARED, *DOMAINS[stage], "*.prpl")
    entries = subprocess.check_output(["git", "ls-files", "--stage", "-z", "--", *paths], cwd=ROOT)
    if not entries:
        raise ValueError("Empty stage input inventory")
    return fingerprint(os.fsdecode(entries))


def runtime(stage, compiler):
    executable = os.environ.get("PRPL_BIN")
    host = [platform.system(), platform.release(), platform.machine(), cpu(), platform.libc_ver()]
    result = tools()
    if stage == "runtime-mutations":
        for sibling in ("prpl-task", "prpl-jq"):
            result[sibling] = digest(Path(compiler).with_name(sibling))
        for tool in ("gcc", "timeout", "sh", "readelf"):
            result[tool] = digest(Path(shutil.which(tool)).resolve(strict=True))
    for name in ("cargo-fuzz", "ld", "mold", "make", "qemu-system-arm", "qemu-system-riscv32"):
        location = shutil.which(name)
        result[name] = digest(Path(location).resolve(strict=True)) if location else None
    return dict(image=toolchain_cache.resolve(), tracked=tracked(stage), tools=result, host=host, environment=environment(compiler or executable),
                selected=digest(Path(executable)) if executable else None)
