"""Build the changed hosted C runtime once, then isolate named behavioral mutants."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import time

import arm_runtime_mutations as arm

ROOT = Path(__file__).resolve().parents[1]
BACKEND = ROOT / "crates/prpl-backend-c11"
COMMON = BACKEND / "tests/common"
SRC = BACKEND / "c_src"
PROGRAM = """use `std/sort`
use `std/search`
use `std/regex`
print(sort.argsort([3.0, 1.0, 1.0]))
print(search.binary([1, 2, 3], 2))
print(regex.is_match(`item-[0-9]+`, `item-42`))
"""
SELECTION = r"""
#include <stdio.h>
#include <stdatomic.h>
static unsigned selected_mutation;
static atomic_uint site_seen;
static int mutation_hit(unsigned id) {
    if (selected_mutation != id)
        return 0;
    if (!atomic_exchange(&site_seen, 1u)) {
        fprintf(stderr, "HIT:%u\n", id);
        fflush(stderr);
    }
    return 1;
}
"""
DATA = "zero\r\nαβ\nthird\nlast"
LINES = "zero\nαβ\nthird\nlast\n"
# file, unique source context, original expression, mutant, control. Inactive branches evaluate once.
# Every edit is constrained to one occurrence on the indicated runtime source line.
SITES = [
    ("arena_scope", '    prpl_unwind_scopes = prpl_rollback_scopes_to;', "prpl_rollback_scopes_to", "0", "scope"),
    ("arena_scope", '    prpl_active_scope_ptr = scope;', " scope;", "NULL", "scope"),
    ("promote", '    copy->shared = true;', "true", "false", "ownership"),
    ("promote", '    prpl_active_scope_ptr = prpl_current_scope;', "prpl_current_scope", "NULL", "scope"),
    ("rt_core", '            v.data[i] = val;', "val;", "0", "fill"),
    ("rt_core", '    frame->scope = prpl_active_scope_ptr;', "prpl_active_scope_ptr", "NULL", "scope"),
    ("rt_core", '    if (prpl_unwind_scopes)', "prpl_unwind_scopes", "0", "scope"),
    ("rt_ops", "        size_t trim_n = (n > 0 && p[n - 1] == '\\r') ? (n - 1) : n;", "(n - 1)", "n", "text"),
    ("rt_values", '    if (n == 0)', "n == 0", "0", "text"),
    ("rt_values", '        bytes[i] = (int8_t)pv_at(list, i).as.i;', "pv_at(list, i).as.i", "0", "ownership"),
    ("rt_values", '    *list = (prpl_vlist_t){.signed_bytes = bytes, .len = len, .shared = true};', "true", "false", "ownership"),
    ("host_files", '    prpl_file_lines_frame_t frame = {.node = &node, .lcap = 256, .remaining = -1};', "-1", "0", "stdin"),
    ("file_window", '    prpl_fault(PRPL_CODE_F005, PRPL_MSG_CANNOT_READ_FILE, 0);', "PRPL_CODE_F005", "PRPL_CODE_F008", "a"),
    ("file_window", '    } while (got < 0 && errno == EINTR);', "errno == EINTR", "errno == EAGAIN", "i"),
    ("file_window", '            size_t skip = (size_t)((const char *)nl - r->buf) + 1u;', "1u", "0u", "i"),
    ("file_window", '    return bounded && (total <= 0 || shard < 0 || shard >= total);', "shard >= total", "shard > total", "shards"),
    ("std_regex_engine", '        prog->lit_at_start = at_start;', "at_start;", "true", "regex"),
    ("regex_match", '        *end = pos;', "pos;", "pos - 1", "regex"),
    ("std_search", '            base += (base[half] < target) ? half : 0;', "base[half] < target", "base[half] <= target", "search"),
    ("std_search", '            base += (base[half] <= target) ? half : 0;', "base[half] <= target", "base[half] < target", "search"),
    ("std_search", '    return (idx < xs.len && prpl_uvec_i64_get(xs, idx) == target) ? idx : -1;', "prpl_uvec_i64_get(xs, idx) == target", "prpl_uvec_i64_get(xs, idx) != target", "search"),
    ("std_search", '        if (prpl_cmp_f64_total(xs.data[mid], target) < 0)', "prpl_cmp_f64_total(xs.data[mid], target) < 0",
     "prpl_cmp_f64_total(xs.data[mid], target) <= 0", "search"),
    ("std_search", '        if (prpl_cmp_f64_total(xs.data[mid], target) <= 0)', "prpl_cmp_f64_total(xs.data[mid], target) <= 0",
     "prpl_cmp_f64_total(xs.data[mid], target) < 0", "search"),
    ("std_sort", '    if (parallel && n >= 65536) {', "n >= 65536", "n > 65536", "r"),
    ("std_sort", '        out.data[i] = buf[xs.len - 1 - i];', "xs.len - 1 - i", "i", "sort"),
    ("std_sort", '        if (prpl_uvec_i64_get(xs, i) < prpl_uvec_i64_get(xs, i - 1))', "prpl_uvec_i64_get(xs, i) < prpl_uvec_i64_get(xs, i - 1)", "prpl_uvec_i64_get(xs, i) <= prpl_uvec_i64_get(xs, i - 1)", "sort"),
    ("std_sort", '        if (va < vb || (va == vb && idx[i] <= idx[j]))', "idx[i] <= idx[j]", "idx[i] > idx[j]", "sort"),
    ("std_sort", '        int c = prpl_cmp_f64_total(vals[idx[i]], vals[idx[j]]);\n        if (c < 0 || (c == 0 && idx[i] <= idx[j]))', "idx[i] <= idx[j]", "idx[i] > idx[j]", "sort"),
    ("std_sort", '    if (!tmp) {\n        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);', "PRPL_CODE_F008", "PRPL_CODE_F005", "m"),
]
CONTROLS = {
    "r": "radix threshold, barrier and partial worker recovery",
    "f": "compiled PRPL sort, search and regex",
    "m": "float argsort allocation fault",
    "a": "shard alignment I/O fault",
    "e": "shard refill I/O fault",
    "s": "stream I/O fault",
    "i": "interrupted read, CRLF and shard ownership",
    "shards": "exclusive shard upper bound",
    "scope": "nested unwind and parent restoration",
    "ownership": "shared list promotion and signed byte narrowing",
    "fill": "signed fill and negative length",
    "text": "empty view, blank line and CRLF",
    "stdin": "unbounded standard input",
    "regex": "unanchored prefix, span and recovery",
    "sort": "stable indices, descending top-k and duplicate keys",
    "search": "integer and float duplicate boundaries",
    "lanes": "first and absent SIMD lane",
}
# Exit status, exact stdout, required stderr token. Direct C controls use status 91.
BASE = {"m": (2, "", "F008"), "a": (2, "", "F005"), "e": (2, "", "F005"),
        "s": (2, "", "F005"), "i": (0, LINES, ""), "f": (0, "[1, 2, 0]\n1\ntrue\n", "")}
FAULTS = {("file_window", 'PRPL_CODE_F005'): (2, "", "F008"), ("file_window", 'errno == EINTR'): (2, "", "F005"),
          ("file_window", '1u'): (0, "zero\nαβ\n\nthird\nlast\n", ""),
          ("std_sort", 'n >= 65536'): (14, "", ""), ("std_sort", 'PRPL_CODE_F008'): (2, "", "F005")}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def instrument(code, sites):
    sources = {}
    manifest = []
    for number, (file, anchor, token, replacement, control) in enumerate(sites, 1):
        path = SRC / (file + ".c")
        if file not in sources:
            raw = path.read_text()
            if code.count(raw) != 1:
                raise ValueError(f"{path} missing, duplicate or stale in emitted C")
            sources[file] = raw, raw.splitlines(keepends=True)
        raw, lines = sources[file]
        marker = "\n" + anchor + "\n"
        source = "\n" + raw
        if source.count(marker) != 1:
            raise ValueError(f"Missing or ambiguous source context in {file}")
        line = source[:source.index(marker) + len(marker) - 1].count("\n")
        current = lines[line - 1]
        if current.count(token) != 1:
            raise ValueError(f"Stale mutation site {file}:{line} {token!r}")
        expr = token.removesuffix(";").strip()
        branch = f"(mutation_hit({number}) ? ({replacement}) : ({expr}))"
        lines[line - 1] = current.replace(token, token.replace(expr, branch))
        manifest.append(dict(id=number, file=file + ".c", line=line, original=expr,
                             replacement=replacement, control=control, source=digest(raw.encode())))
    for raw, lines in sources.values():
        code = code.replace(raw, "".join(lines))
    return code, manifest


def build(cli, work, sites, report):
    source = work / "controls.prpl"
    source.write_text(PROGRAM)
    generated = work / "runtime.c"
    subprocess.run([cli, "build", "--level", "2", "--emit-c", source, "-o", generated],
                   cwd=work, timeout=60, check=True)
    raw = generated.read_text()
    report["emitted"] = digest(raw.encode())
    code, report["sites"] = instrument(raw, sites)
    generated.write_text(code)
    adapter = (COMMON / "runtime_failures.c").read_text()
    entry = "int main(int argc, char **argv)"
    include = '#include "runtime.c"'
    if adapter.count(entry) != 1 or adapter.count(include) != 1:
        raise ValueError("Resource harness entry changed")
    adapter = adapter.replace(entry, "static int resource_case(int argc, char **argv)")
    adapter = adapter.replace(include, SELECTION + include)
    unit = adapter + "\n" + (COMMON / "mutation_controls.c").read_text()
    (work / "bundle.c").write_text(unit)
    report["instrumented"] = digest((unit + code).encode())
    # Match the generated C policy in cross.rs. The emitted standard library
    # contains static helpers for features the control program does not call.
    command = ["gcc", "-std=c11", "-O1", "-Wall", "-Wextra", "-Werror",
               "-Wno-unused-function", "-pthread",
               "-fsanitize=undefined", "-fno-sanitize-recover=all", "bundle.c", "-lm",
               "-o", "bundle"]
    report["command"] = command
    subprocess.run(command, cwd=work, env=dict(os.environ, TMPDIR=str(work)), check=True, timeout=120)
    report["builds"] = 1
    report["binary"] = digest((work / "bundle").read_bytes())
    return raw


def expectation(name, number, expected):
    code, stdout, token = expected
    return dict(control=name, id=number, code=code, stdout=stdout, token=token)


def campaign(cli, work, report, *, emulated=False):
    (work / "data").write_text(DATA)
    (work / "input").write_bytes(b"input\r\nlast")
    controls = [expectation(name, 0, BASE.get(name, (0, "", ""))) for name in report["controls"]]
    sites = []
    for site in report["sites"]:
        key = site["file"].removesuffix(".c"), site["original"]
        token = "CONTROL:" + site["control"] if emulated else "CONTROL:"
        sites.append(expectation(site["control"], site["id"], FAULTS.get(key, (91, "", token))))
    plan = dict(controls=controls, sites=sites, emulated=emulated)
    (work / "plan.json").write_text(json.dumps(plan, ensure_ascii=False))
    runner = work / "runtime_mutations.prpl"
    runner.write_bytes((ROOT / "scripts/runtime_mutations.prpl").read_bytes())
    report["runner"] = digest(runner.read_bytes())
    command = arm.command(cli, work, report) if emulated else [cli, "run", "--vm", "--level", "3", runner]
    run = subprocess.run(command, cwd=work, capture_output=True, text=True, timeout=180)
    if run.returncode:
        raise ValueError(f"PRPL control failure {run.stdout[-450:]} {run.stderr[-550:]}")
    verify_campaign(work, report, run.stdout, controls, sites, emulated)


def verify_campaign(work, report, output, controls, sites, emulated):
    lines = iter(output.splitlines())
    for phase, plan in [("baseline", controls), ("mutants", sites), ("recovery", controls)]:
        actual = report[phase] = []
        for wanted in plan:
            row = json.loads(next(lines, "null"))
            if not row or row.get("matched") is not True or row.get("phase") != phase or row["elapsed_ns"] <= 0:
                raise ValueError("Missing or failed PRPL control")
            if any(row[key] != wanted[key] for key in ("id", "control", "code", "stdout")):
                raise ValueError("PRPL control differs from plan")
            if emulated:
                marker = f"HIT:{wanted['id']}\n{wanted['token']}\n" if wanted["id"] else ""
                if row["stderr"] != marker:
                    raise ValueError("Unexpected QEMU control diagnostic")
            actual.append(row)
    if next(lines, None) is not None or digest((work / "bundle").read_bytes()) != report["binary"]:
        raise ValueError("Extra results or changed binary")


def arm_campaign(cli, work, raw, report):
    start = time.monotonic()
    evidence = report["arm64"] = dict(machine="aarch64", emulator="qemu-aarch64", controls=arm.CONTROLS,
                                      passed=False, builds=0, cli=report["cli"], emitted=report["emitted"])
    work.mkdir()
    try:
        code, evidence["sites"] = instrument(raw, arm.SITES)
        arm.build(work, code, SELECTION, evidence, digest)
        campaign(cli, work, evidence, emulated=True)
        evidence["passed"] = True
        report["unavailable"] = []
    finally:
        evidence["seconds"] = time.monotonic() - start


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("report", type=Path)
    args = parser.parse_args()
    cli = args.cli.resolve(strict=True)
    machine = platform.machine()
    neon = machine in ("aarch64", "arm64")
    sites = SITES + ([arm.NEON] if neon else [])
    report = dict(schema=1, machine=machine, controls=CONTROLS, passed=False, builds=0,
                  cli=digest(cli.read_bytes()), unavailable=[] if neon else [arm.NEON])
    start = time.monotonic()
    try:
        with tempfile.TemporaryDirectory(prefix="prpl-c-mut-") as temp:
            raw = build(cli, Path(temp), sites, report)
            campaign(cli, Path(temp), report)
            arm_campaign(cli, Path(temp) / "arm64", raw, report)
            if digest(cli.read_bytes()) != report["cli"]:
                raise ValueError("Compiler changed during runtime mutation checks")
            report["passed"] = True
    finally:
        report["seconds"] = time.monotonic() - start
        args.report.write_text(json.dumps(report, separators=(",", ":")) + "\n")
        print(f"C mutation bundle: {len(sites)} sites, {len(CONTROLS)} controls, "
              f"passed={report['passed']}, evidence={args.report}")


if __name__ == "__main__":
    main()
