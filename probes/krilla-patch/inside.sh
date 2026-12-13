#!/bin/sh
# Runs inside the rust container (run.sh): builds the probe on vendor/krilla, makes the PDFs, reads them back
# with poppler, and measures memory with and without the patch's chunk hunk. Results in out/.
set -eu
ulimit -c 0
apt-get update -qq >/dev/null
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq poppler-utils python3 >/dev/null
cd /w/probes/krilla-patch
rm -rf out
mkdir -p out
export CARGO_TARGET_DIR=/tmp/t
cargo build --release -q
B=/tmp/t/release/krilla-patch
$B make out
$B check out > out/check.txt
pdfinfo -isodates out/pdf/dates.pdf > out/pdfinfo-dates.txt
pdfinfo out/pdf/dates.pdf > out/pdfinfo-dates-default.txt
$B memory patched 20 10 > out/memory.txt
# a scratch copy of the crate with one function of the patch undone: a stream's chunk without room for it
rm -rf /tmp/np
mkdir -p /tmp/np
cp -R Cargo.toml Cargo.lock src /tmp/np/
cp -R /w/vendor/krilla /tmp/np/krilla
python3 -I nochunk.py /tmp/np
(cd /tmp/np && CARGO_TARGET_DIR=/tmp/t2 cargo build --release -q)
/tmp/t2/release/krilla-patch memory no-chunk-hunk 20 10 >> out/memory.txt
chmod -R a+r out
