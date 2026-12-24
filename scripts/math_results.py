"""Only show reviewed, measured scalar cells for an unchanged workload."""
from hashlib import sha256
from html import escape
import json
import shutil

from math_evidence import RESULT, TARGETS, VECTORS, counts, inputs, validate_webgpu

RECEIPT = "03db1374aa0744a2742a27c470bff2bd36cfe62ad36af299b8afa6e450543c90"


def validate(root, report):
    if report["data"] != inputs(root):
        raise ValueError("Stale math source, provider, or vector")
    if set(report["cells"]) != set(TARGETS):
        raise ValueError("Missing or unexpected scalar provider")
    expected = counts(root)
    validate_webgpu(report, expected)
    for name in TARGETS:
        if report["cells"][name] != expected:
            raise ValueError(f"Unverified scalar operation for {name}")
    return expected


def verified(root):
    data = (root/RESULT).read_bytes()
    if sha256(data).hexdigest() != RECEIPT:
        raise ValueError("Unreviewed scalar receipt")
    return validate(root, json.loads(data))


def copy_results(root, destination):
    verified(root)
    folder = (destination/RESULT).parent
    folder.mkdir(exist_ok=True, parents=True)
    shutil.copyfile(root/RESULT, destination/RESULT)
    shutil.copyfile(root/VECTORS, folder/"scalar.txt")


def methods(root, cells):
    budgets = {}
    for line in (root/VECTORS).read_text().splitlines():
        name, width, budget, *_ = line.split()
        budgets[name, width] = max(budgets.get((name, width), 0), int(budget))
    rows = []
    for key in sorted(cells):
        if key.endswith("_f32"):
            continue
        name = key.removeprefix("math.")
        values = []
        for width, method in (("32", key+"_f32"), ("64",key)):
            bound = budgets[name, width]
            tolerance = "exact" if bound == 0 else f"≤ {bound} steps"
            values.append(f'<td data-field="f{width}">{cells[method]} · {tolerance}</td>')
        rows.append(f'<tr><th scope="row">{escape(name)}</th>{"".join(values)}</tr>')
    return "".join(rows)


def section(root):
    cells = verified(root)
    return f"""\
    <section class="bench-panel" id="scalar-math">
      <span class="lab-hero-eyebrow">Numerical accuracy · alpha.8 local run</span>
      <h2>Which math functions passed?</h2>
      <p>All {len(cells)} methods in <code>std/math</code> passed the same {sum(cells.values())} cases on each of five paths.
      Linux x86-64 ran the VM, C11, optimized C11 and LLVM. Chromium ran the WebAssembly VM.
      The inputs include negative zero, very small values, infinities and angles very close to odd multiples of π/2.</p>
      <p>Use <code>prpl run --backend llvm main.prpl</code> to select LLVM.
      C11 is the default without a package override. Use <code>--vm</code> for the reference interpreter.</p>
      <details>
        <summary>Compare 32-bit and 64-bit results for {len(cells)//2} operations</summary>
        <p>Each cell gives the number of cases per path and the largest allowed error for finite values.
        One step is the distance to the next representable number. We check zero signs and infinity signs separately.
        For NaN we check the classification. A case passing does not bound the error for every possible input.</p>
        <table>
          <thead><tr><th scope="col">Operation</th><th scope="col">f32</th><th scope="col">f64</th></tr></thead>
          <tbody>{methods(root, cells)}</tbody>
        </table>
      </details>
      <p>Use the plain name for 64-bit calculations and append <code>_f32</code> for 32-bit calculations.
      Freestanding targets reject this module. Linux Arm64, macOS and Windows still need native runs.</p>
      <p>Eight binary32 operations also passed 8,193 cases each on Google SwiftShader, a software WebGPU adapter.
      <a href="guides/gpu-and-embedded.html#check-binary32-math">Run the WebGPU checks</a> to inspect the shader output and compare the results.</p>
      <p><a href="benchmarks/scalar_math/qualified.json">Compiler, tool versions and scores</a> ·
      <a href="benchmarks/scalar_math/scalar.txt">MPFR cases</a> ·
      <a href="guides/stdlib-reference.html#choosing-a-precision">Choose a precision</a></p>
    </section>"""
