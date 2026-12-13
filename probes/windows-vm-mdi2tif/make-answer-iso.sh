#!/usr/bin/env bash
# Build the answer ISO: autounattend.xml (password filled in), firstlogon.ps1, the SSH public key and the
# ARM64 VirtIO drivers from the pinned virtio-win ISO.
# Usage: make-answer-iso.sh /abs/virtio-win-0.1.302.iso /abs/answer.iso
# Creates ~/.config/mdi-vm/ (0700) with an ed25519 key and a random password (0600) if they are missing.
# MDI_BYPASS_TPM=1 also adds the TPM/RAM LabConfig bypass (only if UTM's VM has no TPM 2.0).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
. "${HERE}/lib.sh"

VIRTIO_SHA256="303f7ae40dad495d6ae474fdc571df58958a4dbc5c37a522d80f9a203867949d"
DRIVERS="NetKVM viogpudo vioinput vioserial viorng Balloon pvpanic vioscsi viostor"

[ $# -eq 2 ] || die "usage: make-answer-iso.sh /abs/virtio-win.iso /abs/answer.iso"
VIRTIO="$1"; OUT="$2"
need_abs "virtio ISO" "${VIRTIO}"; need_abs "answer ISO" "${OUT}"
[ -f "${VIRTIO}" ] || die "missing ${VIRTIO} (see README: fetch it into winvm/cache)"
mkdir -p "${CFG_DIR}"; chmod 700 "${CFG_DIR}"
[ -d "$(dirname "${OUT}")" ] || die "output folder does not exist: $(dirname "${OUT}")"
case "${OUT}" in *.iso) ;; *) die "answer ISO name must end in .iso" ;; esac
for f in autounattend.xml firstlogon.ps1; do [ -f "${HERE}/${f}" ] || die "missing ${HERE}/${f}"; done

got=$(shasum -a 256 "${VIRTIO}" | cut -d' ' -f1)
[ "${got}" = "${VIRTIO_SHA256}" ] || die "virtio-win ISO SHA-256 is ${got}, expected ${VIRTIO_SHA256}"

# Secrets: outside the repo, private.
umask 077
mkdir -p "${CFG_DIR}"; chmod 700 "${CFG_DIR}"
[ -f "${KEY}" ] || ssh-keygen -q -t ed25519 -N '' -C "mdi-vm" -f "${KEY}"
if [ ! -f "${PASSFILE}" ]; then
  pw="$(openssl rand -base64 48 | tr -dc 'A-Za-z0-9')"
  printf 'Mdi1a%s' "${pw:0:20}" > "${PASSFILE}"
fi
chmod 600 "${KEY}" "${PASSFILE}"
PASSWORD="$(cat "${PASSFILE}")"
[ "${#PASSWORD}" -ge 20 ] || die "bad password file ${PASSFILE}"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/mdi-answer.XXXXXX")"
MNT="${WORK}/virtio"
mkdir "${MNT}" "${WORK}/iso"
cleanup() {
  hdiutil detach "${MNT}" >/dev/null 2>&1 || true
  rm -rf "${WORK}/iso" 2>/dev/null || true   # our own staging copy (holds the password)
  rm -f "${WORK}/extra.xml" 2>/dev/null || true
  rmdir "${MNT}" "${WORK}" 2>/dev/null || true
}
trap cleanup EXIT

# autounattend.xml with the password (and the optional TPM bypass) filled in.
if [ "${MDI_BYPASS_TPM:-0}" = 1 ]; then
  cat > "${WORK}/extra.xml" <<'XML'
        <RunSynchronousCommand wcm:action="add">
          <Order>2</Order>
          <Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassTPMCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add">
          <Order>3</Order>
          <Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassRAMCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
XML
else
  : > "${WORK}/extra.xml"
fi
sed -e "s|@@PASSWORD@@|${PASSWORD}|g" -e "/@@LABCONFIG_TPM@@/{r ${WORK}/extra.xml" -e "d;}" \
  "${HERE}/autounattend.xml" > "${WORK}/iso/autounattend.xml"
if grep -q '@@' "${WORK}/iso/autounattend.xml"; then die "unfilled placeholder left in autounattend.xml"; fi
xmllint --noout "${WORK}/iso/autounattend.xml"

cp "${HERE}/firstlogon.ps1" "${WORK}/iso/firstlogon.ps1"
cp "${KEY}.pub" "${WORK}/iso/ssh_key.pub"
echo "mdi answer disc" > "${WORK}/iso/mdi-answer.marker"

# ARM64 drivers (Windows 11 builds), without the .pdb files.
hdiutil attach -readonly -nobrowse -noverify -mountpoint "${MNT}" "${VIRTIO}" >/dev/null
for d in ${DRIVERS}; do
  src="${MNT}/${d}/w11/ARM64"
  [ -d "${src}" ] || die "no ${d}/w11/ARM64 in the virtio-win ISO"
  mkdir -p "${WORK}/iso/drivers/${d}"
  find "${src}" -maxdepth 1 -type f ! -name '*.pdb' -exec cp {} "${WORK}/iso/drivers/${d}/" \;
done

rm -f "${OUT}"
hdiutil makehybrid -quiet -iso -joliet -default-volume-name MDIANSWER -o "${OUT}" "${WORK}/iso" >/dev/null
chmod 600 "${OUT}"   # it holds the password
echo "answer ISO: ${OUT} ($(wc -c < "${OUT}" | tr -d ' ') bytes)"
echo "key: ${KEY}   password file: ${PASSFILE}"
