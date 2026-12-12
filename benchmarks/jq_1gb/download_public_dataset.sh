#!/usr/bin/env bash
# Download a real public 5-10+ GiB NDJSON dataset from GH Archive (https://www.gharchive.org/)
# for reproducing large-scale prpl-jq vs /usr/bin/jq streaming benchmarks.
#
# Usage:
#   ./benchmarks/jq_1gb/download_public_dataset.sh [OUT_DIR] [HOURS]
# Example (24 hours of public GitHub events -> ~5-8 GiB uncompressed NDJSON):
#   ./benchmarks/jq_1gb/download_public_dataset.sh /tmp/gharchive 24
# Example (48 hours -> ~10+ GiB uncompressed NDJSON):
#   ./benchmarks/jq_1gb/download_public_dataset.sh /tmp/gharchive 48
set -euo pipefail

OUT_DIR="${1:-/tmp/prpl_gharchive}"
HOURS="${2:-24}"
BASE_DATE="${GHARCHIVE_DATE:-2025-01-15}"

mkdir -p "$OUT_DIR"
OUT_FILE="$OUT_DIR/gharchive_${HOURS}h.ndjson"
: > "$OUT_FILE"

echo "Downloading ${HOURS} hour(s) of real public GH Archive NDJSON starting ${BASE_DATE}..."
echo "Source: https://data.gharchive.org/ (CC-BY-4.0 / public GitHub event stream)"

for ((h = 0; h < HOURS; h++)); do
  day_offset=$((h / 24))
  hour_of_day=$((h % 24))
  day_str="$(date -u -d "${BASE_DATE} + ${day_offset} days" +%Y-%m-%d)"
  url="https://data.gharchive.org/${day_str}-${hour_of_day}.json.gz"
  gz_path="$OUT_DIR/${day_str}-${hour_of_day}.json.gz"
  if [[ ! -f "$gz_path" ]]; then
    echo "  GET $url"
    curl -fSL --retry 3 "$url" -o "$gz_path"
  fi
  gzip -dc "$gz_path" >> "$OUT_FILE"
done

SIZE_BYTES="$(stat -c%s "$OUT_FILE")"
SIZE_GB="$(python3 -c "print(f'{${SIZE_BYTES} / (1024**3):.2f}')")"
echo "Ready: $OUT_FILE (${SIZE_GB} GiB)"
echo "Verify with:"
echo "  prpl-jq 'select(.type == \"PushEvent\") | .repo.name' \"$OUT_FILE\" | wc -l"
echo "  jq -c 'select(.type == \"PushEvent\") | .repo.name' \"$OUT_FILE\" | wc -l"
