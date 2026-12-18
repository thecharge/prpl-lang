"""Resource limits and environment settings for the VM API."""

import os
import re

PRPL_BIN = os.environ.get("PRPL_BIN", "prpl")
MAX_BODY_BYTES = 256 * 1024
MAX_WRITTEN_FILE_BYTES = 128 * 1024
MAX_WRITTEN_TOTAL_BYTES = 512 * 1024
MAX_WRITTEN_FILES = 32
CMD_TIMEOUT_SEC = 10
SOCKET_TIMEOUT_SEC = 15.0
MAX_CONCURRENT_WORKERS = int(os.environ.get("PRPL_IDE_MAX_WORKERS", "4"))
SAFE_STAGE_RE = re.compile(r"^[A-Za-z0-9_.-]{1,64}$")
ALLOWED_ORIGIN_HOSTS = {
    h.strip().lower()
    for h in os.environ.get("PRPL_IDE_ALLOWED_ORIGINS", "127.0.0.1,localhost").split(
        ","
    )
    if h.strip()
}


def listen_address():
    return os.environ.get("PRPL_IDE_HOST", "127.0.0.1"), int(
        os.environ.get("PRPL_IDE_PORT", "8081")
    )


def sandbox_env() -> dict[str, str]:
    """Build a minimal scrubbed environment blocking host secret exfiltration."""
    return {
        "PATH": os.environ.get("PATH", "/usr/local/bin:/usr/bin:/bin"),
        "PRPL_VM_SANDBOX": "1",
        "LANG": "C.UTF-8",
    }
