#!/usr/bin/env bash
# Fetch only the pinned Linux x86_64 fixtures under a fresh local directory.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d target/report-proxies.XXXXXXXX)
echo "Proxy fixtures and samples in $work"
url=https://security.ubuntu.com/ubuntu/pool/main/n/nginx/nginx_1.24.0-2ubuntu7.23_amd64.deb
release=https://github.com/envoyproxy/envoy/releases/download/v1.40.2/envoy-1.40.2-linux-x86_64
curl -fLsS --max-time 180 "$url" -o "$work/nginx.deb"
curl -fLsS --max-time 180 "$release" -o "$work/envoy"
(
  cd "$work"
  echo '55446abb0bdac0866b0d0d8df09cdee2ebcd575e89b985531329bf19b89615d3  nginx.deb' | sha256sum --check
  echo '1d64506e25c1844f146162ddb2ece7010fa4e784faddb40a079021491f1f03cc  envoy' | sha256sum --check
  dpkg-deb -x nginx.deb nginx
  chmod u+x envoy
)
python3 -B benchmarks/gateway/compare_reports.py "${PRPL:-target/release/prpl}" "$work" "$work/comparison.json"
