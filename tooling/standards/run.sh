#!/usr/bin/env bash
# Use the locked syntax parsers for source ownership checks and proof mutations.
set -euo pipefail
project="$(cd "$(dirname "$0")" && pwd)"
export UV_PROJECT_ENVIRONMENT="$project/../../target/standards-venv"
exec uv run --locked --project "$project" python -B "$@"
