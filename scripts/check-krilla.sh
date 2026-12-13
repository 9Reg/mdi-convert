#!/bin/sh
# Is vendor/krilla the published krilla 0.8.2 with vendor/krilla-0.8.2.patch, and nothing else?
# (spec 0001 §9; needs curl, tar, patch and git; runs on the Mac and in the devcontainer.)
# scripts/build-release.sh runs it first and stops when it fails. It also fails on an executable bit or
# text after the patch's last hunk.
#
#   scripts/check-krilla.sh                # fetches the crate, compares; exit 1 on any difference
#   scripts/check-krilla.sh --write-patch  # after an edit in vendor/krilla: writes the patch anew, then compares
#
# KRILLA_CRATE: a krilla-0.8.2.crate already on disk (else it is fetched from crates.io). Its
# checksum is checked either way.
set -eu
REPO=$(cd "$(dirname "$0")/.." && pwd)
SHA=27da593198b20eeba65caeb73c2bbeec3e53ab08fa549898312ce81c4fce5e33
URL=https://static.crates.io/crates/krilla/krilla-0.8.2.crate
PATCH=$REPO/vendor/krilla-0.8.2.patch
# What the copy leaves out: the build does not need it.
LEFT_OUT="Cargo.lock Cargo.toml.orig .cargo_vcs_info.json README.md examples icc/README.md
src/configure/README.md src/configure/PDF_A1.md src/configure/PDF_A2.md src/configure/PDF_A3.md
src/configure/PDF_A4.md src/configure/PDF_UA1.md"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

if [ -n "${KRILLA_CRATE:-}" ]; then
	cp "$KRILLA_CRATE" "$tmp/krilla.crate"
else
	curl -sSfL -o "$tmp/krilla.crate" "$URL"
fi
if command -v sha256sum >/dev/null 2>&1; then
	have=$(sha256sum "$tmp/krilla.crate" | cut -d' ' -f1)
else
	have=$(shasum -a 256 "$tmp/krilla.crate" | cut -d' ' -f1)
fi
if [ "$have" != "$SHA" ]; then
	echo "check-krilla: the crate's SHA-256 is $have, not $SHA" >&2
	exit 1
fi

mkdir "$tmp/x"
tar xzf "$tmp/krilla.crate" -C "$tmp/x"
mv "$tmp/x/krilla-0.8.2" "$tmp/a"
for f in $LEFT_OUT; do
	if [ ! -e "$tmp/a/$f" ]; then
		echo "check-krilla: the crate has no $f (the list of what is left out is stale)" >&2
		exit 1
	fi
	rm -r "${tmp:?}/a/$f"
done

# The patch as vendor/krilla asks for it. git diff says 1 when there are differences; no dates or host
# paths are written. It records modes too, so an executable bit shows.
cp -R "$REPO/vendor/krilla" "$tmp/b"
(cd "$tmp" && git diff --no-index --no-prefix --no-color a b) >"$tmp/new.patch" || [ $? = 1 ]
if [ "${1:-}" = --write-patch ]; then
	cp "$tmp/new.patch" "$PATCH"
fi
# `patch` ignores text after the last hunk, so the file is compared whole (the `index` lines
# carry hash lengths that differ between git versions, and are left out).
grep -v '^index ' "$tmp/new.patch" >"$tmp/new.cmp" || true
grep -v '^index ' "$PATCH" >"$tmp/file.cmp" || true
if ! cmp -s "$tmp/new.cmp" "$tmp/file.cmp"; then
	diff "$tmp/file.cmp" "$tmp/new.cmp" | head -n 20 >&2 || true
	echo "check-krilla: vendor/krilla-0.8.2.patch is not what vendor/krilla differs from the crate by" >&2
	exit 1
fi

(cd "$tmp/a" && patch -s -p1 <"$PATCH")
if find "$tmp/a" -name '*.orig' -o -name '*.rej' | grep . >&2; then
	echo "check-krilla: the patch did not apply exactly" >&2
	exit 1
fi
if ! diff -r "$tmp/a" "$REPO/vendor/krilla" >"$tmp/diff" 2>&1; then
	head -n 40 "$tmp/diff" >&2
	echo "check-krilla: vendor/krilla is not the crate with the patch" >&2
	exit 1
fi
echo "check-krilla: vendor/krilla is krilla 0.8.2 ($SHA) with vendor/krilla-0.8.2.patch"
