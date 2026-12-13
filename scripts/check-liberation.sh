#!/bin/sh
# Is vendor/liberation-fonts the published Liberation Fonts 2.1.5 (TrueType), and nothing else?
# (spec 0001 §3a and §9; SOURCES.md S87; needs curl and tar; runs on the Mac and in the devcontainer.)
# scripts/build-release.sh runs it first and stops when it fails.
#
#   scripts/check-liberation.sh   # fetches the archive, compares; exit 1 on any difference
#
# LIBERATION_ARCHIVE: a liberation-fonts-ttf-2.1.5.tar.gz already on disk (else it is fetched from
# the release on GitHub). Its checksum is checked either way.
set -eu
REPO=$(cd "$(dirname "$0")/.." && pwd)
SHA=7191c669bf38899f73a2094ed00f7b800553364f90e2637010a69c0e268f25d0
URL=https://github.com/liberationfonts/liberation-fonts/files/7261482/liberation-fonts-ttf-2.1.5.tar.gz
# What the copy keeps: the 12 faces, the licence and the authors. The archive's README.md, ChangeLog
# and TODO are left out: the build does not need them.
KEPT="AUTHORS LICENSE
LiberationMono-Bold.ttf LiberationMono-BoldItalic.ttf LiberationMono-Italic.ttf LiberationMono-Regular.ttf
LiberationSans-Bold.ttf LiberationSans-BoldItalic.ttf LiberationSans-Italic.ttf LiberationSans-Regular.ttf
LiberationSerif-Bold.ttf LiberationSerif-BoldItalic.ttf LiberationSerif-Italic.ttf LiberationSerif-Regular.ttf"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

if [ -n "${LIBERATION_ARCHIVE:-}" ]; then
	cp "$LIBERATION_ARCHIVE" "$tmp/fonts.tar.gz"
else
	curl -sSfL -o "$tmp/fonts.tar.gz" "$URL"
fi
if command -v sha256sum >/dev/null 2>&1; then
	have=$(sha256sum "$tmp/fonts.tar.gz" | cut -d' ' -f1)
else
	have=$(shasum -a 256 "$tmp/fonts.tar.gz" | cut -d' ' -f1)
fi
if [ "$have" != "$SHA" ]; then
	echo "check-liberation: the archive's SHA-256 is $have, not $SHA" >&2
	exit 1
fi

mkdir "$tmp/x" "$tmp/a"
tar xzf "$tmp/fonts.tar.gz" -C "$tmp/x"
for f in $KEPT; do
	if [ ! -f "$tmp/x/liberation-fonts-ttf-2.1.5/$f" ]; then
		echo "check-liberation: the archive has no $f (the list of what is kept is stale)" >&2
		exit 1
	fi
	cp "$tmp/x/liberation-fonts-ttf-2.1.5/$f" "$tmp/a/$f"
done
if ! diff -r "$tmp/a" "$REPO/vendor/liberation-fonts" >"$tmp/diff" 2>&1; then
	head -n 20 "$tmp/diff" >&2
	echo "check-liberation: vendor/liberation-fonts is not the release's files" >&2
	exit 1
fi
if find "$REPO/vendor/liberation-fonts" -type f -perm -u+x | grep . >&2; then
	echo "check-liberation: a file of vendor/liberation-fonts is executable" >&2
	exit 1
fi
echo "check-liberation: vendor/liberation-fonts is Liberation Fonts 2.1.5 TrueType ($SHA)"
