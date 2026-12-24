"""Check observable compiler behavior against the language fixtures."""


import json
import re


def require(condition, message):
    if not condition:
        raise ValueError(message)


def spans(lines, names, node):
    rows = [json.loads(line) for line in lines]
    require([r["name"] for r in rows] == names, "missing or extra telemetry")
    root = rows[-1]
    require(root["parent_span_id"] == "0" * 16, "root parent")
    require(len({r["span_id"] for r in rows}) == len(rows), "duplicate span")
    for row in rows:
        for key, width in [("trace_id", 32), ("span_id", 16)]:
            require(re.fullmatch(f"[0-9a-f]{{{width}}}", row[key]) and int(row[key], 16), key)
        require(row["node_id"] == node and row["transport"] == "local", "origin")
        require(row["trace_id"] == root["trace_id"], "split trace")
        require(row["duration_ns"] >= 0 and
                0 < root["start_time_unix_nano"] <= row["start_time_unix_nano"]
                <= row["end_time_unix_nano"] <= root["end_time_unix_nano"], "timing")
        if row is not root:
            require(row["parent_span_id"] == root["span_id"], "orphan span")


def check_controls(tree, headers, invoke):
    if "reject" in headers:
        source, code, rejected, accepted = headers["reject"].split()
        for cmd in [["check"], ["run", "--vm"]]:
            bad = invoke(*cmd, "--level", rejected, tree / source)
            require(bad.returncode == 3 and code in bad.stderr, "missing level gate")
            require(invoke(*cmd, "--level", accepted, tree / source).returncode == 0, "level recovery")
    if "recovery" in headers:
        clean = invoke(headers["command"], tree / headers["recovery"])
        require(clean.returncode == 0 and (clean.stdout + clean.stderr).strip() ==
                headers["recovery-output"], "recovery output differs")


def check_effects(path, original, result, invoke, headers):
    if headers.get("command") == "fmt":
        require(path.read_text() == original, "fmt --check modified input")
        body = iter(headers["canonical"])
        canonical = "".join(line if line.startswith("//") else next(body, "") + "\n"
                            for line in original.splitlines(keepends=True))
        require(next(body, None) is None and headers["canonical"], "canonical source missing or extra")
        for _ in range(2):
            require(invoke("fmt", path).returncode == 0, "fmt rewrite failed")
            require(path.read_text() == canonical, "incorrect or unstable formatter")
            check = invoke("fmt", "--check", path)
            require(check.returncode == 0 and (check.stdout + check.stderr).strip() ==
                    "canonical", "fmt --check after rewrite")
    if "expect-fault" in headers:
        require(result.stderr == headers["vm-fault"] + "\n", "VM diagnostic differs")
    if headers.get("telemetry") == "file":
        lines = (path.parent / headers["span-file"]).read_text().splitlines()
        spans(lines, headers["spans"].split(), "vm")
        require(result.stderr.splitlines() == headers["stderr"], "unexpected profile stderr")
    if headers.get("telemetry") == "stream":
        legacy, *rows = result.stderr.splitlines()
        require(json.loads(legacy) == json.loads(headers["legacy-event"]), "legacy event")
        spans(rows, headers["spans"].split(), "vm")
        require(not (path.parent / headers["span-file"]).exists(), "stream wrote file")


def compare_engines(path, vm, native, headers):
    require(vm.returncode == native.returncode, "native exit differs")
    require(vm.stdout == native.stdout, "native stdout differs")
    if headers.get("telemetry") == "stream":
        spans(native.stderr.splitlines(), headers["spans"].split(), "local")
        require(not (path.parent / headers["span-file"]).exists(), "native stream wrote file")
        return "OTLP"
    if "native-spans" in headers:
        require(vm.stderr.splitlines() == headers["stderr"], "VM scheduling trace")
        spans(native.stderr.splitlines(), headers["native-spans"].split(), "local")
        return "scheduler trace"
    if "expect-fault" in headers:
        require(native.stderr == headers["native-fault"] + "\n", "native diagnostic differs")
        source = re.search(r"\(line [1-9]\d*\)\n\Z", vm.stderr)
        require(source and native.stderr.endswith(source[0]), "missing or different source line")
        require(native.stderr == vm.stderr, "fault diagnostics differ")
    require(vm.stderr == native.stderr, f"unexpected native stderr: {native.stderr[:240]}")
    return "identical"

def compare_tests(vm, native):
    require(vm.returncode == native.returncode, "native test exit differs")
    require(vm.stderr == native.stderr, "native test diagnostics differ")
    # Only the native runner identifies the compiled engine before its case list.
    banner = "engine: native C11, memory: tree and slab\n" if vm.stdout else ""
    require(native.stdout == banner + vm.stdout, "native test output differs")
    return "identical test results"
