#!/bin/sh
# Counts only. sh probes/krilla-limits/share.sh FONTDIR COUNT   (FONTDIR holds NNNN.ttf and pages.txt; PDFs go to FONTDIR/pdf; log: FONTDIR/share-fonts.txt)
set -eu
D="$(cd "$(dirname "$0")" && pwd)"; F="$1"; N="$2"
rm -rf "$F/pdf"; mkdir -p "$F/pdf"
docker run --rm --name mdi-share-fonts -v "$D":/w -v "$F":/fonts -w /w -v mdi-probe-cargo:/usr/local/cargo/registry rust:1.98.1-bookworm sh -c "ulimit -c 0; cargo build --release -q 2>&1 | grep -E '^(error|warning: unused)' -A5 | head -40; target/release/krilla-limits share-fonts /fonts $N /fonts/pages.txt /fonts/pdf" > "$F/share-fonts.txt" 2>&1
for s in vera-sample vera-odd; do
  docker run --rm --name mdi-share-vera -v "$F/pdf/$s":/data --entrypoint sh verapdf/cli -c 'V=$(command -v verapdf || ls /opt/verapdf/verapdf); $V --format text --flavour 2u /data' > "$F/vera-$s.txt" 2>&1 || true
  printf '%s: PASS %s FAIL %s\n' "$s" "$(grep -c '^PASS' "$F/vera-$s.txt")" "$(grep -c '^FAIL' "$F/vera-$s.txt")" >> "$F/share-fonts.txt"
done
