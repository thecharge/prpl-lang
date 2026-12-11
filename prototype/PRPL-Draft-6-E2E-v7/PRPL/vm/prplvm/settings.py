"""`cluster.toml`: the program's runtime settings (S-SET-1 to S-SET-8).

Only the application sets them. A library may hint with `[memory] hint` in its pkg.toml, or with @memory on a function.
"""

import json
import os
import queue
import threading
import tomllib

from .errors import CompileError

BACKENDS = ("auto", "tree", "slab")
SCHEMA = {
    "memory": {"backend": BACKENDS, "spill": ("disk", "none"), "budget": "size", "packages": "table"},
    "scheduler": {"mode": ("work_stealing", "pinned"), "cores": "cores"},
    "telemetry": {"mode": ("off", "file", "stream"), "file": "text", "endpoint": "text", "queue": "int"},
    "nodes": "any",
    "stages": "any",
}
UNITS = {"B": 1, "KB": 1024, "MB": 1024**2, "GB": 1024**3}


class Settings:
    def __init__(self):
        self.path = None
        self.backend, self.spill, self.budget = None, "disk", None
        self.packages = {}
        self.sched_mode, self.cores = "work_stealing", None
        self.tele_mode, self.tele_file, self.tele_endpoint, self.tele_queue = "off", "telemetry.jsonl", "stderr", 1000


def bad(path, msg, fix):
    return CompileError("E045", 1, msg, "cluster.toml sets how the program runs, so every key is checked.", fix, file=path)


def parse_size(v, path):
    if isinstance(v, int) and v > 0:
        return v
    if isinstance(v, str):
        for unit in ("GB", "MB", "KB", "B"):
            if v.upper().endswith(unit) and v[: -len(unit)].strip().isdigit():
                return int(v[: -len(unit)].strip()) * UNITS[unit]
    raise bad(path, f"budget = {v!r} is not a size", 'Write a size like budget = "64MB".')


def load(root):
    """Read cluster.toml next to the program, and check every key (E045)."""
    s = Settings()
    path = os.path.join(root, "cluster.toml")
    if not os.path.exists(path):
        return s
    s.path = path
    try:
        with open(path, "rb") as f:
            data = tomllib.load(f)
    except tomllib.TOMLDecodeError as e:
        raise bad(path, f"cluster.toml does not parse: {e}", "Fix the TOML syntax.") from None
    for section, body in data.items():
        if section not in SCHEMA:
            raise bad(path, f"[{section}] is not a cluster.toml section", f"Use one of: {', '.join(SCHEMA)}.")
        rules = SCHEMA[section]
        if rules == "any":
            continue
        for key, val in body.items():
            if key not in rules:
                raise bad(path, f"{section}.{key} is not a setting", f"[{section}] has: {', '.join(rules)}.")
            rule = rules[key]
            if isinstance(rule, tuple) and val not in rule:
                raise bad(path, f"{section}.{key} = {val!r} is not allowed", f"Use one of: {', '.join(rule)}.")
            if rule == "table":
                for pkg, b in val.items():
                    if b not in ("tree", "slab"):
                        raise bad(path, f"memory.packages.{pkg} = {b!r} is not a backend", "Use tree or slab.")
            if rule == "cores" and not (
                (isinstance(val, int) and val > 0) or (isinstance(val, list) and val and all(isinstance(c, int) and c >= 0 for c in val))
            ):
                raise bad(path, f"scheduler.cores = {val!r} is not valid", "Write a count like cores = 4, or a list like cores = [0, 1].")
            if rule == "int" and not (isinstance(val, int) and val > 0):
                raise bad(path, f"{section}.{key} must be a whole number above 0", f"Write {key} = 1000.")
            if rule == "text" and not isinstance(val, str):
                raise bad(path, f"{section}.{key} must be text", f'Write {key} = "...".')
    mem, sched, tele = data.get("memory", {}), data.get("scheduler", {}), data.get("telemetry", {})
    s.backend = mem.get("backend")
    s.spill = mem.get("spill", "disk")
    s.budget = parse_size(mem["budget"], path) if "budget" in mem else None
    if s.spill == "none" and s.budget is None:
        raise bad(path, 'spill = "none" needs a budget', 'Zero-storage mode needs a limit. Add budget = "64MB" under [memory].')
    s.packages = dict(mem.get("packages", {}))
    s.sched_mode = sched.get("mode", "work_stealing")
    cores = sched.get("cores")
    s.cores = len(cores) if isinstance(cores, list) else cores
    s.tele_mode = tele.get("mode", "off")
    s.tele_file = os.path.join(root, tele.get("file", "telemetry.jsonl"))
    s.tele_endpoint = tele.get("endpoint", "stderr")
    s.tele_queue = tele.get("queue", 1000)
    return s


def hints(loader):
    """Memory hints of libraries: [memory] hint in pkg.toml, or @memory("slab") on a function. Returns {package: backend}."""
    out = {}
    for pkg in loader.order:
        h = (pkg.config.get("memory") or {}).get("hint")
        own = os.path.join(pkg.root, "pkg.toml")
        if not h and os.path.exists(own) and not pkg.is_entry:
            with open(own, "rb") as f:
                h = (tomllib.load(f).get("memory") or {}).get("hint")
        if h:
            out[pkg.name] = h
        for item in pkg.all_items():
            for d in getattr(item, "decorators", None) or []:
                if d.name == "memory" and d.args and d.args[0].kind == "Str":
                    out.setdefault(pkg.name, "".join(p for p in d.args[0].parts if isinstance(p, str)))
    return out


def backend_of(settings, pkg_name):
    """S-SET-3: the app decides. A package without its own entry uses the program backend."""
    return settings.packages.get(pkg_name) or settings.backend or "auto"


def hint_warnings(settings, loader):
    """W002: a library hint that the app's settings do not follow."""
    out = []
    for name, h in sorted(hints(loader).items()):
        used = backend_of(settings, name)
        if used != h:
            out.append(f"W002: the package {name} hints the {h} backend, but this program runs it with {used}. cluster.toml decides.")
    return out


class Telemetry:
    """S-SET-6, S-SET-7: spans as JSON lines. Off by default. `stream` never blocks the program; a full queue drops spans."""

    def __init__(self, settings):
        self.mode = settings.tele_mode
        self.spans, self.dropped, self.sent = [], 0, 0
        self.settings = settings
        self.q = None
        if self.mode == "stream":
            self.q = queue.Queue(maxsize=settings.tele_queue)
            self.worker = threading.Thread(target=self.pump, daemon=True)
            self.worker.start()

    def span(self, name, start_ms, end_ms, parent=None, **attrs):
        if self.mode == "off":
            return None
        sid = f"{len(self.spans) + self.dropped + 1:016x}"
        rec = {
            "traceId": "0" * 31 + "1",
            "spanId": sid,
            "parentSpanId": parent,
            "name": name,
            "startTimeUnixNano": int(start_ms * 1e6),
            "endTimeUnixNano": int(end_ms * 1e6),
            "attributes": attrs,
        }
        if self.mode == "file":
            self.spans.append(rec)
        else:
            try:
                self.q.put_nowait(rec)
            except queue.Full:
                self.dropped += 1
        return sid

    def pump(self):
        while True:
            rec = self.q.get()
            if rec is None:
                return
            line = json.dumps(rec)
            ep = self.settings.tele_endpoint
            if ep == "stderr":
                import sys

                print(line, file=sys.stderr)
            else:
                with open(ep, "a", encoding="utf-8") as f:
                    f.write(line + "\n")
            self.sent += 1

    def close(self):
        if self.mode == "file":
            with open(self.settings.tele_file, "w", encoding="utf-8") as f:
                for rec in self.spans:
                    f.write(json.dumps(rec) + "\n")
            self.sent = len(self.spans)
        elif self.mode == "stream":
            self.q.put(None)
            self.worker.join(timeout=5)
