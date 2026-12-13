#!/bin/sh
# The PDFs of picture pages, judged by veraPDF and poppler, headless, in containers without a network:
#   sh probes/pdf-check/run.sh versions
#   sh probes/pdf-check/run.sh made 0 1     # made-up files: part 0 of 1
#   sh probes/pdf-check/run.sh broken       # wrong on purpose, so that the checks are seen to check
#   sh probes/pdf-check/run.sh show         # one made-up PDF, in the programs' own words
#   sh probes/pdf-check/run.sh marks        # made-up marks over a picture page and vector pages
#   sh probes/pdf-check/run.sh textlayer    # made-up text layers: veraPDF, and poppler's word boxes
#   MDI_TEST_MEDIA=<dir> sh probes/pdf-check/run.sh real 40 0 1   # a sample of 40 real files: part 0 of 1
#   MDI_TEST_MEDIA=<dir> sh probes/pdf-check/run.sh pairs         # real vector pages with the SRCPAINT / SRCAND
#                                                                 # pair: counted, each file's pair pages to veraPDF
#   MDI_TEST_MEDIA=<dir> sh probes/pdf-check/run.sh digest [fonts]  # a hash of each real vector page's
#                                       # drawing list, to compare two versions of the code; `fonts`
#                                       # mounts PDF_CHECK_FONTS, a folder of font folders (a copy of
#                                       # macOS's, Docker shares no /System), each a --font-dir
#   MDI_TEST_MEDIA=<dir> sh probes/pdf-check/run.sh vector 20     # made-up vector pages, then 20 real
#                                                                 # files' vector pages (0: none, no media)
#   MDI_TEST_MEDIA=<dir> sh probes/pdf-check/run.sh render 30     # render against pdftoppm at 72, 150
#                                       # and 300 dpi: the made-up cases, then 30 real vector or marked
#                                       # pages (0: none, no media)
# Prints counts, sizes and passes only. The PDFs are in the container's memory and end with it.
# The sources are the checkout (or worktree) this script is in, wherever it is run from: run a
# worktree's own copy to judge that worktree. The image is kept as mdi-pdf-check-<that folder's
# name>, so that two worktrees never build over each other's image, or as PDF_CHECK_TAG when set:
#   PDF_CHECK_TAG=mdi-pdf-check-pictures sh probes/pdf-check/run.sh vector 0
set -eu
R=$(cd "$(dirname "$0")/../.." && pwd)
tag=${PDF_CHECK_TAG:-mdi-pdf-check-$(basename "$R" | tr 'A-Z' 'a-z' | tr -c 'a-z0-9_.\n-' '-')}
cd "$R"
COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata --no-acls --exclude target -cf - \
	Cargo.toml Cargo.lock src tests vendor probes/pdf-check |
	docker build -q -t "$tag" -f probes/pdf-check/Dockerfile - >/dev/null
media=
if [ "$1" = real ] || [ "$1" = pairs ] || [ "$1" = digest ] || { { [ "$1" = vector ] || [ "$1" = render ]; } && [ "${2:-0}" != 0 ]; }; then media=$(cd "$MDI_TEST_MEDIA" && pwd); fi
# The name: without a network veraPDF looks its host's name up for 10 s.
fonts=
if [ "$1" = digest ] && [ "${2:-}" = fonts ]; then fonts="-v $(cd "$PDF_CHECK_FONTS" && pwd):/fonts:ro"; fi
docker run --rm --network none --hostname localhost --cpus 4 --tmpfs /out:size=4g ${media:+-v "$media":/media:ro} $fonts "$tag" "$@"
