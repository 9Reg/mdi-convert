#!/bin/sh
# Runs inside the rust container. Results: out/stock.txt, out/patched.txt, out/fonts.txt, out/geo.txt, out/fuzz*.txt, out/cost.txt
set -eu
ulimit -c 0
apt-get update -qq >/dev/null
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq fonts-liberation2 fonts-cantarell fonts-urw-base35 fonts-noto-color-emoji fonts-wqy-zenhei poppler-utils qpdf python3-fonttools patch >/dev/null
cd /w; rm -rf out; mkdir -p out/f out/stock out/patched out/font out/geo out/fuzz
cp /usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf out/f/
python3 fonts.py out/f
for p in /usr/share/fonts/opentype/cantarell/*.otf /usr/share/fonts/opentype/urw-base35/NimbusSans-Regular.otf /usr/share/fonts/opentype/urw-base35/StandardSymbolsPS.otf /usr/share/fonts/truetype/noto/NotoColorEmoji.ttf /usr/share/fonts/truetype/wqy/wqy-zenhei.ttc; do [ -f "$p" ] && cp "$p" out/f/; done
cargo build --release -q; cargo build --profile checked -q
B=target/release/krilla-limits; C=target/checked/krilla-limits
for n in $($B list); do timeout 120 $B run $n out/stock out/f 2>/dev/null || echo "$n	PROCESS DIED $?"; done > out/stock.txt
for i in out/f/*; do for x in 0 1; do case $i in *.ttc) ;; *) [ $x = 1 ] && continue ;; esac; timeout 120 $B font $i $x out/font 2>/dev/null || echo "$i $x	PROCESS DIED $?"; done; done > out/fonts.txt
for g in $($B geo out/geo out/f); do GEO=$g timeout 60 $B geo out/geo out/f || echo "$g=ABORT $?"; done > out/geo.txt 2> out/geo.err
timeout 900 $B fuzz out/f/LiberationSans-Regular.ttf 6000 out/fuzz > out/fuzz-ttf.txt 2>&1 || echo DIED $? >> out/fuzz-ttf.txt
timeout 900 $C fuzz out/f/LiberationSans-Regular.ttf 6000 out/fuzz > out/fuzz-ttf-checked.txt 2>&1 || echo DIED $? >> out/fuzz-ttf-checked.txt
timeout 900 $C fuzz out/f/NimbusSans-Regular.otf 6000 out/fuzz > out/fuzz-cff-checked.txt 2>&1 || echo DIED $? >> out/fuzz-cff-checked.txt
for k in baseline pages1doc pages_own soft5000 rgba5000 out/f/LiberationSans-Regular.ttf out/f/wqy-zenhei.ttc out/f/blank.ttf; do $B cost $k out/f; done > out/cost.txt 2>&1
# patched krilla: same probe, a copy of the crate with krilla-0.8.2.patch
rm -rf /tmp/p; mkdir /tmp/p; cp -R Cargo.toml src /tmp/p; cp -R /usr/local/cargo/registry/src/*/krilla-0.8.2 /tmp/p/krilla; (cd /tmp/p/krilla && patch -s -p1 < /w/krilla-0.8.2.patch)
printf '\n[patch.crates-io]\nkrilla = { path = "krilla" }\n' >> /tmp/p/Cargo.toml
(cd /tmp/p && CARGO_TARGET_DIR=/w/target/p cargo build --release -q --features patched)
P=target/p/release/krilla-limits
# with the validator's refusal ignored: what does veraPDF itself say of the inputs krilla refuses?
for n in $($P list); do KRILLA_NOVALIDATE=1 timeout 120 $P run $n out/patched out/f 2>/dev/null || echo "$n	PROCESS DIED $?"; done > out/patched.txt
for n in p_mode3 p_stencil p_stencil_pdfa p_matte p_clips40; do $P run $n out/patched out/f; done > out/patched-valid.txt 2>&1
for i in fs0002 fs0202 ps-lastresort; do KRILLA_NOVALIDATE=1 $P font out/f/$i.ttf 0 out/patched; done >> out/patched.txt 2>&1
$P cost stencil5000 out/f >> out/cost.txt 2>&1
for d in stock patched; do for p in out/$d/*.pdf; do case $p in *i_blank_bmp*) continue ;; esac; printf '%s\t' "$(basename $p .pdf)"; pdftotext -raw $p - 2>/dev/null | tr '\n\f' '| ' | head -c 60 | od -An -c | tr -s ' ' | tr -d '\n' | head -c 150; echo; done > out/text-$d.txt; done
for n in i_opacity0 i_opacity0_fillstroke i_clip0 i_clipzero i_blank i_blank_scaled; do printf "$n ink: "; pdftoppm -r 50 -gray out/stock/$n.pdf | tail -c +16 | tr -d '\377' | wc -c; pdftotext -bbox out/stock/$n.pdf - | grep '<word' | head -1; done > out/invisible.txt 2>&1
pdftotext -raw out/stock/i_blank_bmp.pdf - | tr -d '\n\f ' | wc -m >> out/invisible.txt
chmod -R a+r out
