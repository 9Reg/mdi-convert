#!/bin/sh
# Runs inside the rust container.
set -eu
cd /w
rustc --version; cargo --version
apt-get update -qq >/dev/null
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq fonts-liberation2 poppler-utils qpdf file python3 >/dev/null
poppler_v=$(pdftotext -v 2>&1 | head -1); echo "$poppler_v"
mkdir -p out/fonts
cp /usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf /usr/share/fonts/truetype/liberation2/LiberationSerif-Regular.ttf out/fonts/
cargo build --release -q
./target/release/krilla-probe out out/fonts
# pure-Rust check: every build script in the dependency graph
cargo metadata --format-version 1 | python3 -c "
import json,sys
m=json.load(sys.stdin)
print('crates with build.rs:', sorted({p['name'] for p in m['packages'] for t in p['targets'] if 'custom-build' in t['kind']}))"

cargo tree -e normal,build | grep -E -- '-sys|\bcc v|cmake|pkg-config' || echo "no -sys/cc/cmake/pkg-config crates in cargo tree"
grep -l 'cc::\|cc =' $(ls -d /usr/local/cargo/registry/src/*/*/build.rs 2>/dev/null) 2>/dev/null | head || true
# G2: text, bbox, content stream
pdftotext out/main.pdf - | head -12
pdftotext -bbox out/main.pdf out/bbox.html
python3 check.py out/expected.json out/bbox.html
qpdf --qdf --object-streams=disable out/main.pdf out/main.qdf.pdf
grep -a -E 'TJ$' out/main.qdf.pdf | cut -c1-230 | head -20 > out/ops.txt
pdffonts out/main.pdf
pdfinfo out/main.pdf | head -12
# dates / metadata as written
grep -a -E '/(CreationDate|ModDate|Producer|Creator)|xmp:(CreateDate|ModifyDate|MetadataDate|CreatorTool)|pdf:Producer' out/main.qdf.pdf | head
for f in offset; do qpdf --qdf --object-streams=disable out/$f.pdf out/$f.qdf.pdf; grep -a -E '/(CreationDate|ModDate)|xmp:(CreateDate|ModifyDate|MetadataDate)' out/$f.qdf.pdf; done
# ToUnicode of the +30% run: glyph-to-Unicode map is independent of advances
grep -a -c 'beginbfchar\|beginbfrange' out/main.qdf.pdf || true
grep -a -A22 'beginbfchar' out/main.qdf.pdf | head -50 > out/tounicode.txt
pdftotext -raw out/main.pdf - | tr -d ' \n' | sed 's/^/stripped-of-spaces: /'
# date patch experiment: zone-less Created, Modified with offset
python3 patch_dates.py out/main.qdf.pdf out/patched.qdf.pdf
fix-qdf out/patched.qdf.pdf > out/patched-fixed.pdf   # qpdf's plain rewrite of this breaks 6.1.7.1-2
grep -a -E '/(CreationDate|ModDate)|xmp:(CreateDate|ModifyDate|MetadataDate)' out/patched-fixed.pdf | head -3 | cut -c1-120
# render compare
pdftoppm -r 150 -png -singlefile out/main.pdf out/poppler
./target/release/krilla-probe compare out/tiny-skia.png out/poppler.png
# musl static
rustup target add aarch64-unknown-linux-musl 2>&1 | tail -1
cargo build --release -q --target aarch64-unknown-linux-musl
file target/aarch64-unknown-linux-musl/release/krilla-probe
