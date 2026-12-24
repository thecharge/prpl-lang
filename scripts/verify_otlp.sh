#!/usr/bin/env bash
# Test the local trace receiver on the Linux x86-64 qualification host.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
dest=target/collector-0.123.0
if [[ ! -x "$dest/otelcol" ]]; then
    mkdir -p "$dest"
    (
        cd "$dest"
        archive=otelcol_0.123.0_linux_amd64.tar.gz
        if [[ ! -f "$archive" ]]; then
            curl --fail --location --proto '=https' --max-time 120 --retry 2 --remove-on-error \
                "https://github.com/open-telemetry/opentelemetry-collector-releases/releases/download/v0.123.0/$archive" -o "$archive"
        fi
        printf '%s  %s\n' ecd1391b3395f325cfa7f15bf7f7b3ef46a893ca95e5d943b4167f758351691e "$archive" | sha256sum -c
        tar -xzf "$archive" otelcol
    )
fi
python3 -B tests/hooks/test_otlp_export.py "$1"
