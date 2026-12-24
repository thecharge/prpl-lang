"""Capture actual HTTP exchanges and named spans alongside the source shown in the guide."""
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile

from release_receipts import ROOT, digest, fingerprint

REPORT = Path("benchmarks/workers/requests.json")
HTTP = Path("tests/language/http_fields/main.prpl")
TRACE = Path("examples/15_otel_observability.prpl")
NATIVE = Path("crates/prpl-backend-c11/c_src")
INPUTS = [HTTP, HTTP.with_name("pkg.toml"), TRACE, Path("tests/hooks/test_http_fields.py"),
          Path("scripts/request_capture.py"), NATIVE/"std_system.c", NATIVE/"http_input.c",
          NATIVE/"http_epoll.c", Path("crates/prpl-backend-c11/src/emit_val/helpers.rs")]
REQUESTS = {"encoded": 0, "duplicate": 1, "range": 3, "text": 4, "invalid": 8, "valid": 7, "default": 10}
SCENARIOS = {"http": list(REQUESTS), "trace": ["100", "5", "0"]}


def inputs():
    return {str(p): digest(ROOT/p) for p in INPUTS}


def lesson():
    # Use the same requests, independently checked responses and startup retry as the CLI gate.
    if str(ROOT/"tests/hooks") not in sys.path:
        sys.path.insert(0, str(ROOT/"tests/hooks"))
    import test_http_fields
    return test_http_fields


def source(topic, key):
    if topic == "http":
        return (ROOT/HTTP).read_text()
    program = (ROOT/TRACE).read_text()
    expected = sum(range(51)) + sum(range(int(key)+1))
    return program.replace("compute_step(100)", f"compute_step({key})").replace("6325", str(expected))


def compile_program(cli, path, output, env):
    generated = output.with_suffix(".c")
    subprocess.run([cli, "build", "--emit-c", path, "-o", generated], env=env, check=True, timeout=60)
    subprocess.run(["gcc", "-O2", "-std=c11", generated, "-lm", "-pthread", "-o", output],
                   check=True, timeout=60)
    return dict(binary=digest(output), generated=digest(generated), source=digest(path))


def listen(command, env, key):
    method, path, body, _, _ = lesson().CASES[REQUESTS[key]]
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with subprocess.Popen([*command, str(port), "1"], env=env, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True) as server:
        try:
            status, _, reply = lesson().exchange(port, method, path, body, server)
            stdout, stderr = server.communicate(timeout=10)
            if server.returncode or stdout.splitlines()[-1] != "1":
                raise ValueError(f"server did not finish one request: {stderr}")
            return dict(status=status, payload=json.loads(reply), stdout=stdout, stderr=stderr)
        finally:
            if server.poll() is None:
                server.kill()


def run_http(cli, folder, env):
    binary = folder/"search"
    compiled = compile_program(cli, ROOT/HTTP, binary, env)
    cases = {}
    for key in SCENARIOS["http"]:
        method, path, body, _, _ = lesson().CASES[REQUESTS[key]]
        vm = listen([cli, "run", "--vm", ROOT/HTTP, "--"], env, key)
        native = listen([binary], dict(env, PRPL_OTEL_MODE="stream"), key)
        cases[key] = dict(**compiled, request=[method, path, body], native=native, vm=vm)
    return cases


def run_trace(cli, folder, env, key):
    path = folder/"pipeline.prpl"
    path.write_text(source("trace", key))
    binary = folder/"pipeline"
    compiled = compile_program(cli, path, binary, env)
    vm = subprocess.check_output([cli, "run", "--vm", path], env=env, text=True, timeout=30)
    native = subprocess.run([binary], env=dict(env, PRPL_OTEL_MODE="stream"),
                            capture_output=True, check=True, text=True, timeout=30)
    return dict(**compiled, vm=vm, output=native.stdout, log=native.stderr)


def check_reply(key, case):
    method, path, body, status, expected = lesson().CASES[REQUESTS[key]]
    if case["request"] != [method, path, body]:
        raise ValueError("unmatched HTTP request")
    for run in (case["native"], case["vm"]):
        if (run["status"], run["payload"]) != (status, expected) or run["stdout"].splitlines()[-1] != "1":
            raise ValueError("wrong HTTP response")
    log = [json.loads(row) for row in case["native"]["stderr"].splitlines()]
    calls = [r for r in log if r.get("msg") == "search.accepted"]
    if len(calls) != int(status == 200):
        raise ValueError("wrong number of accepted searches")
    return method, path, body, status, expected, log, calls


def http_events(key, case):
    method, path, body, status, expected, log, calls = check_reply(key, case)
    reply = (f"HTTP {status}", json.dumps(expected, ensure_ascii=False))
    if method == "POST":
        events = [(27, "POST /search", json.dumps(body))]
        if status == 400:
            return events + [(26, "Rejected", "The note is a number."), (26, *reply)]
        return events + [(26, "Validated", "A null note is allowed."), (30, *reply)]
    events = [(13, "GET /search", path)]
    if status == 400:
        line, reason = {"duplicate": (15, "Two names decode to limit."),
                        "range": (20, "101 exceeds 100."), "text": (19, "no is not an integer.")}[key]
        return events + [(line, "Rejected", reason), (10, *reply)]
    call, = calls
    span, = [r for r in log if r.get("name") == "http.GET /search"]
    if call["limit"] != expected["limit"] or any(call[k] != span[k] for k in ("span_id", "trace_id")):
        raise ValueError("log and handler span disagree")
    count = expected["limit"]
    return events + [(18, "Read limit", "Default 10" if key == "default" else "%32 becomes 2"),
                     (20, "Page size", f"{count} is between 1 and 100."),
                     (22, "Logged", f"search.accepted · limit {count} · span {span['span_id']}"), (23, *reply)]


def check_tree(key, case):
    n = int(key)
    expected = f"otel_traced_sum={1275+n*(n+1)//2}\n"
    if case["vm"] != expected or case["output"] != expected:
        raise ValueError("wrong trace calculation")
    spans = [json.loads(row) for row in case["log"].splitlines()]
    if [r["name"] for r in spans] != ["compute_step", "compute_step", "pipeline_root", "program"]:
        raise ValueError("expected two calls and two parents")
    ids = [r["span_id"] for r in spans]
    trace = spans[0]["trace_id"]
    if len(set(ids)) != 4 or not re.fullmatch("[0-9a-f]{32}", trace) or not int(trace, 16):
        raise ValueError("invalid span identities")
    return expected, spans, ids, trace


def trace_events(key, case):
    expected, spans, ids, trace = check_tree(key, case)
    events = [(20, "Run pipeline", f"Trace {trace}")]
    for line, item, parent in zip((15, 16, 13, 20), spans, (ids[2], ids[2], ids[3], "0"*16), strict=True):
        ident = item["span_id"]
        if not re.fullmatch("[0-9a-f]{16}", ident) or not int(ident, 16):
            raise ValueError("invalid span ID")
        if item["parent_span_id"] != parent or item["trace_id"] != trace:
            raise ValueError("wrong trace or span parent")
        duration = item["duration_ns"]
        if type(duration) is not int or duration < 0:
            raise ValueError("invalid duration")
        events.append((line, item["name"], f"{duration} ns · span {ident} · parent {parent}"))
    if sum(s["duration_ns"] for s in spans[:2]) > spans[2]["duration_ns"] or spans[2]["duration_ns"] > spans[3]["duration_ns"]:
        raise ValueError("children exceed parent duration")
    return events + [(22, "Output", expected.strip())]


def validate(topic, key, case):
    program = source(topic, key)
    if sha256(program.encode()).hexdigest() != case["source"]:
        raise ValueError("outdated lesson")
    if any(not re.fullmatch("[0-9a-f]{64}", case[k]) for k in ("generated", "binary")):
        raise ValueError("invalid executable identity")
    events = http_events(key, case) if topic == "http" else trace_events(key, case)
    lines = program.splitlines()
    return dict(program=lines[:31] if topic == "http" else lines, events=events)


def validate_report(report):
    if report["inputs"] != inputs() or report["revision"] != fingerprint(report["inputs"]):
        raise ValueError("stale HTTP or trace inputs")
    if not re.fullmatch("[0-9a-f]{64}", report["compiler"]) or report["backend"] != "Linux C11":
        raise ValueError("wrong compiler or backend")
    if set(report["cases"]) != set(SCENARIOS):
        raise ValueError("missing lesson")
    for topic, keys in SCENARIOS.items():
        if set(report["cases"][topic]) != set(keys):
            raise ValueError("missing recording")
        for key in keys:
            validate(topic, key, report["cases"][topic][key])


def capture(cli):
    env = {k: v for k, v in os.environ.items() if not k.startswith("PRPL_") and k != "TRACEPARENT"}
    env.update(PRPL_NO_CACHE="1", PRPL_LOG_LEVEL="info", PRPL_OTEL_MODE="off")
    before, compiler = inputs(), digest(cli)
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        cases = dict(http=run_http(cli, folder, env),
                     trace={key: run_trace(cli, folder, env, key) for key in SCENARIOS["trace"]})
    if compiler != digest(cli):
        raise ValueError("compiler changed during capture")
    report = dict(compiler=compiler, inputs=before, revision=fingerprint(before), cases=cases,
                  backend="Linux C11", gcc=subprocess.check_output(["gcc", "-dumpfullversion"], text=True).strip())
    validate_report(report)
    return report


if __name__ == "__main__":
    report = capture(Path(sys.argv[1]).absolute())
    with Path(sys.argv[2]).open("x") as output:
        json.dump(report, output, indent=2)
        output.write("\n")
    print("Verified seven loopback requests and three trace trees.")
