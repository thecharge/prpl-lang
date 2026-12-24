"""Exercise native pool budgets, startup observations and shutdown on Linux."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path("benchmarks/workers")
SOURCE = HERE / "squares.prpl"
EXPECTED = "[1, 4, 9, 16, 25, 36, 49]\n"


def fields(line):
    return dict(item.split("=", 1) for item in line.split()[1:])


def run(*args, **kw):
    return subprocess.run(args, text=True, capture_output=True, timeout=120, check=True, **kw)


def trace(binary, mask, limit):
    env = dict(os.environ, PRPL_TRACE_WORKERS="1", PRPL_THREADS=str(limit))
    process = run("taskset", "-c", ",".join(map(str, mask)), binary, env=env)
    if process.stdout != EXPECTED:
        raise ValueError(process.stdout)
    rows = process.stderr.splitlines()
    cpus = [fields(line) for line in rows if line.startswith("cpu ")]
    workers = [fields(line) for line in rows if line.startswith("worker ")]
    if len(cpus) + len(workers) + 1 != len(rows):
        raise ValueError(process.stderr)
    return fields(rows[0]), {int(row["id"]): row for row in cpus}, workers


class WorkerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.work = Path(temp.name)
        cls.cpus = sorted(os.sched_getaffinity(0))
        cls.runtime = cls.work / "runtime.c"
        for flags in (["fmt", "--check"], ["spell", "--check"], ["check", "--level", "3"]):
            run(cls.cli, *flags, SOURCE)
        run(cls.cli, "build", "--level", "3", "--emit-c", SOURCE, "-o", cls.runtime)
        cls.app = cls.work / "squares"
        run(cls.cli, "build", "--level", "3", SOURCE, "-o", cls.app)

    def test_allowed(self):
        self.assertGreaterEqual(len(self.cpus), 4)
        mask = self.cpus[:2] + [self.cpus[3]]
        for limit, width in [(16, 3), (2, 2), (1, 1), (0, 3)]:
            plan, cpus, workers = trace(self.app, mask, limit)
            self.assertEqual(plan, dict(cap="4", allowance=str(width), active=str(width), queue="shared"))
            self.assertEqual(sorted(cpus), mask)
            self.assertEqual(sorted(int(row["id"]) for row in workers), list(range(width)))
            self.assertTrue(all(int(row["cpu"]) in mask for row in workers))

    def test_layout(self):
        plan, cpus, workers = trace(self.app, self.cpus, 8)
        self.assertEqual(plan["active"], "4")
        self.assertEqual(len(workers), 4)
        rows = run("lscpu", "-p=cpu,socket,core,node", "-y").stdout.splitlines()
        reported = {}
        for row in rows:
            if row.startswith("#"):
                continue
            cpu, socket, core, node = row.split(",")
            if int(cpu) in cpus:
                reported[int(cpu)] = (socket, core, node)
        observed = {cpu: (r["socket"], r["core"], r["node"]) for cpu, r in cpus.items()}
        self.assertEqual(observed, reported)
        self.assertEqual(sorted(observed), self.cpus)
        print(len(observed), "logical CPUs,", len(set(r[:2] for r in observed.values())), "cores")

    def test_topology_loss(self):
        root = self.work / "fixture"
        binary = self.work / "fixture-app"
        run("cc", "-std=c11", "-Wall", "-Wextra", "-Wno-unused-function", "-Werror", "-O2",
            f'-DPRPL_CPU_ROOT="{root}"', self.runtime, "-lm", "-pthread", "-o", binary)
        mask = self.cpus[:4]
        plan, cpus, workers = trace(binary, mask, 8)
        self.assertEqual((plan["queue"], len(workers)), ("shared", 4))
        for row in cpus.values():
            self.assertTrue(all(row[key] == "-1" for key in ("socket", "core", "node", "l3")))
        for i, cpu in enumerate(mask):
            folder = root / f"cpu{cpu}"
            topo = folder / "topology"
            topo.mkdir(parents=True)
            (topo / "physical_package_id").write_text("0")
            (topo / "core_id").write_text(str(i // 2))
            (folder / f"node{i // 2}").mkdir()
            cache = folder / "cache/index0"
            cache.mkdir(parents=True)
            (cache / "level").write_text("3")
            (cache / "id").write_text("9")
        _, cpus, _ = trace(binary, mask, 8)
        for i, cpu in enumerate(mask):
            self.assertEqual(cpus[cpu], dict(id=str(cpu), socket="0", core=str(i//2),
                                              node=str(i//2), l3="9"))

    def test_quiet(self):
        env = dict(os.environ, PRPL_TRACE_WORKERS="0")
        for command in ([self.app], [self.cli, "run", "--level", "3", "--vm", SOURCE]):
            result = run(*command, env=env)
            self.assertEqual((result.stdout, result.stderr), (EXPECTED, ""))

    def check_threads(self, name, expected):
        binary = self.work / name
        run("zig", "cc", "-std=c11", "-fsanitize=thread", "-O1", "-g", "-UNDEBUG", "-I", self.work,
            HERE / (name + ".c"), "-lm", "-pthread", "-o", binary)
        env = dict(os.environ, PRPL_THREADS="4", TSAN_OPTIONS="halt_on_error=1")
        self.assertEqual(run(binary, env=env).stdout, expected + "\n")

    def test_lifetime(self):
        self.check_threads("pool", "32 starts, 224 results")

    def test_general_body(self):
        original = Path("tests/language/conformance/cases/con_cap_cancel.prpl").read_text()
        program = original.split("// expect:")[0].replace("    yield job(i)", """    let id = i
    let packet = [id, id + 1]
    yield job(packet[0])""") + "print(out)\n"
        path = self.work/"body.prpl"
        for fail in (True, False):
            path.write_text(program if fail else program.replace("i != 2", "i != -1"))
            length = 4 if fail else 20
            expected = "".join(f"cleanup {i}\n" for i in range(length))
            if not fail:
                expected += str(list(range(20)))+"\n"
            self.compare_body(path, expected, fail)

    def compare_body(self, path, expected, fail):
        c = self.work/"body.c"
        binary = self.work/"body"
        run(self.cli, "build", "--level", "2", "--emit-c", path, "-o", c)
        run("gcc", "-std=c11", "-O1", "-fsanitize=address,undefined", "-fno-sanitize-recover=all",
            "-no-pie", "-include", HERE/"observe.h", c, "-lm", "-pthread", "-o", binary)
        for args in ([self.cli, "run", "--level", "2", "--vm", path], [binary]):
            result = subprocess.run(args, text=True, capture_output=True, timeout=30)
            self.assertEqual(result.returncode, 2 if fail else 0, result.stderr)
            self.assertEqual(result.stdout, expected)
            self.assertNotIn("Sanitizer", result.stderr)
            if fail:
                self.assertIn("F001", result.stderr)
            if args[0] == binary:
                events = [line.split()[1:3] for line in result.stderr.splitlines() if line.startswith("cap ")]
                wanted = []
                for i in range(4 if fail else 20):
                    wanted += [["start", str(i)], ["fault" if fail and i == 2 else "finish", str(i)]]
                self.assertEqual(events, wanted)

    def test_nested_cancellation(self):
        source = HERE / "recover.prpl"
        for flags in (["fmt", "--check"], ["spell", "--check"], ["check", "--level", "2"]):
            run(self.cli, *flags, source)
        run(self.cli, "build", "--level", "2", "--emit-c", source, "-o", self.work/"recover.c")
        expected = "256 nested cancellations and 8192 ordered retry results"
        binary = self.work/"cancel-asan"
        run("gcc", "-std=c11", "-O1", "-fsanitize=address,undefined", "-fno-sanitize-recover=all",
            "-no-pie", "-I", self.work, HERE/"cancel.c", "-lm", "-pthread", "-o", binary)
        result = run(binary, env=dict(os.environ, PRPL_THREADS="4"))
        self.assertEqual((result.stdout, result.stderr), (expected+"\n", ""))
        self.check_threads("cancel", expected)

    def test_nested_reductions(self):
        self.check_threads("reduce", "4 simultaneous workers, 96 bitwise comparisons")

    def test_locality(self):
        self.check_threads("locality",
                           "31 local, 31 remote, 31 unknown steals; 16 worker first touches, 16 fallback")

    def test_public_sum(self):
        source = HERE / "sum.prpl"
        binary = self.work / "sum"
        run(self.cli, "fmt", "--check", source)
        run(self.cli, "spell", "--check", source)
        run(self.cli, "build", "--level", "3", source, "-o", binary)
        expected = "[32752.0]\n"
        self.assertEqual(run(self.cli, "run", "--level", "3", "--vm", source).stdout, expected)
        for width in [1, 2, 3, 4]:
            env = dict(os.environ, PRPL_TRACE_WORKERS="1", PRPL_THREADS=str(width))
            result = run(binary, env=env)
            self.assertEqual(result.stdout, expected)
            self.assertEqual(fields(result.stderr.splitlines()[0])["active"], str(width))


if __name__ == "__main__":
    WorkerTests.cli = Path(sys.argv.pop(1)).resolve()
    unittest.main()
