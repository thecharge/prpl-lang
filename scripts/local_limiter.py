#!/usr/bin/python3 -B
"""Local-only development workload and thermal limiter.

Limits only a newly created, uniquely named systemd user scope (`prpl-local-*.scope`).
Never modifies existing processes or wraps publication/signing commands.
"""

from __future__ import annotations

import fcntl
import json
import os
from pathlib import Path
import re
import secrets
import subprocess as sp
import sys
import tomllib

SENSOR_ROOT = Path("/sys/class/hwmon")
REPO = Path(__file__).resolve().parent.parent
START_MAX_C = 80.0
STOP_TEMP_C = 90.0
POLL_PERIOD_S = 2
SCOPE_RE = re.compile(r"^prpl-local-[0-9a-f]{24}\.scope$")
WORKER_LIMITS: dict[str, str] = {
    "CARGO_BUILD_JOBS": "2",
    "CMAKE_BUILD_PARALLEL_LEVEL": "2",
    "PRPL_TASK_JOBS": "1",
    "RUST_TEST_THREADS": "1",
    "NEXTEST_TEST_THREADS": "1",
    "RAYON_NUM_THREADS": "2",
    "OMP_NUM_THREADS": "1",
    "OPENBLAS_NUM_THREADS": "1",
}
SYSTEMD_RUN = "/usr/bin/systemd-run"
SYSTEMCTL = "/usr/bin/systemctl"
SELF_PATH = str(Path(__file__).resolve())


def read_cpu_temp() -> float | None:
    """Read AMD k10temp Tctl temperature in Celsius, or None if unavailable."""
    for path in SENSOR_ROOT.glob("hwmon*"):
        try:
            if (path / "name").read_text(encoding="utf-8").strip() != "k10temp":
                continue
            for label in path.glob("temp*_label"):
                if label.read_text(encoding="utf-8").strip() == "Tctl":
                    raw = label.with_name(label.name.replace("_label", "_input")).read_text(encoding="utf-8")
                    value = int(raw.strip()) / 1000.0
                    if 0.0 < value < 130.0:
                        return value
        except (OSError, ValueError):
            continue
    return None


def select_physical_cores(max_cores: int = 4) -> list[int]:
    """Select one logical CPU per physical core from current affinity."""
    allowed = sorted(os.sched_getaffinity(0))
    seen: set[str] = set()
    chosen: list[int] = []
    for cpu in allowed:
        topo = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list")
        key = topo.read_text(encoding="utf-8").strip() if topo.exists() else str(cpu)
        if key not in seen:
            seen.add(key)
            chosen.append(cpu)
    return chosen[:max_cores]


def active_mutators() -> list[int]:
    """Return PIDs of same-user cargo-mutastic or cargo-mutants processes."""
    found: list[int] = []
    uid = os.getuid()
    for comm in Path("/proc").glob("[0-9]*/comm"):
        try:
            if comm.stat().st_uid == uid and comm.read_text(encoding="utf-8").strip() in (
                "cargo-mutastic",
                "cargo-mutants",
            ):
                found.append(int(comm.parent.name))
        except (OSError, ValueError):
            continue
    return sorted(found)


def start_problem(temp_c: float | None, mutator_pids: list[int]) -> str:
    """Return a non-empty hold reason if starting a limited job is unsafe."""
    if temp_c is None:
        return "AMD Tctl sensor unavailable"
    if temp_c >= START_MAX_C:
        return f"CPU {temp_c:.1f} C. Wait until below {START_MAX_C:.0f} C"
    if mutator_pids:
        return "Existing mutation workers detected. Wait for them to finish"
    return ""


def thermal_strikes(temp_c: float | None, previous: int) -> int:
    """Count consecutive hot (>= STOP_TEMP_C) or missing temperature samples."""
    return previous + 1 if temp_c is None or temp_c >= STOP_TEMP_C else 0


def build_scope_command(unit: str, cpus: list[int]) -> list[str]:
    """Build the systemd-run command for a private, CPU-capped user scope."""
    return [
        SYSTEMD_RUN,
        "--user",
        "--scope",
        "--collect",
        "--quiet",
        f"--unit={unit}",
        "--property=CPUQuota=150%",
        "--property=CPUWeight=20",
        "--property=IOWeight=20",
        "--property=AllowedCPUs=" + ",".join(map(str, cpus)),
        "/usr/bin/nice",
        "-n",
        "10",
        "/usr/bin/python3",
        "-B",
        SELF_PATH,
        "_scope",
        unit,
    ]


def verify_scope_data(unit: str) -> dict:
    """Verify cgroup v2 CPU quota, affinity, and worker limits inside the scope."""
    if not SCOPE_RE.fullmatch(unit):
        raise RuntimeError("Invalid scope name")
    cgroup_lines = Path("/proc/self/cgroup").read_text(encoding="utf-8").splitlines()
    rel_path = next(line[3:] for line in cgroup_lines if line.startswith("0::"))
    cg_root = Path("/sys/fs/cgroup") / rel_path.lstrip("/")
    if cg_root.name != unit:
        raise RuntimeError("Scope mismatch")
    quota, period = (cg_root / "cpu.max").read_text(encoding="utf-8").split()
    if quota == "max" or int(quota) * 2 > int(period) * 3:
        raise RuntimeError("CPU limit missing")
    cpus = sorted(os.sched_getaffinity(0))
    if len(cpus) > 4 or len(cpus) != len(select_physical_cores()):
        raise RuntimeError("Unexpected CPU affinity")
    if any(os.getenv(k) != v for k, v in WORKER_LIMITS.items()):
        raise RuntimeError("Worker limits missing")
    return {
        "scope": unit,
        "cpu_max": f"{quota} {period}",
        "cpu_ids": cpus,
        "weight": int((cg_root / "cpu.weight").read_text(encoding="utf-8")),
        "nice": os.nice(0),
        "workers": WORKER_LIMITS,
    }


def run_inside_scope(unit: str, args: list[str]) -> int:
    """Execute probe or target command after verifying scope isolation."""
    data = verify_scope_data(unit)
    if args == ["--probe"]:
        probe_src = (
            "import os,json,pathlib;"
            "print(json.dumps([sorted(os.sched_getaffinity(0)),"
            "pathlib.Path('/proc/self/cgroup').read_text().strip()]))"
        )
        ids, cg_path = json.loads(sp.check_output(["/usr/bin/python3", "-B", "-c", probe_src], text=True))
        if ids != data["cpu_ids"] or not cg_path.endswith("/" + unit):
            raise RuntimeError("Child escaped scope")
        print(json.dumps({**data, "child_verified": True}, indent=2))
        return 0
    if not args or args[0] != "--" or len(args) < 2:
        raise RuntimeError("Expected -- command")
    problem = start_problem(read_cpu_temp(), active_mutators())
    if problem:
        print(problem, file=sys.stderr)
        return 75
    print("Local development only. CPU cap 1.5 cores. Stop at 90 C twice.", file=sys.stderr, flush=True)
    os.execvp(args[1], args[1:])
    return 1


def stop_scope(unit: str) -> int:
    """Stop only a validated uniquely named prpl-local-*.scope unit."""
    if not SCOPE_RE.fullmatch(unit):
        raise RuntimeError("Invalid scope name")
    return sp.run([SYSTEMCTL, "--user", "stop", unit], timeout=110).returncode


def watch_process(proc: sp.Popen, unit: str, read_temp=read_cpu_temp, stop_fn=stop_scope) -> int:
    """Poll temperature every POLL_PERIOD_S seconds; stop scope after two hot samples."""
    high = 0
    peak: float | None = None
    try:
        while True:
            try:
                code = proc.wait(timeout=POLL_PERIOD_S)
                if peak is not None:
                    print(f"Peak observed Tctl {peak:.1f} C", file=sys.stderr)
                return code if code >= 0 else 128 - code
            except sp.TimeoutExpired:
                current = read_temp()
                if current is not None:
                    peak = max(peak or current, current)
                high = thermal_strikes(current, high)
                if high >= 2:
                    print(f"Thermal guard triggered ({current} C). Stopping {unit} only.", file=sys.stderr)
                    if stop_fn(unit):
                        print(f"Stop failed. Check user scope {unit}.", file=sys.stderr)
                    return 75
    except KeyboardInterrupt:
        if proc.poll() is None:
            stop_fn(unit)
        return 130


def acquire_lock(directory: Path):
    """Acquire non-blocking per-user lock admitting one limited job at a time."""
    handle = (directory / "prpl-local-limiter.lock").open("a", encoding="utf-8")
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        handle.close()
        raise RuntimeError("Another limited job is active")
    return handle


def launch(args: list[str]) -> int:
    """Launch a command or probe inside a newly created private systemd user scope."""
    if args != ["--probe"]:
        problem = start_problem(read_cpu_temp(), active_mutators())
        if problem:
            print("No command started. " + problem, file=sys.stderr)
            return 75
    runtime = Path("/run/user") / str(os.getuid())
    if not runtime.is_dir() or runtime.stat().st_uid != os.getuid():
        raise RuntimeError("User runtime unavailable. Run in a local login terminal")
    unit = "prpl-local-" + secrets.token_hex(12) + ".scope"
    with acquire_lock(runtime):
        cmd = build_scope_command(unit, select_physical_cores()) + args
        proc = sp.Popen(cmd, env={**os.environ, **WORKER_LIMITS})
        return watch_process(proc, unit)


def _check_cbom_workflow(root: Path, problems: list[str]) -> None:
    wf = (root / ".github/workflows/cross-release.yml").read_text(encoding="utf-8")
    matches = re.findall(r'audit --cbom "\$CBOM_OUT" (\S+)', wf)
    if len(matches) != 1:
        problems.append("Cannot identify CBOM input")
        return
    folder = (root / matches[0]).resolve()
    if not folder.is_relative_to(root.resolve()) or not (folder / "pkg.toml").is_file():
        problems.append("Missing or external CBOM manifest")
    else:
        print("CBOM manifest exists:", matches[0])


def run_preflight(root: Path = REPO) -> int:
    """Run read-only packaging and release preflight checks without compiling."""
    import yaml

    def git(*git_args: str) -> str:
        return sp.check_output(["git", "--no-optional-locks", *git_args], cwd=root, text=True).strip()

    problems: list[str] = []
    try:
        doc = yaml.safe_load((root / "Taskfile.yml").read_text(encoding="utf-8"))
        names = doc["tasks"]
        print("Taskfile tasks:", len(names))
        for name in ("verify-all", "package", "gate-mutations", "gate-perf"):
            if name not in names:
                problems.append("Missing task " + name)
    except (yaml.YAMLError, KeyError, TypeError) as err:
        problems.append("Taskfile parse failed: " + str(err))

    base = tomllib.loads((root / "scripts/release_base.toml").read_text(encoding="utf-8"))
    tag = base["tag"]
    if not re.fullmatch(r"v[0-9][0-9A-Za-z._-]*", tag) or git("rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}") != base["commit"]:
        problems.append("Release base and tag disagree")
    _check_cbom_workflow(root, problems)
    changed = git("status", "--porcelain", "--untracked-files=normal").splitlines()
    print("HEAD:", git("rev-parse", "--short", "HEAD"), "base:", tag, "changed entries:", len(changed))
    if changed:
        problems.append("Source changes pending. No immutable release candidate")
    for problem in problems:
        print("HOLD:", problem)
    print("Read-only checks only. No package built. No release authorization.")
    return 1 if problems else 0


def main(args: list[str]) -> int:
    if not args or args == ["--status"]:
        temp_c = read_cpu_temp()
        muts = active_mutators()
        print(
            json.dumps(
                {
                    "tctl_c": temp_c,
                    "mutation_processes": muts,
                    "planned_cpu_ids": select_physical_cores(),
                    "quota_percent": 150,
                    "start_below_c": START_MAX_C,
                    "stop_c": STOP_TEMP_C,
                    "hold": start_problem(temp_c, muts),
                },
                indent=2,
            )
        )
        return 0
    if args == ["--preflight"]:
        return run_preflight()
    if args[0] == "_scope" and len(args) > 2:
        return run_inside_scope(args[1], args[2:])
    if args == ["--probe"] or (args[0] == "--" and len(args) > 1):
        return launch(args)
    print("Usage: local_limiter.py [--status | --probe | --preflight | -- COMMAND [ARG...]]")
    return 0 if args == ["--help"] else 2


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except (OSError, RuntimeError, ValueError, KeyError, sp.SubprocessError, StopIteration) as error:
        print("Limiter error:", error, file=sys.stderr)
        sys.exit(1)
