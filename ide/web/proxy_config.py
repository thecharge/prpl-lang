"""Static web and upstream API settings for the PRPL preview proxy."""

import os
from pathlib import Path

SITE_ROOT = Path(os.environ.get("PRPL_SITE_DIR", "/srv/site")).resolve()
API_UPSTREAM = os.environ.get("PRPL_API_UPSTREAM", "http://vm-api:8081").rstrip("/")
MAX_PROXY_BODY = 256 * 1024

MIME_MAP = {
    ".html": "text/html; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".mjs": "application/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".wasm": "application/wasm",
    ".svg": "image/svg+xml",
    ".ttf": "font/ttf",
    ".png": "image/png",
}


def listen_address():
    return os.environ.get("PRPL_WEB_HOST", "0.0.0.0"), int(
        os.environ.get("PRPL_WEB_PORT", "8080")
    )
