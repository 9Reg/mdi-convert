#!/bin/sh
# veraPDF (--flavour 2u) on every PDF of a folder, and pdftotext of each, headless, in the probe's image
# without a network: for the PDFs a test writes (tests/font_proof.rs, tests/font_caps.rs), brought back
# by scripts/cargo.sh's MDI_COPY_BACK.
#   sh probes/pdf-check/dir.sh <folder>            # one line a file: PASS or FAIL, and its name
#   sh probes/pdf-check/dir.sh <folder> text       # the same, then each file's text as pdftotext reads it
# The folder is mounted read-only. Made-up files only: their names are the tests' own.
set -eu
R=$(cd "$(dirname "$0")/../.." && pwd)
dir=$(cd "$1" && pwd)
tag=${PDF_CHECK_TAG:-mdi-pdf-check-$(basename "$R" | tr 'A-Z' 'a-z' | tr -c 'a-z0-9_.\n-' '-')}
cd "$R"
COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata --no-acls --exclude target -cf - \
	Cargo.toml Cargo.lock src tests vendor probes/pdf-check |
	docker build -q -t "$tag" -f probes/pdf-check/Dockerfile - >/dev/null
# The name: without a network veraPDF looks its host's name up for 10 s.
docker run --rm --network none --hostname localhost --cpus 4 -v "$dir":/in:ro --entrypoint sh "$tag" -c '
	pass=0 all=0
	for f in /in/*.pdf; do
		all=$((all + 1))
		said=$(/opt/verapdf/verapdf --format text --flavour 2u "$f" | head -1)
		case "$said" in PASS*) pass=$((pass + 1)); echo "PASS $(basename "$f")" ;; *) echo "FAIL $(basename "$f"): $said" ;; esac
	done
	echo "veraPDF: $pass of $all pass"
	if [ "${1:-}" = text ]; then
		for f in /in/*.pdf; do echo "== $(basename "$f")"; pdftotext -enc UTF-8 "$f" - | head -c 2000; echo; done
	fi
' sh "${2:-}"
