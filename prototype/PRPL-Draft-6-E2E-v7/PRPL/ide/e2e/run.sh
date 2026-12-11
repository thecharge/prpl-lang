#!/usr/bin/env bash
# Builds and starts the stack with Docker Compose, then tests it as a user would.
# Needs Docker, and Python with Playwright and Chrome for the browser steps.
set -eo pipefail
cd "$(dirname "$0")/../.."
URL=${PRPL_URL:-http://localhost:${PRPL_IDE_PORT:-8080}}
docker compose up -d --build --wait
echo "== Sandbox of the VM container"
docker compose exec -T vm python3 - <<'PY'
import os, urllib.request
assert os.getuid() == 10001, "the VM must not run as root"
try:
    open("/app/x", "w")
    raise SystemExit("FAIL the VM files must be read-only")
except OSError:
    pass
try:
    urllib.request.urlopen("https://pypi.org", timeout=5)
    raise SystemExit("FAIL the VM container must have no internet")
except OSError:
    pass
print("PASS runs as uid 10001, read-only files, no internet")
PY
echo "== API and safety tests"
python3 ide/e2e/test_api.py --url "$URL"
echo "== Browser tests in headless Chrome"
python3 ide/e2e/test_ide.py --url "$URL"
[ "${1:-}" = "--down" ] && docker compose down
echo "The stack passed every check. Open $URL"
