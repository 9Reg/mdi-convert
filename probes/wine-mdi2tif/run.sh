#!/usr/bin/env bash
# Usage: run.sh /abs/input/folder /abs/output/folder
# Converts every *.mdi in the input folder (mounted read-only) with Microsoft's MDI2TIF.EXE under Wine.
set -euo pipefail
[[ $# -eq 2 && $1 == /* && $2 == /* ]] || { echo "usage: $0 /abs/in /abs/out" >&2; exit 2; }
in=$1; out=$2; here=$(cd "$(dirname "$0")" && pwd)
[[ -d $in ]] || { echo "no input folder" >&2; exit 2; }
mkdir -p "$out"
docker image inspect mdi2tif-wine:probe >/dev/null 2>&1 || \
  docker build --platform linux/amd64 -t mdi2tif-wine:probe "$here"
docker run --rm --platform linux/amd64 -v "$in":/in:ro -v "$out":/out mdi2tif-wine:probe timeout 1500 \
  bash -c 'export WINEDEBUG=-all; mkdir -p /wine/drive_c/i /wine/drive_c/o
    cp /in/*.mdi /wine/drive_c/i/
    xvfb-run -a bash -c "timeout 1200 wine \"C:\\\\Program Files\\\\modiconv\\\\MDI2TIF.EXE\" -source C:\\\\i -dest C:\\\\o -overwrite -log C:\\\\l.log >/dev/null 2>&1"
    cp /wine/drive_c/l.log /out/ 2>/dev/null || true
    cp /wine/drive_c/o/* /out/ 2>/dev/null || true'
ls -l "$out"
