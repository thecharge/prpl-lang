#!/usr/bin/env bash
# Launch or verify the hardened Docker Compose PRPL Web IDE backed by native `prpl` & `prpl lsp`.
# Port configuration priority:
#   1. CLI flags (`--port N`, `--host H`, `--strict-port`)
#   2. Shell env (`PRPL_IDE_PORT`, `PORT`, `PRPL_IDE_HOST`)
#   3. Optional `.env` file in repo root
#   4. Default `127.0.0.1:8080` (automatically picks the next free port if busy, unless `--strict-port`)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

source "$ROOT_DIR/scripts/preview_settings.sh"

CHECK_ONLY=0
STRICT_PORT=0
CLI_HOST=""
CLI_PORT=""
CANDIDATE_ARGS=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --check-only)
      CHECK_ONLY=1
      shift
      ;;
    --candidate)
      CANDIDATE_ARGS=(--candidate "${2:?missing compiler path}")
      shift 2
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
      echo "Usage: ./scripts/dev_ide.sh [--port N] [--host H] [--strict-port] [--check-only [--candidate PATH]]"
      echo "Env vars (or .env): PRPL_IDE_PORT, PORT, PRPL_IDE_HOST"
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 2
      ;;
  esac
done

if [[ "$CHECK_ONLY" == "1" ]]; then
  python3 -B ide/test_ide_api.py --docker "${CANDIDATE_ARGS[@]}"
  exit 0
fi

load_preview_settings IDE
HOST="${CLI_HOST:-${PRPL_IDE_HOST:-127.0.0.1}}"
REQ_PORT="${CLI_PORT:-${PRPL_IDE_PORT:-${PORT:-8080}}}"

EXTRA_ARGS=(--host "$HOST" --port "$REQ_PORT" --print-port)
if [[ "$STRICT_PORT" == "1" ]]; then
  EXTRA_ARGS+=(--strict-port)
fi
PORT="$("$ROOT_DIR/scripts/dev_pages.sh" "${EXTRA_ARGS[@]}")"
if [[ "$PORT" != "$REQ_PORT" ]]; then
  echo "Note: ${HOST}:${REQ_PORT} is already in use; switched to free port ${PORT}."
  echo "      (Configure via PRPL_IDE_PORT, PORT, .env, or --port <N>)"
fi

export PRPL_IDE_HOST="$HOST"
export PRPL_IDE_PORT="$PORT"
cargo build --release -p prpl-cli
python3 scripts/build_pages.py --check-links
echo "Starting hardened PRPL Web IDE at http://${HOST}:${PORT}/ide/"
export PRPL_IDE_BINARY_DIR="$ROOT_DIR/target/release"
exec docker compose --env-file /dev/null -f ide/compose.yaml up --build
