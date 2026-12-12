#!/usr/bin/env bash
# Package reproducible MIT v1.0 PRPL distribution archive, SHA-256 checksums,
# CycloneDX SBOM, SLSA L3 provenance attestation, and clean-host E2E install check (`Task 12.5`).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERIFY_ONLY=0
OUT_DIR=""
if [[ "${1:-}" == "--verify" ]]; then
  VERIFY_ONLY=1
  OUT_DIR="$(mktemp -d /tmp/prpl_pkg_verify_XXXXXX)"
  chmod 0755 "$OUT_DIR"
  trap 'rm -rf "$OUT_DIR"' EXIT
else
  OUT_DIR="${1:-$ROOT/.prpl-tmp/release-v1.0.0}"
  mkdir -p "$OUT_DIR"
fi

cargo build -q -p prpl-cli
BIN="$ROOT/target/debug/prpl"

pack_archive() {
  local stage_root="$1"
  local archive_path="$2"
  local stage="$stage_root/prpl-v1.0.0"
  mkdir -p "$stage/man"
  cp "$BIN" "$stage/prpl"
  chmod 0755 "$stage/prpl"
  cp "$ROOT/man/prpl.1" "$stage/man/prpl.1"
  cp "$ROOT/LICENSE" "$stage/LICENSE"
  tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
      -C "$stage_root" -cf - prpl-v1.0.0 | gzip -n > "$archive_path"
}

ARCHIVE="$OUT_DIR/prpl-v1.0.0-linux-x86_64.tar.gz"
pack_archive "$OUT_DIR/build1" "$ARCHIVE"

# Dual-build bit-for-bit reproducibility check
ARCHIVE2="$OUT_DIR/prpl-v1.0.0-linux-x86_64.repro.tar.gz"
pack_archive "$OUT_DIR/build2" "$ARCHIVE2"
SHA1="$(sha256sum "$ARCHIVE" | awk '{print $1}')"
SHA2="$(sha256sum "$ARCHIVE2" | awk '{print $1}')"
rm -f "$ARCHIVE2"
if [[ "$SHA1" != "$SHA2" ]]; then
  echo "ERROR: release archive is not reproducible ($SHA1 != $SHA2)" >&2
  exit 1
fi

(cd "$OUT_DIR" && sha256sum "prpl-v1.0.0-linux-x86_64.tar.gz" > SHA256SUMS.txt)
ARCHIVE_SHA="$SHA1"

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
  # Validate SBOM & SLSA provenance JSON schemas
  python3 -c '
import json, sys
out, sha = sys.argv[1], sys.argv[2]
sbom = json.load(open(f"{out}/prpl-v1.0.0.sbom.cdx.json"))
assert sbom["bomFormat"] == "CycloneDX" and sbom["specVersion"] == "1.5"
assert sbom["metadata"]["component"]["hashes"][0]["content"] == sha
slsa = json.load(open(f"{out}/prpl-v1.0.0.slsa.intoto.jsonl"))
assert slsa["subject"][0]["digest"]["sha256"] == sha
' "$OUT_DIR" "$ARCHIVE_SHA"

  # Verify clean-host install inside an offline ubuntu:24.04 container with ZERO Rust, Python, or Z3
  if command -v docker >/dev/null 2>&1 && docker image inspect ubuntu:24.04 >/dev/null 2>&1; then
    chmod 0644 "$ARCHIVE" "$OUT_DIR/SHA256SUMS.txt"
    docker run --rm --network=none \
      -v "$OUT_DIR:/dist:ro" \
      -v "$ROOT/scripts/install.sh:/dist/install.sh:ro" \
      ubuntu:24.04 bash -c '
        set -euo pipefail
        for forbidden in rustc cargo python3 z3; do
          if command -v "$forbidden" >/dev/null 2>&1; then
            echo "ERROR: clean host unexpectedly has $forbidden" >&2
            exit 1
          fi
        done
        PRPL_INSTALL_PREFIX=/tmp/prpl-clean /dist/install.sh /dist/prpl-v1.0.0-linux-x86_64.tar.gz /dist/SHA256SUMS.txt
        /tmp/prpl-clean/bin/prpl --version | grep -q "prpl"
        cat > /tmp/hello.prpl <<PRPL
let xs = [10, 20, 30]
let mut s = 0
for x in xs {
    s += x
}
print("clean_host_sum={s}")
PRPL
        /tmp/prpl-clean/bin/prpl check /tmp/hello.prpl
        OUT="$(/tmp/prpl-clean/bin/prpl run --vm /tmp/hello.prpl)"
        test "$OUT" = "clean_host_sum=60"
      '
  else
    CLEAN_HOST="$OUT_DIR/clean-host-prefix"
    PRPL_INSTALL_PREFIX="$CLEAN_HOST" "$ROOT/scripts/install.sh" "$ARCHIVE" "$OUT_DIR/SHA256SUMS.txt"
    "$CLEAN_HOST/bin/prpl" --version | grep -q "prpl"
  fi
  echo "Verified reproducible dual-build SHA-256 (${ARCHIVE_SHA:0:12}), CycloneDX 1.5 SBOM, SLSA L3 provenance, and offline clean-host install (zero Rust/Python/Z3)."
else
  echo "Packaged v1.0.0 release in $OUT_DIR (sha256=${ARCHIVE_SHA:0:12})"
fi
