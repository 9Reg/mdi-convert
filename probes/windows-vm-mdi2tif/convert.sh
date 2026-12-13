#!/usr/bin/env bash
# Convert every *.mdi in <in-dir> to TIFF with Microsoft's MDI2TIF.EXE inside the Windows VM.
# Usage: convert.sh /abs/in-dir /abs/out-dir
# Copies the MDIs in (under neutral names 0001.mdi ...), runs the converter, copies the TIFFs and the log
# back (names restored), then deletes the copied inputs (and the whole job folder) from the VM.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
. "${HERE}/lib.sh"

[ $# -eq 2 ] || die "usage: convert.sh /abs/in-dir /abs/out-dir"
IN="$1"; OUT="$2"
need_abs "in-dir" "${IN}"; need_abs "out-dir" "${OUT}"
[ -d "${IN}" ] || die "in-dir does not exist: ${IN}"
[ -f "${KEY}" ] || die "no key at ${KEY}: run make-answer-iso.sh first"
[ -d "$(dirname "${OUT}")" ] || die "parent of out-dir does not exist: ${OUT}"

CACHE="${MDI_VM_CACHE:-$(dirname "${HERE}")/cache}"
INSTALLER_URL="https://download.microsoft.com/download/8/e/0/8e055361-8cc8-4dd5-93d6-09c85c8df21e/MDI2TIFConverter.exe"
INSTALLER_SHA256="4920630c22520361e259e9f6b69a040a70619e39baeff865f738d8d8cbf82a59"
EXE_DIR='C:\Program Files\modiconv'
EXE="${EXE_DIR}"'\MDI2TIF.EXE'

# --- inputs -----------------------------------------------------------------------------------------
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/mdi-convert.XXXXXX")"
MAP="${STAGE}/map.tsv"
: > "${MAP}"
mkdir "${STAGE}/in" "${STAGE}/out"
JOB="job-$(date +%Y%m%d-%H%M%S)-$$"
RJOB="C:\\mdi-work\\${JOB}"
JOB_MADE=0
COPIED_BACK=0
cleanup() {
  if [ "${JOB_MADE}" = 1 ]; then
    if [ "${COPIED_BACK}" = 1 ]; then
      vm_ps "Remove-Item -LiteralPath '${RJOB}' -Recurse -Force -ErrorAction SilentlyContinue" >/dev/null 2>&1 || true
    else
      vm_ps "Remove-Item -LiteralPath '${RJOB}\\in' -Recurse -Force -ErrorAction SilentlyContinue" >/dev/null 2>&1 || true
    fi
  fi
  rm -f "${STAGE}"/in/* "${STAGE}"/out/* "${MAP}" "${STAGE}/log.txt" "${STAGE}/out.tar" 2>/dev/null || true
  rmdir "${STAGE}/in" "${STAGE}/out" "${STAGE}" 2>/dev/null || true
}
trap cleanup EXIT

n=0
while IFS= read -r -d '' f; do
  n=$((n + 1))
  id=$(printf '%04d' "${n}")
  base="$(basename "${f}")"
  printf '%s\t%s\n' "${id}" "${base%.*}" >> "${MAP}"
  cp -p "${f}" "${STAGE}/in/${id}.mdi"
done < <(find "${IN}" -maxdepth 1 -type f \( -iname '*.mdi' \) -print0 | sort -z)
[ "${n}" -gt 0 ] || die "no *.mdi files in ${IN}"
echo "${n} MDI file(s) to convert"

# --- the VM -----------------------------------------------------------------------------------------
state=$(vm_ps 'if (Test-Path C:\mdi-ready.txt) { "ready" } else { "notready" }' 2>/dev/null | tr -d '\r') || true
[ "${state}" = "ready" ] || die "the VM does not answer on 127.0.0.1:${SSH_PORT} (or setup is unfinished): run wait-ssh.sh"

# Tablet PC Ink COM classes: the converter needs them (Wine lacked them).
# The Ink COM classes the converter creates live in Common Files\Microsoft Shared\Ink\InkObj.dll (x64/arm64 and x86).
ink=$(vm_ps '$a = Test-Path "$env:CommonProgramFiles\Microsoft Shared\Ink\InkObj.dll"; $b = Test-Path "${env:CommonProgramFiles(x86)}\Microsoft Shared\Ink\InkObj.dll"; "$a $b"' | tr -d '\r')
echo "InkObj.dll present (Common Files, Common Files x86): ${ink}"
case "${ink}" in
  "False False") die "InkObj.dll is in neither Common Files folder: the converter cannot run in this Windows" ;;
esac
vm_ps '[Environment]::OSVersion.VersionString; (Get-CimInstance Win32_OperatingSystem).OSArchitecture' | tr -d '\r' || true

# --- install the converter if missing ---------------------------------------------------------------
installed=$(vm_ps "if (Test-Path '${EXE}') { 'yes' } elseif (Test-Path 'C:\\Program Files (x86)\\modiconv\\MDI2TIF.EXE') { 'x86' } else { 'no' }" | tr -d '\r')
case "${installed}" in
  x86) EXE='C:\Program Files (x86)\modiconv\MDI2TIF.EXE' ;;
  no)
    mkdir -p "${CACHE}"
    SETUP="${CACHE}/MDI2TIFConverter.exe"
    if [ ! -f "${SETUP}" ]; then
      echo "fetching the converter installer"
      curl -fsSL --max-time 300 -o "${SETUP}.part" "${INSTALLER_URL}"
      mv "${SETUP}.part" "${SETUP}"
    fi
    got=$(shasum -a 256 "${SETUP}" | cut -d' ' -f1)
    [ "${got}" = "${INSTALLER_SHA256}" ] || die "installer SHA-256 is ${got}, expected ${INSTALLER_SHA256}"
    vm_ps 'New-Item -ItemType Directory -Path C:\mdi-work\setup -Force | Out-Null'
    scp "${SCP_OPTS[@]}" "${SETUP}" "${VM_USER}@127.0.0.1:C:/mdi-work/setup/MDI2TIFConverter.exe"
    # The installer is a self-extracting cab holding modiconv.msi (Microsoft update.exe style: /extract, /quiet).
    vm_ps '
      $d = "C:\mdi-work\setup"
      Start-Process -FilePath "$d\MDI2TIFConverter.exe" -ArgumentList "/quiet","/extract:$d\x" -Wait
      $msi = Get-ChildItem -Path $d -Recurse -Filter modiconv.msi -ErrorAction SilentlyContinue | Select-Object -First 1
      if ($msi) {
        $p = Start-Process -FilePath msiexec.exe -ArgumentList "/i","`"$($msi.FullName)`"","/qn","/l*v","$d\msi.log" -Wait -PassThru
        "msiexec exit code: $($p.ExitCode)"
      } else {
        "modiconv.msi not found after /extract; running the installer directly"
        $p = Start-Process -FilePath "$d\MDI2TIFConverter.exe" -ArgumentList "/quiet" -Wait -PassThru
        "installer exit code: $($p.ExitCode)"
      }' | tr -d '\r'
    installed=$(vm_ps "if (Test-Path '${EXE}') { 'yes' } elseif (Test-Path 'C:\\Program Files (x86)\\modiconv\\MDI2TIF.EXE') { 'x86' } else { 'no' }" | tr -d '\r')
    [ "${installed}" != "no" ] || die "MDI2TIF.EXE is not installed after the setup (see C:\\mdi-work\\setup\\msi.log in the VM)"
    [ "${installed}" != "x86" ] || EXE='C:\Program Files (x86)\modiconv\MDI2TIF.EXE'
    ;;
esac
echo "converter: ${EXE}"

# --- convert ----------------------------------------------------------------------------------------
vm_ps "New-Item -ItemType Directory -Path '${RJOB}\\in','${RJOB}\\out' -Force | Out-Null"
JOB_MADE=1
scp "${SCP_OPTS[@]}" "${STAGE}"/in/*.mdi "${VM_USER}@127.0.0.1:C:/mdi-work/${JOB}/in/"
rc=$(vm_ps "
  \$p = Start-Process -FilePath '${EXE}' -ArgumentList '-source','${RJOB}\\in','-dest','${RJOB}\\out','-log','${RJOB}\\convert.log','-overwrite' -PassThru
  if (-not \$p.WaitForExit(1800000)) { Stop-Process -Id \$p.Id -Force; 'timeout' } else { \$p.ExitCode }" | tr -d '\r')
echo "MDI2TIF.EXE exit code: ${rc}"

# --- copy back --------------------------------------------------------------------------------------
vm_ps "if (Test-Path '${RJOB}\\convert.log') { Copy-Item '${RJOB}\\convert.log' '${RJOB}\\out\\convert.log' }; tar.exe -cf '${RJOB}\\out.tar' -C '${RJOB}\\out' ."
scp "${SCP_OPTS[@]}" "${VM_USER}@127.0.0.1:C:/mdi-work/${JOB}/out.tar" "${STAGE}/out.tar"
tar -xf "${STAGE}/out.tar" -C "${STAGE}/out"
COPIED_BACK=1

mkdir -p "${OUT}"
tifs=0
for f in "${STAGE}"/out/*; do
  [ -f "${f}" ] || continue
  b="$(basename "${f}")"
  case "${b}" in
    convert.log) mv -f "${f}" "${OUT}/convert.log" ;;
    [0-9][0-9][0-9][0-9]*)
      id="${b:0:4}"
      orig=$(awk -F'\t' -v i="${id}" '$1 == i { print $2 }' "${MAP}")
      new="${orig:-${id}}${b:4}"
      mv -f "${f}" "${OUT}/${new}"
      case "$(printf '%s' "${b}" | tr 'A-Z' 'a-z')" in *.tif|*.tiff) tifs=$((tifs + 1)) ;; esac
      ;;
    *) mv -f "${f}" "${OUT}/${b}" ;;
  esac
done
echo "${tifs} TIFF file(s) for ${n} input(s) written to ${OUT}; log: ${OUT}/convert.log"
echo "copied inputs and the job folder were deleted from the VM"
[ "${rc}" = "0" ] || exit 2
