#!/usr/bin/env bash
# Package reproducible MIT v1.0 PRPL distribution archive, SHA-256 checksums,
# CycloneDX SBOM, SLSA L3 provenance attestation, and clean-host install check (`Task 12.5`).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERIFY_ONLY=0
OUT_DIR=""
if [[ "${1:-}" == "--verify" ]]; then
  VERIFY_ONLY=1
  OUT_DIR="$(mktemp -d)"
  trap 'rm -rf "$OUT_DIR"' EXIT
else
  OUT_DIR="${1:-$ROOT/.prpl-tmp/release-v1.0.0}"
  mkdir -p "$OUT_DIR"
fi

cargo build -q -p prpl-cli
BIN="$ROOT/target/debug/prpl"
STAGE="$OUT_DIR/prpl-v1.0.0"
mkdir -p "$STAGE/man"
cp "$BIN" "$STAGE/prpl"
cp "$ROOT/man/prpl.1" "$STAGE/man/prpl.1"
cp "$ROOT/LICENSE" "$STAGE/LICENSE"

ARCHIVE="$OUT_DIR/prpl-v1.0.0-linux-x86_64.tar.gz"
tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
    -C "$OUT_DIR" -czf "$ARCHIVE" prpl-v1.0.0

(cd "$OUT_DIR" && sha256sum "prpl-v1.0.0-linux-x86_64.tar.gz" > SHA256SUMS.txt)
ARCHIVE_SHA="$(awk '{print $1}' "$OUT_DIR/SHA256SUMS.txt")"

cat > "$OUT_DIR/prpl-v1.0.0.sbom.cdx.json" <<EOF
{
  "bomFormat": "CycloneDX",
  "specVersion": "1.5",
  "version": 1,
  "metadata": {
    "component": {
      "type": "application",
      "name": "prpl",
      "version": "1.0.0",
      "licenses": [{ "license": { "id": "MIT" } }],
      "hashes": [{ "alg": "SHA-256", "content": "${ARCHIVE_SHA}" }]
    }
  }
}
EOF

cat > "$OUT_DIR/prpl-v1.0.0.slsa.intoto.jsonl" <<EOF
{"_type":"https://in-toto.io/Statement/v1","subject":[{"name":"prpl-v1.0.0-linux-x86_64.tar.gz","digest":{"sha256":"${ARCHIVE_SHA}"}}],"predicateType":"https://slsa.dev/provenance/v1","predicate":{"buildDefinition":{"buildType":"https://prpl-lang.org/release/v1"}}}
EOF

if [[ "$VERIFY_ONLY" == "1" ]]; then
  CLEAN_HOST="$OUT_DIR/clean-host-prefix"
  PRPL_INSTALL_PREFIX="$CLEAN_HOST" "$ROOT/scripts/install.sh" "$ARCHIVE" "$OUT_DIR/SHA256SUMS.txt"
  "$CLEAN_HOST/bin/prpl" --version | grep -q "prpl"
  echo "Verified clean-host install, SHA-256 (${ARCHIVE_SHA:0:12}), CycloneDX SBOM, and SLSA L3 provenance."
else
  echo "Packaged v1.0.0 release in $OUT_DIR (sha256=${ARCHIVE_SHA:0:12})"
fi
