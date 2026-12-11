"""PRPL VM service: the real `prpl` command behind an HTTP API, and the language server over WebSocket.

Every command runs the unchanged VM as a child process, with a time limit and memory limit.
Projects live in WORKSPACES. Only the commands in COMMANDS can run.
"""

import asyncio
import json
import os
import re
import resource
import shutil
import sys
import tempfile
import time

from aiohttp import WSMsgType, web

APP = os.environ.get("PRPL_HOME", os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..")))
VM = os.path.join(APP, "vm", "prpl")
WORKSPACES = os.environ.get("PRPL_WORKSPACES", "/workspaces")
TEMPLATES = {"book": os.path.join(APP, "book"), "examples": os.path.join(APP, "examples"), "scratch": None}
NAME = re.compile(r"^[a-z0-9][a-z0-9-]{0,40}$")
COMMANDS = {
    # command: (time limit in seconds, flags it accepts)
    "run": (30, {"level", "memory", "trace", "seed", "fail_stage", "args"}),
    "test": (120, {"level", "seed", "coverage", "tier", "update", "ci"}),
    "check": (30, {"level"}),
    "fmt": (30, {"level"}),
    "ast": (30, {"level"}),
    "sec": (30, {"level"}),
    "profile": (60, {"level", "memory", "seed"}),
    "prove": (120, {"level", "bound"}),
    "doc": (120, {"level"}),
    "mutate": (300, {"level", "min"}),
    "shake": (30, {"level"}),
    "fix": (30, {"level"}),
    "lock": (30, {"level"}),
}
STAGE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]{0,63}$")
CPU_LIMIT = int(os.environ.get("PRPL_RUN_CPU_SECONDS", "300"))
SCRATCH = 'print("Hello from PRPL")\n'


def project_dir(name):
    if not NAME.match(name or ""):
        raise web.HTTPBadRequest(text="A project name has lowercase letters, digits, and dashes.")
    path = os.path.join(WORKSPACES, name)
    if not os.path.isdir(path):
        raise web.HTTPNotFound(text=f"No project named {name}.")
    return path


def safe_path(root, rel):
    """A path inside the project, or an error. No `..` escapes and no links out."""
    if not rel or rel.startswith("/") or "\x00" in rel:
        raise web.HTTPBadRequest(text="Give a path inside the project.")
    full = os.path.realpath(os.path.join(root, rel))
    if not full.startswith(os.path.realpath(root) + os.sep):
        raise web.HTTPBadRequest(text="The path leaves the project.")
    return full


def seed_workspaces():
    os.makedirs(WORKSPACES, exist_ok=True)
    for name, src in TEMPLATES.items():
        dst = os.path.join(WORKSPACES, name)
        if os.path.exists(dst):
            continue
        if src is None:
            os.makedirs(dst)
            with open(os.path.join(dst, "main.prpl"), "w", encoding="utf-8") as f:
                f.write(SCRATCH)
        else:
            shutil.copytree(src, dst, ignore=shutil.ignore_patterns("__pycache__", "*.csv.out"))


def limits():
    """Runs in the child before the VM starts. Memory is limited by the container (compose mem_limit)."""
    resource.setrlimit(resource.RLIMIT_CPU, (CPU_LIMIT, CPU_LIMIT))
    os.setsid()


# ---- HTTP API
routes = web.RouteTableDef()


@routes.get("/api/health")
async def health(_req):
    try:
        import z3  # noqa: F401

        prover = True
    except ImportError:
        prover = False
    return web.json_response({"ok": True, "vm": VM, "prover": prover, "workspaces": WORKSPACES, "commands": sorted(COMMANDS)})


@routes.get("/api/projects")
async def projects(_req):
    names = sorted(n for n in os.listdir(WORKSPACES) if os.path.isdir(os.path.join(WORKSPACES, n)))
    return web.json_response(names)


@routes.post("/api/projects")
async def new_project(req):
    body = await req.json()
    name, template = body.get("name", ""), body.get("template", "scratch")
    if not NAME.match(name):
        raise web.HTTPBadRequest(text="A project name has lowercase letters, digits, and dashes.")
    if template not in TEMPLATES:
        raise web.HTTPBadRequest(text=f"Templates: {', '.join(TEMPLATES)}.")
    dst = os.path.join(WORKSPACES, name)
    if os.path.exists(dst):
        raise web.HTTPConflict(text=f"{name} exists.")
    if TEMPLATES[template]:
        shutil.copytree(TEMPLATES[template], dst)
    else:
        os.makedirs(dst)
        with open(os.path.join(dst, "main.prpl"), "w", encoding="utf-8") as f:
            f.write(SCRATCH)
    return web.json_response({"name": name}, status=201)


@routes.get("/api/projects/{p}/files")
async def files(req):
    root = project_dir(req.match_info["p"])
    out = []
    for d, dirs, names in os.walk(root):
        dirs[:] = sorted(x for x in dirs if not x.startswith(".") and x != "__pycache__")
        for n in sorted(names):
            if n.startswith("."):
                continue
            rel = os.path.relpath(os.path.join(d, n), root)
            out.append({"path": rel, "size": os.path.getsize(os.path.join(d, n))})
    return web.json_response(out)


@routes.get("/api/projects/{p}/file")
async def read_file(req):
    root = project_dir(req.match_info["p"])
    full = safe_path(root, req.query.get("path", ""))
    if not os.path.isfile(full):
        raise web.HTTPNotFound(text="No such file.")
    with open(full, encoding="utf-8", errors="replace") as f:
        return web.Response(text=f.read(), content_type="text/plain")


@routes.put("/api/projects/{p}/file")
async def write_file(req):
    root = project_dir(req.match_info["p"])
    full = safe_path(root, req.query.get("path", ""))
    text = await req.text()
    if len(text) > 1_000_000:
        raise web.HTTPRequestEntityTooLarge(max_size=1_000_000, actual_size=len(text))
    os.makedirs(os.path.dirname(full), exist_ok=True)
    with open(full, "w", encoding="utf-8") as f:
        f.write(text)
    return web.json_response({"saved": req.query["path"], "bytes": len(text.encode())})


@routes.delete("/api/projects/{p}/file")
async def delete_file(req):
    root = project_dir(req.match_info["p"])
    full = safe_path(root, req.query.get("path", ""))
    if os.path.isfile(full):
        os.remove(full)
    return web.json_response({"deleted": req.query["path"]})


def build_argv(command, target, flags):
    limit, allowed = COMMANDS[command]
    argv = [sys.executable, VM, command, target]
    for k, v in (flags or {}).items():
        if k not in allowed or v in (None, False, ""):
            continue
        if k in ("trace", "coverage", "update", "ci"):
            argv.append(f"--{k}")
        elif k == "tier" and v in ("unit", "integration", "e2e"):
            argv += ["--tier", v]
        elif k in ("level", "seed", "bound"):
            argv += [f"--{k}", str(int(v))]
        elif k == "min":
            argv += ["--min", str(float(v))]
        elif k == "memory" and v in ("auto", "tree", "slab"):
            argv += ["--memory", v]
        elif k == "fail_stage" and isinstance(v, str) and STAGE.match(v):
            argv += ["--fail-stage", v]
    args = (flags or {}).get("args") if "args" in allowed else None
    if isinstance(args, list) and args:
        if len(args) > 32 or any(not isinstance(a, str) or len(a) > 512 or "\x00" in a for a in args):
            raise web.HTTPBadRequest(text="Program inputs: at most 32 pieces of text, each up to 512 characters.")
        argv += ["--", *args]  # after --, an input that starts with a dash is still an input
    return argv, limit


@routes.post("/api/projects/{p}/run")
async def run(req):
    root = project_dir(req.match_info["p"])
    body = await req.json()
    command = body.get("command")
    if command not in COMMANDS:
        raise web.HTTPBadRequest(text=f"Commands: {', '.join(sorted(COMMANDS))}.")
    target = body.get("path") or "."
    if target != ".":
        safe_path(root, target)
    if command in ("doc", "mutate") and target.endswith(".prpl") and os.path.exists(os.path.join(root, "pkg.toml")):
        target = "."  # these work on the whole package
    argv, limit = build_argv(command, target, body.get("flags"))
    # HOME points at the container's private tmpfs. Nothing else is shared there.
    env = {"PATH": "/usr/local/bin:/usr/bin:/bin", "HOME": tempfile.gettempdir(), "LANG": "C.UTF-8", "PYTHONDONTWRITEBYTECODE": "1"}
    t0 = time.perf_counter()
    proc = await asyncio.create_subprocess_exec(
        *argv, cwd=root, env=env, stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE, preexec_fn=limits
    )
    try:
        out, err = await asyncio.wait_for(proc.communicate(), timeout=limit)
        code = proc.returncode
    except TimeoutError:
        os.killpg(proc.pid, 9)
        out, err = await proc.communicate()
        code, err = 124, err + f"\nStopped after {limit} s.".encode()
    return web.json_response(
        {
            "command": " ".join(["prpl", *argv[2:]]),
            "exit": code,
            "ms": round((time.perf_counter() - t0) * 1000),
            "stdout": out.decode("utf-8", "replace")[-200_000:],
            "stderr": err.decode("utf-8", "replace")[-50_000:],
        }
    )


@routes.get("/api/reference/{name}")
async def reference(req):
    files = {"syntax": "PRPL-Syntax.md", "llms": "llms.txt", "spec": "SPEC.md", "backlog": "BACKLOG.md"}
    name = req.match_info["name"]
    if name not in files:
        raise web.HTTPNotFound()
    with open(os.path.join(APP, files[name]), encoding="utf-8") as f:
        return web.Response(text=f.read(), content_type="text/plain")


# ---- language server over WebSocket: one `prpl lsp` process per connection
@routes.get("/lsp")
async def lsp(req):
    root = project_dir(req.query.get("project", ""))
    ws = web.WebSocketResponse(heartbeat=30)
    await ws.prepare(req)
    proc = await asyncio.create_subprocess_exec(
        sys.executable,
        VM,
        "lsp",
        cwd=root,
        stdin=asyncio.subprocess.PIPE,
        stdout=asyncio.subprocess.PIPE,
        preexec_fn=limits,
        limit=16 * 1024 * 1024,
    )

    async def server_to_client():
        while True:
            length = 0
            while True:
                line = await proc.stdout.readline()
                if not line:
                    return
                line = line.decode().strip()
                if not line:
                    break
                if line.lower().startswith("content-length:"):
                    length = int(line.split(":", 1)[1])
            body = await proc.stdout.readexactly(length)
            await ws.send_str(body.decode("utf-8"))

    pump = asyncio.create_task(server_to_client())
    try:
        async for msg in ws:
            if msg.type != WSMsgType.TEXT:
                continue
            data = msg.data.encode("utf-8")
            json.loads(data)  # only JSON-RPC messages pass
            proc.stdin.write(f"Content-Length: {len(data)}\r\n\r\n".encode() + data)
            await proc.stdin.drain()
    finally:
        pump.cancel()
        if proc.returncode is None:
            proc.kill()
        await proc.wait()
    return ws


def make_app():
    seed_workspaces()
    app = web.Application(client_max_size=2 * 1024 * 1024)
    app.add_routes(routes)
    return app


if __name__ == "__main__":
    # The VM port is only on the internal compose network.
    web.run_app(make_app(), host=os.environ.get("PRPL_BIND") or None, port=int(os.environ.get("PORT", "8700")))
