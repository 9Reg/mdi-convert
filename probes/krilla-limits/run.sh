#!/bin/sh
# Reproduces the whole probe, headless, in containers: sh probes/krilla-limits/run.sh
set -eu
D="$(cd "$(dirname "$0")" && pwd)"
docker run --rm --name mdi-krilla-limits -v "$D":/w -w /w -v mdi-probe-cargo:/usr/local/cargo/registry rust:1.98.1-bookworm sh /w/inside.sh
for s in stock patched font geo fuzz; do
  docker run --rm --name mdi-krilla-limits-vera -v "$D/out/$s":/data --entrypoint sh verapdf/cli -c 'V=$(command -v verapdf || ls /opt/verapdf/verapdf); $V --format text -v --flavour 2u /data' > "$D/out/vera-$s.txt" 2>&1 || true
done
