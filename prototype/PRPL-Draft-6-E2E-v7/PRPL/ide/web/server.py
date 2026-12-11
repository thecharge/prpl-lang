"""PRPL web IDE service: serves the IDE and passes /api and /lsp to the VM service."""

import asyncio
import os

import aiohttp
from aiohttp import WSMsgType, web

STATIC = os.path.join(os.path.dirname(os.path.abspath(__file__)), "static")
VM_URL = os.environ.get("VM_URL", "http://localhost:8700")
HOP = {"connection", "keep-alive", "transfer-encoding", "upgrade", "host", "content-length", "content-encoding"}


async def index(_req):
    return web.FileResponse(os.path.join(STATIC, "index.html"))


async def proxy_http(req):
    url = VM_URL + req.rel_url.path_qs
    headers = {k: v for k, v in req.headers.items() if k.lower() not in HOP}
    body = await req.read()
    async with req.app["client"].request(req.method, url, headers=headers, data=body) as r:
        data = await r.read()
        return web.Response(body=data, status=r.status, headers={k: v for k, v in r.headers.items() if k.lower() not in HOP})


async def proxy_ws(req):
    ws = web.WebSocketResponse(heartbeat=30)
    await ws.prepare(req)
    async with req.app["client"].ws_connect(VM_URL + req.rel_url.path_qs, heartbeat=30) as up:

        async def up_to_down():
            async for m in up:
                if m.type == WSMsgType.TEXT:
                    await ws.send_str(m.data)

        task = asyncio.create_task(up_to_down())
        try:
            async for m in ws:
                if m.type == WSMsgType.TEXT:
                    await up.send_str(m.data)
        finally:
            task.cancel()
    return ws


async def on_startup(app):
    app["client"] = aiohttp.ClientSession(timeout=aiohttp.ClientTimeout(total=600))


async def on_cleanup(app):
    await app["client"].close()


def make_app():
    app = web.Application(client_max_size=2 * 1024 * 1024)
    app.on_startup.append(on_startup)
    app.on_cleanup.append(on_cleanup)
    app.router.add_get("/", index)
    app.router.add_get("/lsp", proxy_ws)
    app.router.add_route("*", "/api/{tail:.*}", proxy_http)
    app.router.add_static("/static/", STATIC)
    return app


if __name__ == "__main__":
    # The IDE port is published by compose.
    web.run_app(make_app(), host=os.environ.get("PRPL_BIND") or None, port=int(os.environ.get("PORT", "8080")))
