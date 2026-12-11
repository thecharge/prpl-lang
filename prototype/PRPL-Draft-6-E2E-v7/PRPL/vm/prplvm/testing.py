"""`std/testing`: snapshots, temp folders, web mocks, running programs, and test tiers (S-TST-7 to S-TST-12)."""

import difflib
import os
import shutil

# testing.run starts the PRPL VM itself, with a fixed argument list.
import subprocess  # nosec B404
import sys
import tempfile

from .values import Record, EnumVal, Err, VOID, show
from .errors import Fault

VM = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "prpl")


def tier_of(test):
    names = {d.name for d in (test.decorators or [])}
    for t in ("e2e", "integration"):
        if t in names:
            return t
    return "unit"


class SnapshotStore:
    """One file per test file: __snapshots__/<file>.snap. Each value is stored in PRPL's printed form."""

    def __init__(self, test_file):
        self.path = os.path.join(os.path.dirname(test_file), "__snapshots__", os.path.basename(test_file) + ".snap")
        self.entries = {}
        if os.path.exists(self.path):
            key, lines = None, []
            with open(self.path, encoding="utf-8") as f:
                for raw in f.read().splitlines():
                    if raw.startswith("== "):
                        if key is not None:
                            self.entries[key] = "\n".join(lines)
                        key, lines = raw[3:], []
                    elif raw.startswith("| ") or raw == "|":
                        lines.append(raw[2:])
            if key is not None:
                self.entries[key] = "\n".join(lines)
        self.used = set()

    def save(self, entries):
        os.makedirs(os.path.dirname(self.path), exist_ok=True)
        out = [f"# PRPL snapshots for {os.path.basename(self.path)[:-5]}. `prpl test --update` rewrites this file.", ""]
        for key in sorted(entries):
            out.append(f"== {key}")
            out += [("| " + ln) if ln else "|" for ln in entries[key].split("\n")]
            out.append("")
        with open(self.path, "w", encoding="utf-8") as f:
            f.write("\n".join(out))


class TestCtx:
    """What one test case may use while it runs."""

    def __init__(self, test, case_name, test_file, pkg_root, opts, store, level):
        self.tier, self.name, self.file, self.root = tier_of(test), case_name, test_file, pkg_root
        self.update, self.ci = getattr(opts, "update", False), getattr(opts, "ci", False)
        self.store, self.level = store, level
        self.mutant = getattr(opts, "active_mutant", None)
        self.cov_file = getattr(opts, "cov_file", None)
        self.count = 0
        self.mocks, self.tmpdirs, self.notes, self.writes = {}, [], [], {}

    def cleanup(self):
        for d in self.tmpdirs:
            shutil.rmtree(d, ignore_errors=True)


def guard(it, what, line):
    """S-TST-11: a unit test must not touch files, processes, or real services."""
    ctx = getattr(it, "test_ctx", None)
    if ctx is None or ctx.tier != "unit":
        return
    raise Fault("F007", line, f'E043: the unit test "{ctx.name}" uses {what}. Mark it @integration or @e2e, or use testing.mock.')


def make_module(it_module):
    """The members of std/testing, as VM built-ins."""

    def ctx_of(it, line, what):
        ctx = getattr(it, "test_ctx", None)
        if ctx is None:
            raise Fault("F007", line, f"testing.{what} works only inside a test")
        return ctx

    def snapshot(it, a, line):
        ctx = ctx_of(it, line, "snapshot")
        ctx.count += 1
        key = f"{ctx.name} #{ctx.count}" if len(a) < 2 else f"{ctx.name} / {a[1]}"
        got = a[0] if isinstance(a[0], str) else show(a[0])
        ctx.store.used.add(key)
        want = ctx.store.entries.get(key)
        if want is None:
            if ctx.ci:
                raise Fault("F001", line, f'the snapshot "{key}" is missing. Run prpl test without --ci to write it.')
            ctx.writes[key] = got
            ctx.notes.append(f'new snapshot "{key}"')
            return VOID
        if want != got:
            if ctx.update:
                ctx.writes[key] = got
                ctx.notes.append(f'updated snapshot "{key}"')
                return VOID
            diff = "\n".join(difflib.unified_diff(want.split("\n"), got.split("\n"), "snapshot", "now", lineterm="", n=1))
            raise Fault("F001", line, f'the snapshot "{key}" changed. Run prpl test --update if the change is right.\n{diff}')
        return VOID

    def tempdir(it, a, line):
        ctx = ctx_of(it, line, "tempdir")
        guard(it, "a temp folder", line)
        d = tempfile.mkdtemp(prefix="prpl-test-")
        ctx.tmpdirs.append(d)
        return d

    def mock(it, a, line):
        ctx = ctx_of(it, line, "mock")
        ctx.mocks[a[0]] = {"body": a[1], "status": a[2] if len(a) > 2 else 200}
        return VOID

    def mock_down(it, a, line):
        ctx = ctx_of(it, line, "mock_down")
        ctx.mocks[a[0]] = {"down": True}
        return VOID

    def run(it, a, line):
        ctx = ctx_of(it, line, "run")
        if ctx.tier != "e2e":
            raise Fault("F007", line, f'E043: testing.run starts a program, so the test "{ctx.name}" must be marked @e2e.')
        rel = a[0]
        opts = a[1] if len(a) > 1 and a[1] is not None else {}
        target = os.path.realpath(os.path.join(ctx.root, rel))
        if not target.startswith(os.path.realpath(ctx.root) + os.sep) and target != os.path.realpath(ctx.root):
            raise Fault("F007", line, f"testing.run: {rel} is outside the package")
        args = [show(x) if not isinstance(x, str) else x for x in (opts.get("args") or [])]
        env = dict(os.environ)
        env.pop("PRPL_MUTANT", None)
        env.pop("PRPL_COVERAGE", None)
        if ctx.mutant is not None:
            env["PRPL_MUTANT"] = str(ctx.mutant)
        if ctx.cov_file:
            env["PRPL_COVERAGE"] = ctx.cov_file
        for k, v in (opts.get("env") or {}).items():
            env[k] = v if isinstance(v, str) else show(v)
        argv = [sys.executable, VM, "run", target, "--level", str(ctx.level or 1), *(["--"] + args if args else [])]
        try:
            # No shell. argv is the VM, a path checked to be inside the package, and the test's arguments.
            p = subprocess.run(  # nosec B603
                argv, input=opts.get("stdin") or "", capture_output=True, text=True, cwd=ctx.root, env=env, timeout=60, check=False
            )
            code, out, err = p.returncode, p.stdout, p.stderr
        except subprocess.TimeoutExpired:
            code, out, err = 124, "", "stopped after 60 s"
        it.task.clock += 5
        return Record({"exit": code, "stdout": out, "stderr": err})

    return it_module(snapshot=snapshot, tempdir=tempdir, mock=mock, mock_down=mock_down, run=run)


def http_mock(it, url):
    """A mocked answer for http.get in this test, or None."""
    ctx = getattr(it, "test_ctx", None)
    if ctx is None:
        return None
    fx = ctx.mocks.get(url)
    if fx is None:
        return None
    if fx.get("down"):
        return Err(EnumVal("HttpError", "Down", [url]))
    return Record({"status": fx["status"], "body": fx["body"], "url": url})
