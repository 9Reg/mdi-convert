#!/usr/bin/env bash
# Publishes packaging/ (made by scripts/build-release.sh) as one commit on the orphan `dist`
# branch, tagged mdi-convert-<version>-<12-digit sha>, and pushes both. RENEW's
# scripts/update-mdi-convert.sh pulls the newest tag. Adapted from ../fpx-convert/scripts/publish-dist.sh.
#
# Run it where git can push (the host), after building on a clean `main` that matches
# origin/main: ./scripts/publish-dist.sh
# Publishing the same build again changes nothing. Written for bash 3.2 (macOS's /bin/bash).

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"
PACKAGING="$REPO_ROOT/packaging"

die() { echo "publish-dist: $*" >&2; exit 1; }

[ "$(git symbolic-ref --short HEAD 2>/dev/null)" = main ] || die "not on main"
[ -z "$(git status --porcelain)" ] || die "the working tree is not clean"
git fetch --quiet origin main
head="$(git rev-parse HEAD)"
[ "$head" = "$(git rev-parse origin/main)" ] || die "main is not at origin/main"
[ -f "$PACKAGING/BUILD_INFO.txt" ] || die "no packaging/BUILD_INFO.txt: run scripts/build-release.sh"
built="$(sed -n 's/^commit  *//p' "$PACKAGING/BUILD_INFO.txt")"
[ "$built" = "$head" ] || die "packaging/ was built from ${built:-an unknown commit}, not $head"
version="$(sed -n '1s/^mdi-convert //p' "$PACKAGING/BUILD_INFO.txt")"
[ -n "$version" ] || die "BUILD_INFO.txt does not name a version"
tag="mdi-convert-$version-${head:0:12}"
# A test build carries a stand-in for mdi-convert's own licence (spec 0003 §9): never published.
! grep -q 'TEST BUILD' "$PACKAGING/BUILD_INFO.txt" ||
    die "packaging/ is a TEST BUILD (MDI_LICENSE_FOR_TEST); it is not for release"
# Every binary ships with its licence record (spec 0003).
[ -f "$PACKAGING/SHA256SUMS" ] || die "no packaging/SHA256SUMS: run scripts/build-release.sh"
for arch in macos-arm64 linux-x86-64 linux-arm64; do
    [ -f "$PACKAGING/mdi-convert/$arch/mdi-convert" ] || die "no binary for $arch"
    [ -s "$PACKAGING/third-party/mdi-convert-$arch/entries.tsv" ] ||
        die "no licence record for $arch (third-party/mdi-convert-$arch/entries.tsv)"
done
(cd "$PACKAGING" && shasum -a 256 -c --quiet SHA256SUMS) || die "packaging/ does not match its SHA256SUMS"
grep -q '  BUILD_INFO.txt$' "$PACKAGING/SHA256SUMS" || die "SHA256SUMS does not cover BUILD_INFO.txt"
# SHA256SUMS must list every file of packaging/ (itself excepted): what is published is what the
# sums cover. (The check above proves each listed file's hash, and that it is there.)
listed="$(sed 's/^[0-9a-f]\{64\}  //' "$PACKAGING/SHA256SUMS" | LC_ALL=C sort)"
present="$(cd "$PACKAGING" && find . -type f ! -name SHA256SUMS ! -name .DS_Store | sed 's#^\./##' |
    LC_ALL=C sort)"
unlisted="$(comm -13 <(printf '%s\n' "$listed") <(printf '%s\n' "$present"))"
[ -z "$unlisted" ] || die "packaging/ holds files SHA256SUMS does not list: $(echo "$unlisted" | head -n 5 | tr '\n' ' ')"
# mdi-convert's own line must carry the licence the commit declares, not a test stand-in, whatever
# BUILD_INFO says (crates.io's legacy `/` read as OR, as scripts/licence-record.py does). With no
# `license` at the commit, mdi-convert is private and its line says so (spec 0003 §9).
# Reading it takes Python 3.11+ (tomllib); macOS's own /usr/bin/python3 is older.
python3 -I -c 'import tomllib' 2>/dev/null ||
    die "python3 ($(command -v python3 || echo none)) has no tomllib: put Python 3.11+ first on PATH (e.g. /opt/homebrew/bin)"
own="$(git show "$head:Cargo.toml" | python3 -I -c '
import sys, tomllib
lic = tomllib.loads(sys.stdin.read()).get("package", {}).get("license", "")
if not isinstance(lic, str):
    sys.exit("license is not a plain string")
print(lic)
' | sed 's#[[:space:]]*/[[:space:]]*# OR #g')" || die "cannot read license from Cargo.toml at $head"
[ -n "$own" ] || own=LicenseRef-mdi-convert-private
for arch in macos-arm64 linux-x86-64 linux-arm64; do
    line="$(awk -F'\t' '$1 == "mdi-convert" { print $3 }' "$PACKAGING/third-party/mdi-convert-$arch/entries.tsv")"
    [ "$line" = "$own" ] || die "$arch: mdi-convert's line says ${line:-nothing}, Cargo.toml says $own"
    # Private: its own source is named on its line, never published in source/.
    if [ "$own" = LicenseRef-mdi-convert-private ]; then
        for f in "$PACKAGING/third-party/mdi-convert-$arch/source/mdi-convert-"*; do
            [ ! -e "$f" ] || die "$arch: mdi-convert is private, but source/ holds ${f##*/}"
        done
    fi
done

# Build the tree in a scratch index, so the checkout and its index are never touched.
index="$(mktemp -d)/index"
trap 'rm -rf "$(dirname "$index")"' EXIT
(cd "$PACKAGING" && find . -type f ! -name .DS_Store | sed 's#^\./##' | LC_ALL=C sort |
    GIT_INDEX_FILE="$index" git --git-dir="$REPO_ROOT/.git" --work-tree=. update-index --add --stdin)
tree="$(GIT_INDEX_FILE="$index" git write-tree)"

parent=""
if git ls-remote --exit-code --heads origin dist >/dev/null; then
    git fetch --quiet origin dist
    parent="$(git rev-parse FETCH_HEAD)"
fi

if [ -n "$parent" ] && [ "$(git rev-parse "$parent^{tree}")" = "$tree" ]; then
    commit="$parent"
    echo "==> dist already holds this build ($commit)"
else
    message="mdi-convert $version (${head:0:12})

Release build of main at $head: binaries for macOS arm64, Linux x86-64
and Linux arm64, each with its licence record in third-party/ (licence
texts and sources of everything linked in, spec 0003). BUILD_INFO.txt
names the toolchain and the link evidence; SHA256SUMS the files."
    if [ -n "$parent" ]; then
        commit="$(git commit-tree "$tree" -p "$parent" -m "$message")"
    else
        commit="$(git commit-tree "$tree" -m "$message")"
    fi
    echo "==> new dist commit $commit"
fi

if git ls-remote --exit-code --tags origin "refs/tags/$tag" >/dev/null; then
    git fetch --quiet origin "refs/tags/$tag:refs/tags/$tag"
fi
if git rev-parse --quiet --verify "refs/tags/$tag" >/dev/null; then
    [ "$(git rev-parse "$tag^{tree}")" = "$tree" ] ||
        die "tag $tag already exists with different content"
    commit="$(git rev-parse "$tag^{commit}")"
    echo "==> tag $tag already points at this build"
else
    git tag -a "$tag" -m "mdi-convert $version, built from $head" "$commit"
    echo "==> tagged $tag"
fi

git push origin "$commit:refs/heads/dist" "refs/tags/$tag"
echo "==> pushed dist ($commit) and $tag"
