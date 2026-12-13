#!/usr/bin/env bash
# Builds a release of mdi-convert for its three targets and its licence record (spec 0003), into
# packaging/ in the layout of the `dist` branch (scripts/publish-dist.sh publishes it):
#
#   packaging/mdi-convert/<arch>/mdi-convert
#   packaging/third-party/mdi-convert-<arch>/{entries.tsv,licenses/,source/}
#   packaging/BUILD_INFO.txt     (version, commit, toolchain, link evidence)
#   packaging/SHA256SUMS         (paths relative to packaging/)
#
# <arch> is macos-arm64 (RENEW, Apple silicon), linux-x86-64 and linux-arm64 (ONE's NAS; static musl,
# so they do not depend on the NAS firmware's libc). cargo-zigbuild cross-links all three with Zig.
# Modelled on ../fpx-convert/scripts/build-release.sh.
#
# Works in the devcontainer (./scripts/build-release.sh) and from the Mac, where it re-runs itself
# inside the build image through scripts/cargo.sh and copies packaging/ back. It refuses a dirty
# working tree: a release is built from a commit.
#
# mdi-convert's own licence (spec 0003 §9): while Cargo.toml has no `license`, mdi-convert is private
# and the release says so (LicenseRef-mdi-convert-private, its text in LICENSES/; its own source
# archive is not put in source/). With a `license`, the root licence file ships with it and the archive
# goes in source/. For a test build only, MDI_LICENSE_FOR_TEST=<SPDX expression> and
# MDI_LICENSE_FILE_FOR_TEST=<path on this machine to its text> stand in; the build is then marked
# TEST BUILD and scripts/publish-dist.sh refuses it.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

# MDI_COMMIT is set when this script runs inside the image: the copy there has no .git, so the
# host read the commit and checked the tree before handing over.
if [ -z "${MDI_COMMIT:-}" ]; then
    export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0="$REPO_ROOT"
    if [ -n "$(git status --porcelain)" ]; then
        echo "build-release: the working tree is not clean; commit or stash first" >&2
        exit 1
    fi
    MDI_COMMIT="$(git rev-parse HEAD)"
    export MDI_COMMIT
    # vendor/krilla must be the published krilla with its patch and nothing else (spec 0001 §9). Run
    # here, not in the image: it needs the network, and the image copy has no .git. KRILLA_CRATE
    # names a krilla-0.8.2.crate on disk when there is no network.
    "$REPO_ROOT/scripts/check-krilla.sh" || { echo "build-release: vendor/krilla has drifted; no build" >&2; exit 1; }
    # vendor/liberation-fonts, the bundled substitutes (spec 0001 §3a, §9), likewise. LIBERATION_ARCHIVE
    # names a liberation-fonts-ttf-2.1.5.tar.gz on disk when there is no network.
    "$REPO_ROOT/scripts/check-liberation.sh" || { echo "build-release: vendor/liberation-fonts has drifted; no build" >&2; exit 1; }
    # The source archive of the commit (spec 0003 §4), made here because the image copy has no
    # .git; scripts/licence-record.py checks it holds the tree that was built.
    version="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n 1)"
    name="mdi-convert-$version-${MDI_COMMIT:0:12}"
    rm -rf release-src
    mkdir release-src
    git archive --format=tar.gz --prefix="$name/" -o "release-src/$name.tar.gz" "$MDI_COMMIT"
    MDI_SOURCE_ARCHIVE="release-src/$name.tar.gz"
    export MDI_SOURCE_ARCHIVE
    if [ -n "${MDI_LICENSE_FILE_FOR_TEST:-}" ]; then
        [ -f "$MDI_LICENSE_FILE_FOR_TEST" ] ||
            { echo "build-release: MDI_LICENSE_FILE_FOR_TEST is not a file" >&2; exit 1; }
        cp "$MDI_LICENSE_FILE_FOR_TEST" release-src/LICENSE-FOR-TEST
        export MDI_LICENSE_FILE_FOR_TEST=release-src/LICENSE-FOR-TEST
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        rc=0
        MDI_COPY_BACK=packaging MDI_COPY_IN=release-src \
            "$REPO_ROOT/scripts/cargo.sh" --run scripts/build-release.sh || rc=$?
        rm -rf release-src
        exit "$rc"
    fi
    trap 'rm -rf "$REPO_ROOT/release-src"' EXIT
fi

# Rust target triple -> architecture name.
TRIPLES=(aarch64-apple-darwin x86_64-unknown-linux-musl aarch64-unknown-linux-musl)
ARCHES=(macos-arm64 linux-x86-64 linux-arm64)

OUT="$REPO_ROOT/packaging"
TARGET_DIR="${CARGO_TARGET_DIR:-$REPO_ROOT/target}"

# A fresh target directory per release: the link evidence comes from this build's own log, so
# nothing may be reused from an earlier one.
BUILD_DIR="$TARGET_DIR/release-build"
rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR"

record_args=()
for i in 0 1 2; do
    triple="${TRIPLES[$i]}"
    arch="${ARCHES[$i]}"
    target_dir="$BUILD_DIR/$arch"
    log="$BUILD_DIR/$arch.log"
    echo "==> Building $triple"
    # -Csave-temps keeps the objects the final link reads, so it can be replayed (with a map, on
    # Linux); ZIG_VERBOSE_LINK=1 prints that link command. Neither changes the binary (spec 0003 §6).
    start=$SECONDS
    if ! CARGO_TARGET_DIR="$target_dir" RUSTFLAGS=-Csave-temps ZIG_VERBOSE_LINK=1 \
        cargo zigbuild --locked --release --target "$triple" >"$log" 2>&1; then
        tail -n 40 "$log" >&2
        exit 1
    fi
    echo "    built in $((SECONDS - start)) s"
    record_args+=("$triple:$arch:$target_dir:$log")
done

echo "==> Building the licence record"
python3 -I "$REPO_ROOT/scripts/licence-record.py" "$OUT" "$REPO_ROOT/$MDI_SOURCE_ARCHIVE" \
    "${record_args[@]}"

echo
echo "==> packaging/:"
cat "$OUT/BUILD_INFO.txt"
