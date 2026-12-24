"""Inspect the actual signed dot loop, then replay zero-import modules in Chromium."""
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

CLI = Path(sys.argv[1]).resolve()
FIXTURE = Path("tests/language/product_lanes.prpl")
C = Path("crates/prpl-backend-c11/c_src")
FLAGS = ["zig", "cc", "-O3", "-fno-inline", "-fno-vectorize", "-fno-slp-vectorize",
         "-DPRPL_ENABLE_PACKED_SIMD"]
WASM = ["-target", "wasm32-freestanding", "-DPRPL_WASM_FREESTANDING",
        "-DPRPL_WASM_NO_FS", "-DPRPL_WASM_NO_NET", "-I"+str(C),
        "-Icrates/prpl-backend-llvm/c_src", "tests/hooks/product_wasm.c"]


def run(*args):
    return subprocess.check_output(args, timeout=180, text=True)


def body(assembly, name):
    return assembly.split("\n"+name+":", 1)[1].split("\n.Lfunc_end", 1)[0]


def inspect(assembly, name, instructions):
    kernel = "pv_signed_"+name
    caller = body(assembly, "pv_signed_product")
    if not re.search(r"\b(?:b|bl|call)\s+" + kernel + r"\b", caller):
        raise ValueError(f"{kernel} unreachable")
    loop = body(assembly, kernel)
    for op in instructions:
        if not re.search(r"\s"+re.escape(op)+r"\s", loop):
            raise ValueError(f"{kernel} missing {op}")


def arm(source):
    for cpu, name, ops in [
        ("baseline", "neon", ["smull", "smull2", "sadalp", "saddlv"]),
        ("baseline+sve", "sve", ["ld1sb", "mla", "saddv", "whilelo"]),
    ]:
        asm = source.with_suffix("."+name+".s")
        run(*FLAGS, "-target", "aarch64-linux-musl", "-mcpu="+cpu, "-S", source, "-o", asm)
        inspect(asm.read_text(encoding="latin-1"), name, ops)
        print(name, ops)


def module(work, name, flag):
    args = FLAGS + WASM + ["-I"+str(work), flag]
    asm = work/(name+".s")
    run(*args, "-S", "-o", asm)
    # Assembly also contains arbitrary bytes in compiler data sections.
    text = asm.read_text(encoding="latin-1")
    if name == "scalar":
        if "i16x8." in text or "pv_signed_simd128" in text:
            raise ValueError("unexpected SIMD in baseline")
    else:
        inspect(text, "simd128", ["i16x8.extmul_low_i8x16_s", "i16x8.extmul_high_i8x16_s",
                                 "i32x4.extadd_pairwise_i16x8_s"])
    path = work/(name+".wasm")
    exports = ("dot", "prpl_main", "prpl_stdout_ptr", "prpl_stdout_len")
    run(*args, "-nostdlib", "-Wl,--no-entry", "-Wl,--export-memory",
        *["-Wl,--export="+s for s in exports], "-o", path)
    return path


def verify(work):
    source = work/"main.c"
    standard = work/"default.wasm"
    run(CLI, "build", "--level", "2", "--emit-c", FIXTURE, "-o", source)
    run(CLI, "build", "--level", "2", "--target", "wasm32-unknown-unknown", FIXTURE, "-o", standard)
    arm(source)
    scalar = module(work, "scalar", "-DPRPL_FORCE_SCALAR")
    simd = module(work, "simd128", "-msimd128")
    report = json.loads(run("node", "web/test_product_lanes.mjs", standard, scalar, simd))
    report["zig"] = run("zig", "version").strip()
    report["inputs"] = {p.name: sha256(p.read_bytes()).hexdigest() for p in
                        [CLI, FIXTURE, source, C/"portable_product.c", C/"packed_product.c",
                         Path(__file__), Path("tests/hooks/product_wasm.c"),
                         Path("web/test_product_lanes.mjs")]}
    print(json.dumps(report, separators=(",", ":")))
    if len(sys.argv) == 3:
        with Path(sys.argv[2]).open("x") as output:
            json.dump(report, output, indent=2)
            output.write("\n")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        verify(Path(folder))
