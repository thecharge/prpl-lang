#!/usr/bin/env bash
# Read repository policy without invoking any workflow.
set -euo pipefail
case "$(git remote get-url --push "${1:-origin}")" in
    https://github.com/thecharge/prpl-lang|https://github.com/thecharge/prpl-lang.git|git@github.com:thecharge/prpl-lang.git) ;;
    *) echo "Unexpected release remote" >&2; exit 1 ;;
esac
test "$(gh api repos/thecharge/prpl-lang/actions/permissions --jq .enabled)" = false || {
    echo "Cannot confirm GitHub Actions is disabled. Stopping before push." >&2
    exit 1
}
