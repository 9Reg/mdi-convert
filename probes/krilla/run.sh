#!/bin/sh
# Reproduces the whole probe from scratch, headless, in containers. Run: sh probes/krilla/run.sh
set -eu
D="$(cd "$(dirname "$0")" && pwd)"
RUST=rust:1.98.1-bookworm
mkdir -p "$D/out"
docker volume create mdi-probe-cargo >/dev/null
docker rm -f mdi-probe-build >/dev/null 2>&1 || true
docker run --name mdi-probe-build -v "$D":/w -w /w -v mdi-probe-cargo:/usr/local/cargo/registry \
  -e CARGO_TARGET_DIR=/w/target $RUST sh /w/inside.sh
docker rm -f mdi-probe-build >/dev/null
# veraPDF (published image verapdf/cli; its entrypoint is the CLI)
for f in main offset nodate plain patched-fixed; do
  [ -f "$D/out/$f.pdf" ] || continue
  echo "== veraPDF $f.pdf"
  docker run --rm --name mdi-probe-vera -v "$D/out":/data verapdf/cli --format text -v --flavour 2u "/data/$f.pdf" 2>&1 | head -30 || true
done > "$D/out/verapdf.txt"
docker run --rm verapdf/cli --version 2>&1 | head -3 >> "$D/out/verapdf.txt"
cat "$D/out/verapdf.txt"
