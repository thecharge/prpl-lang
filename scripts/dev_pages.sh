#!/usr/bin/env bash
# Build and serve the static GitHub Pages bundle (PRPL Books + Client-Side Browser WASM-JIT Web IDE).
# Port configuration priority:
#   1. CLI flags (`--port N`, `--host H`, `--strict-port`)
#   2. Shell env (`PRPL_PAGES_PORT`, `PORT`, `PRPL_PAGES_HOST`)
#   3. Optional `.env` file in repo root
#   4. Default `127.0.0.1:8080` (automatically picks the next free port if busy, unless `--strict-port`)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

load_dotenv() {
  local env_file="$ROOT_DIR/.env"
  [[ -f "$env_file" ]] || return 0
  while IFS= read -r line || [[ -n "$line" ]]; do
    line="${line%$'\r'}"
    [[ -z "$line" || "$line" =~ ^[[:space:]]*# ]] && continue
    if [[ "$line" =~ ^[[:space:]]*([A-Za-z_][A-Za-z0-9_]*)=(.*)$ ]]; then
      local key="${BASH_REMATCH[1]}"
      local val="${BASH_REMATCH[2]}"
      val="${val#\"}"
      val="${val%\"}"
      val="${val#\'}"
      val="${val%\'}"
      if [[ -z "${!key+x}" ]]; then
        export "$key=$val"
      fi
    fi
  done < "$env_file"
}

find_free_port() {
  local host="$1"
  local start_port="$2"
  local strict="$3"
  python3 - "$host" "$start_port" "$strict" <<'PY'
import socket, sys

host = sys.argv[1]
start = int(sys.argv[2])
strict = sys.argv[3] == "1"

def can_bind(h: str, p: int) -> bool:
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        s.bind((h, p))
        return True
    except OSError:
        return False
    finally:
        s.close()

if can_bind(host, start):
    print(start)
    sys.exit(0)

if strict:
    sys.stderr.write(f"error: {host}:{start} is already in use (--strict-port)\n")
    sys.exit(1)

for candidate in range(start + 1, min(start + 200, 65535)):
    if can_bind(host, candidate):
        print(candidate)
        sys.exit(0)

sys.stderr.write(f"error: no free port found in range {start}..{start + 199}\n")
sys.exit(1)
PY
}

load_dotenv

CHECK_ONLY=0
PRINT_PORT_ONLY=0
STRICT_PORT=0
CLI_HOST=""
CLI_PORT=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --check-only)
      CHECK_ONLY=1
      shift
      ;;
    --print-port)
      PRINT_PORT_ONLY=1
      shift
      ;;
    --strict-port)
      STRICT_PORT=1
      shift
      ;;
    -p|--port)
      CLI_PORT="${2:?missing value for --port}"
      shift 2
      ;;
    --port=*)
      CLI_PORT="${1#*=}"
      shift
      ;;
    --host)
      CLI_HOST="${2:?missing value for --host}"
      shift 2
      ;;
    --host=*)
      CLI_HOST="${1#*=}"
      shift
      ;;
    -h|--help)
      echo "Usage: ./scripts/dev_pages.sh [--port N] [--host H] [--strict-port] [--check-only]"
      echo "Env vars (or .env): PRPL_PAGES_PORT, PORT, PRPL_PAGES_HOST"
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
done

HOST="${CLI_HOST:-${PRPL_PAGES_HOST:-127.0.0.1}}"
REQ_PORT="${CLI_PORT:-${PRPL_PAGES_PORT:-${PORT:-8080}}}"

if [[ "$PRINT_PORT_ONLY" == "1" ]]; then
  find_free_port "$HOST" "$REQ_PORT" "$STRICT_PORT"
  exit 0
fi

python3 scripts/build_pages.py --check-links

if [[ "$CHECK_ONLY" == "1" ]]; then
  python3 scripts/build_pages.py --check-drift
  exit 0
fi

PORT="$(find_free_port "$HOST" "$REQ_PORT" "$STRICT_PORT")"
if [[ "$PORT" != "$REQ_PORT" ]]; then
  echo "Note: ${HOST}:${REQ_PORT} is already in use; switched to free port ${PORT}."
  echo "      (Configure via PRPL_PAGES_PORT, PORT, .env, or --port <N>)"
fi

echo "Serving PRPL Docs & Browser WASM-JIT Web IDE at http://${HOST}:${PORT}/"
echo "  - Home:          http://${HOST}:${PORT}/index.html"
echo "  - Web WASM IDE:  http://${HOST}:${PORT}/ide/index.html"
echo "  - Language Book: http://${HOST}:${PORT}/language/index.html"
exec python3 -m http.server "$PORT" --bind "$HOST" --directory "$ROOT_DIR/site"
