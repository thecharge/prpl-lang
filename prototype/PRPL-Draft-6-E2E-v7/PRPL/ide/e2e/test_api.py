#!/usr/bin/env python3
"""API and safety tests for the running stack. python3 ide/e2e/test_api.py [--url http://localhost:8080]"""

import argparse
import json
import sys
import time
import urllib.error
import urllib.request

URL = "http://localhost:8080"
CASES = []


def case(fn):
    CASES.append(fn)
    return fn


def call(method, path, body=None, raw=False):
    data = body if raw else (json.dumps(body).encode() if body is not None else None)
    req = urllib.request.Request(URL + path, data=data, method=method, headers={"content-type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
            text = r.read().decode()
            return r.status, (json.loads(text) if "json" in r.headers.get("content-type", "") else text)
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()


def run(project, path, command, **flags):
    return call("POST", f"/api/projects/{project}/run", {"command": command, "path": path, "flags": flags})[1]


@case
def health_reports_the_prover():
    code, h = call("GET", "/api/health")
    assert code == 200 and h["prover"] is True and "mutate" in h["commands"], h


@case
def a_path_cannot_leave_the_project():
    for path in ("../../etc/passwd", "/etc/passwd", "a/../../x"):
        code, _ = call("GET", f"/api/projects/scratch/file?path={path}")
        assert code == 400, (path, code)


@case
def only_known_commands_run():
    code, text = call("POST", "/api/projects/scratch/run", {"command": "rm", "path": "main.prpl"})
    assert code == 400 and "Commands:" in text


@case
def a_bad_project_name_is_refused():
    code, _ = call("GET", "/api/projects/..%2Fetc/files")
    assert code in (400, 404), code


@case
def save_then_run_gives_the_vm_output():
    code, _ = call("PUT", "/api/projects/scratch/file?path=api_case.prpl", b'print("sum is {1 + 2}")\n', raw=True)
    assert code == 200
    r = run("scratch", "api_case.prpl", "run")
    assert r["exit"] == 0 and r["stdout"] == "sum is 3\n", r


@case
def program_inputs_are_passed_and_limited():
    call("PUT", "/api/projects/scratch/file?path=args_case.prpl", b"fn main(args: text[]) {\n    print(len(args))\n}\n", raw=True)
    r = run("scratch", "args_case.prpl", "run", args=["a", "--level", "9"], fail_stage="bad name; rm")
    assert r["exit"] == 0 and r["stdout"] == "3\n" and "--fail-stage" not in r["command"], r
    code, text = call("POST", "/api/projects/scratch/run", {"command": "run", "path": "args_case.prpl", "flags": {"args": ["x"] * 33}})
    assert code == 400 and "at most 32" in text, (code, text)


@case
def a_program_that_never_ends_is_stopped():
    call("PUT", "/api/projects/scratch/file?path=loop_case.prpl", b"let mut n = 0\nfor {\n    n += 1\n}\n", raw=True)
    t0 = time.time()
    r = run("scratch", "loop_case.prpl", "run", level=2)
    assert r["exit"] == 124 and "Stopped after 30 s" in r["stderr"] and time.time() - t0 < 40, r


def main():
    global URL
    ap = argparse.ArgumentParser()
    ap.add_argument("--url", default=URL)
    URL = ap.parse_args().url
    failed = 0
    for fn in CASES:
        try:
            fn()
            print(f"PASS {fn.__name__}")
        except Exception as e:  # report and go on
            failed += 1
            print(f"FAIL {fn.__name__}: {type(e).__name__}: {str(e)[:300]}")
    print(f"{len(CASES) - failed} of {len(CASES)} API cases pass.")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
