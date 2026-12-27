"""Measure release stages and retain their results after temporary builds are removed."""

from pathlib import Path
import argparse
import fcntl
import json
import os
import secrets
import subprocess
import time

from release_graph import snapshot


def directory_bytes(paths):
    existing = [str(path) for path in paths if path.is_dir()]
    if not existing:
        return 0
    output = subprocess.check_output(["du", "-s", "-B1", "--", *existing], text=True)
    return sum(int(line.split("\t", 1)[0]) for line in output.splitlines())


def export_span(name, start, duration, status, attributes):
    folder = os.environ.get("PRPL_TASK_TRACE_DIR")
    if not folder:
        return
    row = dict(name=name, trace_id=os.environ["PRPL_TASK_TRACE_ID"],
               parent_span_id=os.environ["PRPL_TASK_PARENT"], span_id=secrets.token_hex(8),
               start_time_unix_nano=start, end_time_unix_nano=start + duration,
               duration_ns=duration, status="ERROR" if status else "OK",
               attributes=dict(attributes, exit_code=status))
    with (Path(folder) / (row["span_id"] + ".json")).open("x") as stream:
        json.dump(row, stream)


def running(rows):
    if not rows:
        return []
    last = rows[-1]
    if "end_bytes" in last:
        raise ValueError("Stage report is already complete")
    if "batch" in last:
        return rows[-len(last["batch"]):]
    return [last]


def finish_previous(path, report, now, status, used):
    for row in running(report["stages"]):
        if "exit" not in row:
            if "batch" in row and not status:
                raise ValueError("Missing completion for parallel release stage")
            row.update(elapsed_ns=now - row["started_ns"], exit=status)
        if row["exit"] and not status:
            raise ValueError("Cannot continue after a failed release stage")
        row["end_bytes"] = used
        if str(path.parent) == os.environ.get("PRPL_RELEASE_EVIDENCE"):
            export_span(row["stage"], row["unix_ns"], row["elapsed_ns"], row["exit"],
                        dict(start_bytes=row["start_bytes"], end_bytes=used,
                             batch=row.get("batch", []), graph_sha256=report["graph"]["graph_sha256"]))
            try:
                import hypergraph_db
                hypergraph_db.record_execution_edge(
                    hypergraph_db.DEFAULT_DB, "run:release_stage", f"stage:{row['stage']}",
                    row["elapsed_ns"], 1, "error" if row["exit"] else "ok")
            except Exception:
                pass


def transition(path, report, now, stage, status, directories, completed):
    rows = report["stages"]
    if completed:
        row, = [item for item in running(rows) if item["stage"] == completed and "batch" in item]
        if "exit" in row:
            raise ValueError("Duplicate completion")
        row.update(elapsed_ns=now - row["started_ns"], exit=status)
        return
    wall = time.time_ns()
    used = directory_bytes(directories)
    finish_previous(path, report, now, status, used)
    if stage is not None:
        batch = stage.split()
        for name in batch:
            row = dict(stage=name, started_ns=now, unix_ns=wall, start_bytes=used)
            if len(batch) > 1:
                row["batch"] = batch
            rows.append(row)


def record(path, commit, stage, status, directories, owner="", completed=None):
    now = time.monotonic_ns()
    identity = dict(commit=commit, owner=owner, graph=snapshot())
    # Parallel workers only record their own completion. The parent samples disk at barriers.
    with path.with_suffix(".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        report = json.loads(path.read_text()) if path.exists() else dict(identity, stages=[])
        if any(report.get(key) != value for key, value in identity.items()):
            raise ValueError("Cannot combine different revisions, invocations or release graphs")
        transition(path, report, now, stage, status, directories, completed)
        temporary = path.with_suffix(".tmp")
        temporary.write_text(json.dumps(report, indent=2) + "\n")
        temporary.replace(path)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--stage")
    parser.add_argument("--completed")
    parser.add_argument("--owner", default="")
    parser.add_argument("--exit", type=int, default=0)
    parser.add_argument("directories", type=Path, nargs="*")
    args = parser.parse_intermixed_args()
    record(args.receipt, args.commit, args.stage, args.exit, args.directories, args.owner, args.completed)
