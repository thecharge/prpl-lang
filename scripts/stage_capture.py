"""Record the two processes of a loopback stage call and the separate VM resume."""
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import select
import socket
import subprocess
import sys
import tempfile

from release_receipts import ROOT, digest, fingerprint

REPORT = Path("benchmarks/workers/stages.json")
EXAMPLE = Path("examples/14_distributed_stage_checkpoint.prpl")
NATIVE = Path("crates/prpl-backend-c11/c_src")
INPUTS = [EXAMPLE, Path("scripts/stage_capture.py"), NATIVE/"std_stage_rpc.c", NATIVE/"std_system.c",
          Path("crates/prpl-cli/src/checkpoint.rs")]
SCENARIOS = {"stage": ["two", "one"]}


def inputs():
    return {str(p): digest(ROOT/p) for p in INPUTS}


def source(key):
    program = (ROOT/EXAMPLE).read_text()
    if key == "one":
        program = program.replace("ERROR net", "INFO net").replace("== 12", "== 11")
    return program


def local_call(binary, folder, env, program):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        endpoint = f"127.0.0.1:{sock.getsockname()[1]}"
    worker = dict(env, PRPL_NODE_ID="worker", PRPL_STAGE_ONCE="1", PRPL_OTEL_OUT="worker.jsonl")
    coord = dict(env, PRPL_NODE_ID="coordinator", PRPL_STAGE_SCAN_ADDR=endpoint,
                 PRPL_OTEL_OUT="coord.jsonl", PRPL_CHECKPOINT_PROGRAM=program.name,
                 PRPL_CHECKPOINT_OUT="state.json", PRPL_CHECKPOINT_SHA256=digest(program))
    command = [binary, "--serve-stage", "scan", "--listen", endpoint]
    with subprocess.Popen(command, cwd=folder, env=worker, stderr=subprocess.PIPE, text=True) as server:
        try:
            if not select.select([server.stderr], [], [], 10)[0]:
                raise TimeoutError("worker did not start")
            if server.stderr.readline().strip() != f"prpl stage 'scan' listening on {endpoint}":
                raise ValueError("worker did not bind expected address")
            output = subprocess.check_output([binary], cwd=folder, env=coord, text=True, timeout=15)
            if server.wait(timeout=10):
                raise ValueError("worker failed")
            return output
        finally:
            if server.poll() is None:
                server.kill()


def run(cli, folder, key, env):
    folder.mkdir()
    program, generated, binary = folder/"main.prpl", folder/"main.c", folder/"app"
    program.write_text(source(key))
    vm = subprocess.check_output([cli, "run", "--vm", "--level", "3", program], env=env, text=True, timeout=30)
    subprocess.run([cli, "build", "--level", "3", "--emit-c", program, "-o", generated],
                   check=True, env=env, timeout=60)
    subprocess.run(["gcc", "-O2", "-std=c11", generated, "-lm", "-pthread", "-o", binary],
                   check=True, timeout=60)
    output = local_call(binary, folder, dict(env, PRPL_TRANSPORT="tcp", PRPL_OTEL_MODE="file"), program)
    state = folder/"state.json"
    resume = subprocess.check_output([cli, "resume", state], env=env, text=True, timeout=30)
    logs = {name: [json.loads(row) for row in (folder/f"{name}.jsonl").read_text().splitlines()]
            for name in ("worker", "coord")}
    return dict(binary=digest(binary), source=digest(program), generated=digest(generated),
                vm=vm, output=output, checkpoint=json.loads(state.read_text()), resume=resume, **logs)


def check_span(row, identity, trace):
    if not re.fullmatch("[0-9a-f]{16}", row["span_id"]) or not int(row["span_id"], 16):
        raise ValueError("invalid stage span")
    if (row["name"], row["node_id"], row["parent_span_id"]) != identity:
        raise ValueError("wrong stage parent or node")
    if row["trace_id"] != trace or row["transport"] != "tcp":
        raise ValueError("wrong stage trace or transport")
    if not 0 < row["start_time_unix_nano"] <= row["end_time_unix_nano"] or row["duration_ns"] <= 0:
        raise ValueError("invalid stage times")


def check_call(case, length):
    rpc, program = case["coord"]
    worker, = case["worker"]
    spans = [program, rpc, worker]
    trace = program["trace_id"]
    ids = [row["span_id"] for row in spans]
    if not re.fullmatch("[0-9a-f]{32}", trace) or not int(trace, 16) or len(set(ids)) != 3:
        raise ValueError("invalid stage identities")
    expected = [("program", "coordinator", "0"*16), ("stage.scan.rpc", "coordinator", ids[0]),
                ("stage.scan.exec", "worker", ids[1])]
    for row, identity in zip(spans, expected, strict=True):
        check_span(row, identity, trace)
    for outer, inner in ((program, rpc), (rpc, worker)):
        if inner["start_time_unix_nano"] < outer["start_time_unix_nano"] or inner["end_time_unix_nano"] > outer["end_time_unix_nano"]:
            raise ValueError("unmatched stage times")
        if inner["attributes"]["bytes_in"] != length:
            raise ValueError("wrong stage input length")
    return trace, rpc, worker


def validate(topic, key, case):
    program = source(key)
    if topic != "stage" or sha256(program.encode()).hexdigest() != case["source"]:
        raise ValueError("stale stage source")
    if any(not re.fullmatch("[0-9a-f]{64}", case[k]) for k in ("generated", "binary")):
        raise ValueError("invalid build identity")
    payload = program.split("count_errors(`")[1].split("`")[0].replace("\\n", "\n")
    length = len(payload.encode())
    hits = sum("ERROR" in line for line in payload.splitlines())
    trace, rpc, worker = check_call(case, length)
    total = 10 + hits
    expected = f"stage_checkpoint_total={total}\n"
    if case["vm"] != expected or case["output"] != expected or case["resume"] != expected + f"{total+hits}\n":
        raise ValueError("wrong stage or resume output")
    fields = dict(resume_fn="run_job", program_path="main.prpl", parent_sha256=case["source"],
                  state_json=total, region_pages=total)
    if any(case["checkpoint"][k] != v for k, v in fields.items()):
        raise ValueError("wrong checkpoint")
    events = [(22, "Start with 10", f"Trace {trace}"),
              (18, "Coordinator", f"Sent {length} bytes over TCP · span {rpc['span_id']}"),
              (6, "Worker", f"Received {length} bytes · span {worker['span_id']} · parent {worker['parent_span_id']}"),
              (13, "Count lines", f"{hits} matching lines · worker took {worker['duration_ns']} ns"),
              (19, "Add to seed", f"10 + {hits} = {total} · round trip took {rpc['duration_ns']} ns"),
              (16, "Save checkpoint", f"Stored {total} for run_job"),
              (24, "Output", expected.strip()),
              (17, "Resume in the VM", f"After top-level code runs again, run_job({total}) returns {total+hits}.")]
    return dict(program=program.splitlines(), events=events)


def validate_report(report):
    if report["inputs"] != inputs() or report["revision"] != fingerprint(report["inputs"]):
        raise ValueError("stale stage inputs")
    if not re.fullmatch("[0-9a-f]{64}", report["compiler"]) or report["backend"] != "Linux C11":
        raise ValueError("wrong stage compiler or backend")
    if set(report["cases"]) != {"stage"} or set(report["cases"]["stage"]) != set(SCENARIOS["stage"]):
        raise ValueError("missing stage capture")
    for key in SCENARIOS["stage"]:
        validate("stage", key, report["cases"]["stage"][key])


def capture(cli):
    env = {k: v for k, v in os.environ.items() if not k.startswith("PRPL_") and k != "TRACEPARENT"}
    env.update(PRPL_NO_CACHE="1", PRPL_OTEL_MODE="off")
    before, compiler = inputs(), digest(cli)
    with tempfile.TemporaryDirectory() as folder:
        cases = {key: run(cli, Path(folder)/key, key, env) for key in SCENARIOS["stage"]}
    if compiler != digest(cli):
        raise ValueError("compiler changed during stage capture")
    report = dict(compiler=compiler, inputs=before, revision=fingerprint(before), cases={"stage": cases},
                  backend="Linux C11", gcc=subprocess.check_output(["gcc", "-dumpfullversion"], text=True).strip())
    validate_report(report)
    return report


if __name__ == "__main__":
    report = capture(Path(sys.argv[1]).absolute())
    with Path(sys.argv[2]).open("x") as output:
        json.dump(report, output, indent=2)
        output.write("\n")
    print("Verified two native TCP calls, checkpoints and VM resumes.")
