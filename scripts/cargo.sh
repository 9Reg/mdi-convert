#!/bin/sh
# Runs cargo for mdi-convert: directly where Rust is installed (the devcontainer), else inside the
# devcontainer's image. Modelled on ../lumento-keep/scripts/cargo.sh (copied, not shared).
#   /Users/<user>/Dev/mdi-convert/scripts/cargo.sh test
#   /Users/<user>/Dev/mdi-convert/scripts/cargo.sh --run scripts/build-release.sh   # a script, not cargo
#
# The sources are COPIED into the container with `docker cp`, never bind-mounted. A bind mount
# from this Mac served a stale file to the container right after an edit: `cargo fmt --check`
# passed on a misformatted file in 1 of 3 immediate runs (KEEP, 2026-10-05, measured). `docker cp`
# reads the host files through the CLI, so the container sees what is on disk now.
#
# Copied back afterwards: Cargo.lock always; src and tests only after `cargo fmt` (without
# --check), the one command that rewrites sources; and $MDI_COPY_BACK (a directory under the repo
# root, e.g. packaging, which scripts/build-release.sh uses) when set.
# MDI_TEST_MEDIA: a directory of real files (read-only, never copied into the image or the repo).
# When it is set, it is mounted read-only at /media in the container, and the container is given
# MDI_TEST_MEDIA=/media, so `cargo test --test media -- --ignored` can walk it. Natively (cargo on
# the PATH) the variable is used as it is.
# The root licence files (LICENSE*, COPYING*, ...) are copied in when they exist, and LICENSES/
# (mdi-convert's private text while Cargo.toml has no `license`), spec 0003 §9.
# MDI_COPY_IN: a directory under the repo root (gitignored) copied in with the sources;
# scripts/build-release.sh hands over its source archive this way (release-src).
# MDI_SOURCE_ARCHIVE, MDI_LICENSE_FOR_TEST, MDI_LICENSE_FILE_FOR_TEST: passed into the container when
# set (scripts/build-release.sh, spec 0003).
# MDI_PICTURE_OUT: passed into the container when set (tests/media_picture.rs writes there only
# then; pair it with MDI_COPY_BACK of the same directory).
# Registry and build output live in the docker volumes `mdi-cargo` and `mdi-target` (or
# $MDI_TARGET_VOLUME); remove with `docker volume rm mdi-cargo mdi-target`.
set -eu
REPO=$(cd "$(dirname "$0")/.." && pwd)

# MDI_TEST_MEDIA must be a directory: it is made absolute here (docker reads a relative path as the
# name of a volume, which is empty), and the script stops when it is not one.
media=
if [ -n "${MDI_TEST_MEDIA:-}" ]; then
	if [ ! -d "$MDI_TEST_MEDIA" ]; then
		echo "cargo.sh: MDI_TEST_MEDIA is not a directory" >&2
		exit 1
	fi
	MDI_TEST_MEDIA=$(cd "$MDI_TEST_MEDIA" && pwd)
	export MDI_TEST_MEDIA
	media=1
fi

# --run <script>: run a script of this repo (path relative to the repo root) instead of cargo.
run=
if [ "${1:-}" = --run ]; then
	run=$2
	shift 2
fi

# Inside the devcontainer (or anywhere with Rust): plain cargo, in the repo root.
if command -v cargo >/dev/null 2>&1; then
	cd "$REPO"
	if [ -n "$run" ]; then exec "$REPO/$run" "$@"; fi
	exec cargo "$@"
fi

# On a Mac without Rust: the devcontainer's own image, so there is one build image, not two.
want=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$REPO/rust-toolchain.toml")
have=$(sed -n 's/^ARG MDI_RUST=//p' "$REPO/.devcontainer/Dockerfile")
if [ "$want" != "$have" ]; then
	echo "cargo.sh: rust-toolchain.toml says $want, .devcontainer/Dockerfile installs $have" >&2
	exit 1
fi
IMG=mdi-dev:$(shasum "$REPO/.devcontainer/Dockerfile" | cut -c1-12)
if ! docker image inspect "$IMG" >/dev/null 2>&1; then
	docker build -q -t "$IMG" "$REPO/.devcontainer" >/dev/null
fi

# --user root: the registry volume and /target are root-owned.
# --cpus: one build takes at most 4 of Docker's cores ($MDI_CPUS to change it), so parallel
# devcontainers of 9Reg's other projects are not starved (KEEP, 2026-11-12).
# MDI_COMMIT is passed through: scripts/build-release.sh reads the commit on the host, because the
# copy in the container has no .git.
if [ -n "$run" ]; then
	set -- "./$run" "$@"
else
	set -- cargo "$@"
fi
cid=$(docker create --user root --cpus "${MDI_CPUS:-4}" \
	${media:+-v "$MDI_TEST_MEDIA":/media:ro -e MDI_TEST_MEDIA=/media} \
	-v mdi-cargo:/usr/local/cargo/registry \
	-v "${MDI_TARGET_VOLUME:-mdi-target}":/target \
	-e CARGO_TARGET_DIR=/target \
	-e CARGO_TERM_COLOR=never \
	-e MDI_COMMIT \
	${MDI_SOURCE_ARCHIVE:+-e MDI_SOURCE_ARCHIVE} \
	${MDI_LICENSE_FOR_TEST:+-e MDI_LICENSE_FOR_TEST} \
	${MDI_LICENSE_FILE_FOR_TEST:+-e MDI_LICENSE_FILE_FOR_TEST} \
	${MDI_PICTURE_OUT:+-e MDI_PICTURE_OUT} \
	-w /work \
	"$IMG" sh -c 'find /work -type f -exec touch {} + && exec "$@"' sh "$@")
trap 'docker rm -f "$cid" >/dev/null 2>&1' EXIT INT TERM

# One tar of exactly what cargo needs; target/ is not copied (it lives in the volume). Every copied
# file is touched inside the container before cargo runs: tar keeps whole-second mtimes, and a source
# changed within a second of the previous build looked older than it and was NOT recompiled (KEEP,
# 2026-10-05, measured). Dependencies stay cached in the volume.
files="rust-toolchain.toml Cargo.toml src scripts"
# .devcontainer: scripts/licence-record.py reads the zig and cargo-zigbuild pins from its Dockerfile.
for f in Cargo.lock tests vendor specs .devcontainer LICENSES ${MDI_COPY_IN:-}; do
	[ -e "$REPO/$f" ] && files="$files $f"
done
# The root licence files: scripts/licence-record.py ships them as mdi-convert's own licence text
# (spec 0003 §9) and checks them against the commit's source archive.
for f in "$REPO"/LICEN[CS]E* "$REPO"/COPYING* "$REPO"/COPYRIGHT* "$REPO"/NOTICE* "$REPO"/UNLICENSE*; do
	[ -f "$f" ] && files="$files ${f##*/}"
done
# shellcheck disable=SC2086
(cd "$REPO" && COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata --no-acls -cf - $files) |
	docker cp - "$cid:/work"

rc=0
docker start -a "$cid" || rc=$?

if docker cp "$cid:/work/Cargo.lock" - 2>/dev/null | tar xf - -C "$REPO"; then :; fi
case " $* " in
*" fmt "*)
	case " $* " in
	*" --check "*) ;;
	*)
		for d in src tests; do
			docker cp "$cid:/work/$d" - 2>/dev/null | tar xf - -C "$REPO" || true
		done
		;;
	esac
	;;
esac
if [ -n "${MDI_COPY_BACK:-}" ] && [ "$rc" = 0 ]; then
	rm -rf "${REPO:?}/$MDI_COPY_BACK"
	docker cp "$cid:/work/$MDI_COPY_BACK" - | tar xf - -C "$REPO"
fi
exit "$rc"
