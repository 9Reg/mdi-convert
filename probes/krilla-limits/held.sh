#!/bin/sh
# What krilla holds of each kind of object, headless, in a container: sh probes/krilla-limits/held.sh (made-up data; prints a table)
set -eu
D="$(cd "$(dirname "$0")" && pwd)"
docker run --rm --name mdi-krilla-held -v "$D":/w -w /w -v mdi-probe-cargo:/usr/local/cargo/registry rust:1.98.1-bookworm sh -c '
cargo build --release -q 2>&1 | grep -E "^error" -A12 | head -60
B=target/release/krilla-limits
for k in "page 1000" "page 10000" "glyphs 65534" "glyphs 655340" "draws 1000000" "draws 4000000" "path 100000" "path 400000" "clip 100000" "text 100000" "image 100000" "same 100000" "alpha 100000" "alpha 200000" "blend 100000" "opacity 100000" "pattern 20000" "pattern 100000" "mask 20000" "font 255" "font 1000" "bigimage 5000000" "bigimage 100000000" "bigcontent 100000" "bigcontent 1000000"; do $B held $k; done'
