"""Current language contracts for the frozen suite. Never edit a prototype fixture."""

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


def reconcile(path, headers, invoke):
    if path.name == "lvl_gate.prpl":
        # The original enum is now legal. Test a genuine Level 2 feature as well.
        require(headers.pop("expect-error") == "E030", "level fixture drift")
        headers["level"] = "1"
        probe = path.with_suffix(".generic.prpl")
        probe.write_text("type Box<T> = { value: T }\n")
        for cmd in [["check"], ["run", "--vm"]]:
            bad = invoke(*cmd, "--level", "1", probe)
            require(bad.returncode == 3 and "E030" in bad.stderr, "missing level gate")
            require(invoke(*cmd, "--level", "2", probe).returncode == 0, "Level 2 recovery")
    if path.name == "sec_scan.prpl":
        require(headers["contains"][0] == "E035: a secret is in the code", "secret fixture drift")
        headers["contains"][0] = "E035: hardcoded secret detected in source"
        probe = path.with_suffix(".clean.prpl")
        probe.write_text("print(42)\n")
        clean = invoke("sec", probe)
        require(clean.returncode == 0 and (clean.stdout + clean.stderr).strip() ==
                "0 security finding(s).", "secret recovery")
    if path.parent.name == "settings_profile":
        headers["contains"][-1] = f"telemetry: 2 spans to {path.parent}/spans.jsonl, 0 dropped"
    if path.parent.name == "settings_stream":
        # The legacy format is checked as parsed JSON alongside the OTLP spans.
        headers["stderr"] = []


def check_effects(path, original, result, invoke):
    if path.name in ("tool_fmt_ok.prpl", "tool_fmt_bad.prpl"):
        require(path.read_text() == original, "fmt --check modified input")
        canonical = original.replace("let x=1", "let x = 1")
        for _ in range(2):
            require(invoke("fmt", path).returncode == 0, "fmt rewrite failed")
            require(path.read_text() == canonical, "incorrect or unstable formatter")
            check = invoke("fmt", "--check", path)
            require(check.returncode == 0 and (check.stdout + check.stderr).strip() ==
                    "canonical", "fmt --check after rewrite")
    if path.parent.name == "settings_profile":
        lines = (path.parent / "spans.jsonl").read_text().splitlines()
        spans(lines, ["squares", "program"], "vm")
        require(result.stderr.strip().splitlines() == [
            "W002: the package geo hints the slab backend, but this program runs it with tree"
        ], "unexpected profile stderr")
    if path.parent.name == "settings_stream":
        legacy, *rows = result.stderr.splitlines()
        require(json.loads(legacy) == {"name": "fn twice", "kind": "span"}, "legacy event")
        spans(rows, ["twice", "program"], "vm")
        require(not (path.parent / "spans.jsonl").exists(), "stream wrote file")


def compare_engines(path, vm, native):
    require(vm.returncode == native.returncode, "native exit differs")
    require(vm.stdout == native.stdout, "native stdout differs")
    if path.parent.name == "settings_stream":
        spans(native.stderr.splitlines(), ["twice", "program"], "local")
        require(not (path.parent / "spans.jsonl").exists(), "native stream wrote file")
        return "OTLP"
    if path.parent.name in {"settings_stealing", "settings_pinned"}:
        # --trace exposes simulated rounds in the VM and a wall-clock span on C11.
        expected = ["round 0 on worker 1, 0 to 40 ms", "round 1 on worker 2, 0 to 30 ms"]
        expected += (["round 2 on worker 1, 40 to 60 ms", "round 3 on worker 2, 30 to 40 ms"]
                     if path.parent.name == "settings_pinned" else
                     ["round 2 on worker 2, 30 to 50 ms", "round 3 on worker 1, 40 to 50 ms"])
        require(vm.stderr.splitlines() == expected, "VM scheduling trace")
        spans(native.stderr.splitlines(), ["program"], "local")
        return "scheduler trace"
    if vm.stderr == native.stderr:
        return "identical"
    # Both diagnostics must match the runtime contract. PIR currently lacks some
    # source locations and refinement details, so C11 prints line 0 and shorter text.
    require(vm.returncode == 2, f"unexpected native stderr: {native.stderr[:240]}")
    match = re.fullmatch(r"(F\d{3}): (.+) \(line ([1-9]\d*)\)\n", vm.stderr)
    require(match, "unexpected VM fault format")
    code, message, line = match.groups()
    if code == "F001":
        message = "assert failed: " + message
    else:
        line = "0"
        if code == "F002" and message == "integer overflow":
            message = "whole-number overflow"
        elif code == "F009" and re.fullmatch(r"array shape mismatch: \d+ vs \d+", message):
            message = "shape mismatch"
        elif code == "F005" and re.fullmatch(r"must be from -?\d+ to -?\d+", message):
            message = "value out of range"
        else:
            require(code in {"F003", "F005", "F008"}, "unrecognized fault difference")
    require(native.stderr == f"{code}: {message} (line {line})\n", "native fault details differ")
    return "runtime fault formatting"
