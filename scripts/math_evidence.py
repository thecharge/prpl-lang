"""Qualify scalar math cells from executable reports and the frozen operation matrix."""
from collections import Counter
import csv
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from qualification_identity import identity, check
from release_receipts import ROOT, digest, encode

MATRIX = "tests/language/provider_matrix.tsv"
VECTORS = "tests/language/math/scalar.txt"
WASM = "web/pkg/prpl_wasm_web_bg.wasm"
FILES = (MATRIX, VECTORS, WASM, "web/pkg/prpl_wasm_web.js", "web/wasm-bridge.js",
         "tests/language/math/oracle.py", "tests/hooks/test_scalar_math.py", "web/test_scalar_math.mjs",
         "crates/prpl-stdlib/src/math.rs", "crates/prpl-backend-c11/c_src/std_math.c",
         "crates/prpl-backend-c11/src/emit_val/math.rs", "crates/prpl-backend-llvm/src/lib.rs",
         "crates/prpl-cli/src/commands_build/llvm.rs", "crates/prpl-cli/src/commands_build.rs",
         "crates/prpl-vm/src/builtins_rt/scalar_math.rs", "scripts/qualification_identity.py",
         "Cargo.lock", "scripts/verify_scalar_math.sh", "scripts/math_evidence.py",
         "web/test_webgpu_math.mjs","crates/prpl-backend-gpu/src/web_math.wgsl",
         "crates/prpl-backend-gpu/src/wgsl.rs","crates/prpl-backend-gpu/src/lib.rs",
         "crates/prpl-check/src/compliance/gpu.rs","crates/prpl-cli/src/commands_build/gpu.rs",
         "tests/language/math/webgpu.prpl","tests/language/math/webgpu1.prpl","tests/language/math/webgpu2.prpl")
WEB_MATH = ("abs", "copysign", "ceil", "floor", "trunc", "round_even", "sqrt", "nextafter")
TARGETS = ("Linux VM", "Linux C11", "Linux optimized C11", "Linux LLVM", "Chromium WASM")
RESULT = Path("benchmarks/scalar_math/qualified.json")


def inputs(root):
    return {path: digest(root/path) for path in FILES}


def _vector_counts(root):
    cells = Counter()
    for line in (root/VECTORS).read_text().splitlines():
        name, width, *_ = line.split()
        cells["math."+name+("_f32" if width == "32" else "")] += 1
    return cells


def counts(root):
    cells = _vector_counts(root)
    with (root/MATRIX).open() as source:
        methods = [r for r in csv.DictReader(source, delimiter="\t") if r["operation"] in cells]
    if len(methods) != 76 or len(cells) != 76 or sum(cells.values()) != 816:
        raise ValueError("Incomplete scalar corpus")
    if set(cells) != {row["operation"] for row in methods}:
        raise ValueError("Missing or repeated scalar method")
    wgsl = {"math."+name+"_f32" for name in WEB_MATH}
    for row in methods:
        gpu = "true" if row["operation"] in wgsl else "false"
        if [row[k] for k in ("native","wasm","embedded","gpu_listed")] != ["true","true","false",gpu]:
            raise ValueError("Changed scalar target declaration")
    return dict(cells)


def dispatch(compiler):
    with tempfile.TemporaryDirectory() as work:
        source = Path(work)/"gamma.prpl"
        source.write_text("use `std/math`\nprint(math.gamma(1.25), math.gamma(-1.25))\n")
        log = Path(work)/"commands"
        for name, flags in (("c11", ("native-linux-musl", "-static")), ("llvm", ("-O3","-flto","-fvectorize"))):
            output = subprocess.check_output(["strace","-f","-s","512","-e","execve","-o",log,
                compiler,"run","--level","2","--backend",name,source],text=True,timeout=120)
            commands = [s for s in log.read_text().splitlines() if '", "cc", ' in s and s.endswith(" = 0")]
            if not any(all(f'"{flag}"' in line for flag in flags) for line in commands):
                raise ValueError(f"Unverified compiler dispatch for {name}")
            if output.strip() != "0.906402477055477 3.9213334478885686":
                raise ValueError(f"Unexpected Linux gamma result for {name}")


def results(output, expected):
    if not output.splitlines():
        raise ValueError("Missing or incomplete executable report")
    browser = re.fullmatch(r"Chromium ([\d.]+) passed 816 binary32/64 scalar cases on the WASM VM\.",
                           output.splitlines()[-1])
    if not browser or output.splitlines()[:-1] != [
        f"{target} passed 816 binary32/64 scalar cases." for target in TARGETS[:-1]
    ]:
        raise ValueError("Missing or incomplete executable report")
    return {"chromium": browser.group(1), "cells": {target: expected for target in TARGETS}}


def validate_webgpu(report, expected):
    gpu = report["webgpu"]
    if (gpu["chromium"] != report["chromium"] or gpu["precision"] != "binary32"
            or gpu["fallback"] is not True or gpu["adapter"][:2] != ["google", "swiftshader"]):
        raise ValueError("Unexpected WebGPU adapter or precision")
    methods = [{"op": name, "count": 8193, "frozen": expected["math."+name+"_f32"]} for name in WEB_MATH]
    if sorted(gpu["methods"], key=lambda row: row["op"]) != sorted(methods, key=lambda row: row["op"]):
        raise ValueError("Incomplete WebGPU results")


def collect(compiler):
    before = identity(compiler, inputs(ROOT))
    if (before["host"]["os"], before["host"]["arch"]) != ("Linux","x86_64"):
        raise ValueError("Expected the Linux x86-64 qualification host")
    for asset in ("pkg/prpl_wasm_web_bg.wasm","pkg/prpl_wasm_web.js","wasm-bridge.js"):
        if digest(ROOT/"site/ide"/asset) != digest(ROOT/"web"/asset):
            raise ValueError(f"Different browser asset {asset}")
    expected = counts(ROOT)
    subprocess.run(["cargo","test","--locked","-q","-p","prpl-check","--lib",
                    "provider_matrix_matches_reviewed_operations"],check=True)
    subprocess.run(["bash","scripts/verify_scalar_math.sh",compiler],check=True)
    dispatch(compiler)
    actual = subprocess.check_output(["node","web/test_scalar_math.mjs",compiler],text=True,timeout=720)
    print(actual)
    result = results(actual, expected)
    browser = subprocess.check_output(["node","web/test_webgpu_math.mjs",compiler,"--report"],
                                      text=True, timeout=180)
    print(browser)
    result["webgpu"] = json.loads(browser.splitlines()[-1])
    validate_webgpu(result, expected)
    check(before,identity(compiler,inputs(ROOT)))
    return {**before,**result}


if __name__ == "__main__":
    import os
    os.environ["PRPL_NO_CACHE"] = "1"
    compiler = Path(sys.argv[1]).absolute()
    report = collect(compiler)
    path = Path(sys.argv[2])
    with path.open("xb") as file:
        file.write(encode(report)+b"\n")
    print(digest(path))
