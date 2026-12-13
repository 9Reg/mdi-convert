#!/bin/sh
# Reproduces the whole probe, headless, in containers: sh probes/krilla-patch/run.sh
# Results in probes/krilla-patch/out/ (gitignored); made-up data only.
set -eu
D="$(cd "$(dirname "$0")" && pwd)"
V="$(cd "$D/../../vendor/krilla" && pwd)"
docker run --rm --name mdi-krilla-patch -v "$D":/w/probes/krilla-patch -v "$V":/w/vendor/krilla:ro -w /w/probes/krilla-patch -v mdi-probe-cargo:/usr/local/cargo/registry rust:1.98.1-bookworm sh /w/probes/krilla-patch/inside.sh
# veraPDF: every example must pass, every wrong one must fail
for s in pdf wrong differs; do
  docker run --rm --name mdi-krilla-patch-vera -v "$D/out/$s":/data --entrypoint sh verapdf/cli -c 'V=$(command -v verapdf || ls /opt/verapdf/verapdf); $V --format text -v --flavour 2u /data' > "$D/out/vera-$s.txt" 2>&1 || true
done
echo "veraPDF, examples: $(grep -c '^PASS' "$D/out/vera-pdf.txt") pass, $(grep -c '^FAIL' "$D/out/vera-pdf.txt") fail (all must pass)"
echo "veraPDF, wrong on purpose: $(grep -c '^PASS' "$D/out/vera-wrong.txt") pass, $(grep -c '^FAIL' "$D/out/vera-wrong.txt") fail (all must fail)"
echo "veraPDF, Info's date differing from XMP's: $(grep -c '^PASS' "$D/out/vera-differs.txt") pass, $(grep -c '^FAIL' "$D/out/vera-differs.txt") fail (not a rule of PDF/A-2)"
echo "poppler read-back: $(grep -c 'PASS' "$D/out/check.txt") pass, $(grep -c 'FAIL' "$D/out/check.txt") fail"
cat "$D/out/memory.txt"
