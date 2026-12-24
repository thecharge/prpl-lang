"""Build the three PRPL processes and display their loopback traffic on Linux."""
import argparse
from contextlib import ExitStack
import http.client
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent
FIELDS = ("time_ns", "workers", "clients", "queued", "open", "handled", "retries", "revision", "rejected")
TICK_HZ = os.sysconf("SC_CLK_TCK")
PAGE_KIB = os.sysconf("SC_PAGE_SIZE") // 1024


def compile_programs(cli, work):
    source = work / "gateway.c"
    for cmd in ([cli, "build", "lookup/main.prpl", "-o", work/"upstream"],
                [cli, "build", "--emit-c", "server.prpl", "-o", source],
                ["gcc", "-O2", "-std=c11", "-DPRPL_OBSERVE_HTTP", "-I", ROOT, source,
                 "-lm", "-pthread", "-o", work/"gateway"]):
        subprocess.run(cmd, check=True, cwd=ROOT, timeout=180, stdout=sys.stderr)


def host(pid):
    root = Path("/proc")/str(pid)
    stat = (root/"stat").read_text().rsplit(")", 1)[1].split()
    rss = int((root/"statm").read_text().split()[1]) * PAGE_KIB
    return dict(pid=pid, ticks=int(stat[11])+int(stat[12]), rss_kib=rss,
                tick_hz=TICK_HZ, observed_ns=time.monotonic_ns())


def healthy(port):
    client = http.client.HTTPConnection("127.0.0.1", port, timeout=.15)
    try:
        client.request("GET", "/health")
        response = client.getresponse()
        return response.status == 200 and json.loads(response.read(256)) == {"status": "ok"}
    except (OSError, ValueError, http.client.HTTPException):
        return False
    finally:
        client.close()


def stop(proc):
    if proc.poll() is not None:
        return
    proc.terminate()
    try:
        proc.wait(timeout=7)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()


def environment():
    env = {k: v for k, v in os.environ.items() if not k.startswith("GATEWAY_")}
    return env | dict(PRPL_OTEL_MODE="off", PRPL_THREADS="2")


class Demo:
    def __init__(self, work, port, stack):
        self.work = work
        self.port = port
        self.stack = stack
        self.children = {}
        self.stack.callback(self.shutdown)
        self.route = work/"route.json"
        self.revision = 0
        self.set_route("primary")
        for role in ("primary", "backup"):
            directory = work/role
            directory.mkdir()
            (directory/"daily.bin").write_bytes((role+"\n").encode() * 524288)
            self.toggle(role)
        self.start_gateway()

    def set_route(self, label):
        if label != "invalid":
            self.revision += 1
        pending = self.route.with_suffix(".new")
        pending.write_text(json.dumps(dict(revision=self.revision, backend=label)))
        pending.replace(self.route)

    def toggle(self, role):
        if role in self.children and self.children[role].poll() is None:
            stop(self.children[role])
            return
        port = self.port + (1 if role == "primary" else 2)
        proc = subprocess.Popen([self.work/"upstream", str(port), "", self.work/role],
                                env=environment(), stdout=subprocess.DEVNULL, start_new_session=True)
        self.children[role] = proc
        for _ in range(100):
            if proc.poll() is not None:
                break
            if healthy(port):
                return
            time.sleep(.02)
        raise RuntimeError(f"Could not start {role} on {port}")

    def shutdown(self):
        for proc in self.children.values():
            stop(proc)

    def start_gateway(self):
        read, write = os.pipe()
        self.pipe = self.stack.enter_context(os.fdopen(read, "rb", buffering=0))
        addresses = [f"127.0.0.1:{self.port+i}" for i in range(3)]
        env = environment() | {"GATEWAY_ROUTE_FILE": str(self.route)}
        with os.fdopen(write, "wb", buffering=0) as output:
            os.set_blocking(output.fileno(), False)
            self.gateway = subprocess.Popen([self.work/"gateway", *addresses], stdout=output,
                                            env=env, start_new_session=True)
        self.stack.callback(stop, self.gateway)

    def command(self, key):
        if key in ("p", "b"):
            self.toggle("primary" if key == "p" else "backup")
        elif key in ("1", "2", "i"):
            self.set_route({"1": "primary", "2": "backup", "i": "invalid"}[key])

    def sample(self, line, previous):
        metrics = dict(zip(FIELDS, map(int, line.split()[1:]), strict=True))
        metrics.update(host(self.gateway.pid))
        metrics.update(port=self.port, cpu=0.0, rate=0.0)
        if previous:
            elapsed = (metrics["observed_ns"]-previous["observed_ns"])/1e9
            seconds = (metrics["time_ns"]-previous["time_ns"])/1e9
            metrics["cpu"] = round(100*(metrics["ticks"]-previous["ticks"])/TICK_HZ/elapsed, 1)
            metrics["rate"] = round((metrics["handled"]-previous["handled"])/seconds, 1)
        for i, name in enumerate(("primary", "backup"), 1):
            proc = self.children[name]
            metrics[name] = proc.poll() is None and healthy(self.port+i)
        return metrics


def render(row):
    state = "reload rejected" if row["rejected"] else "current"
    queue = row["queued"] if row["queued"] >= 0 else "unavailable"
    def health(key):
        return "\033[92mUP\033[0m" if row[key] else "\033[91mDOWN\033[0m"
    return (
        "\033[H\033[2J\033[1;96mPRPL   /   GATEWAY\033[0m"
        f"    127.0.0.1:{row['port']}    pid {row['pid']}\n\n"
        f"  Primary {health('primary')}     Backup {health('backup')}     Report v{row['revision']}  {state}\n\n"
        f"  Clients {row['clients']:5}    Worker queue {queue:>5}    Open requests {row['open']:5}\n"
        f"  Handled {row['handled']:5}    Requests/s   {row['rate']:5}    GET retries   {row['retries']:5}\n"
        f"  Workers {row['workers']:5}    CPU          {row['cpu']:5}%   RSS {row['rss_kib']:9} KiB\n\n"
        "  GET /v1/priority/42     GET /v1/reports/daily\n\n"
        "  p primary on/off    b backup on/off    q quit\n"
        "  1 primary report    2 backup report    i invalid rule\n"
        "  Press Enter after a command. Fetch a report to apply the rule."
    )


def watch(demo, as_json):
    previous = None
    pending = b""
    inputs = [demo.pipe, sys.stdin]
    while True:
        ready, _, _ = select.select(inputs, [], [], 3)
        if not ready:
            raise TimeoutError("No gateway samples for three seconds")
        if sys.stdin in ready:
            command = sys.stdin.readline()
            if command.strip() == "q":
                return
            if not command:
                inputs.remove(sys.stdin)
            demo.command(command.strip())
        if demo.pipe not in ready:
            continue
        chunk = demo.pipe.read(4096)
        if not chunk:
            raise RuntimeError("The gateway exited")
        *lines, pending = (pending+chunk).split(b"\n")
        samples = [line for line in lines if line.startswith(b"sample ")]
        if samples:
            previous = demo.sample(samples[-1], previous)
            print(json.dumps(previous) if as_json else render(previous), flush=True)


def interrupted(*_):
    raise KeyboardInterrupt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", default="prpl")
    parser.add_argument("--port", type=int, default=8080)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    if not 1024 <= args.port <= 65533:
        parser.error("Choose three consecutive ports above 1023")
    signal.signal(signal.SIGTERM, interrupted)
    cli = Path(args.cli).resolve() if "/" in args.cli else args.cli
    try:
        with tempfile.TemporaryDirectory() as directory, ExitStack() as stack:
            work = Path(directory)
            compile_programs(cli, work)
            watch(Demo(work, args.port, stack), args.json)
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
