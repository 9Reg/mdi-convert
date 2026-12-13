#!/usr/bin/env bash
# Create the UTM VM "mdi2tif-win11" (QEMU, aarch64, UEFI, TPM 2.0, 6 cores, 8 GiB, 64 GiB NVMe, emulated-VLAN
# network with 127.0.0.1:2222 -> guest 22) with the Windows ISO and the answer ISO as USB CD drives, start it,
# and press a key now and then so "Press any key to boot from CD or DVD" cannot stall the unattended install.
# A UTM window opens on the screen and stays for the whole install (30-60 min).
# Usage: create-vm.sh [--dry-run] [/abs/windows.iso] [/abs/answer.iso]
#   --dry-run  only check the inputs and compile the AppleScript; create and start nothing.
#   no ISO argument: the Windows ISO is found as the one ~/Downloads/*.iso over 3 GB that holds an arm64 boot loader.
#   answer ISO default: ~/.config/mdi-vm/answer.iso (make-answer-iso.sh).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
. "${HERE}/lib.sh"

DRY=0
if [ "${1:-}" = "--dry-run" ]; then DRY=1; shift; fi
[ $# -le 2 ] || die "usage: create-vm.sh [--dry-run] [/abs/windows.iso] [/abs/answer.iso]"
WIN_ISO="${1:-}"
ANSWER_ISO="${2:-${CFG_DIR}/answer.iso}"
CORES=6; MEMORY_MIB=8192; DISK_MIB=65536

[ -x /opt/homebrew/bin/utmctl ] || command -v utmctl >/dev/null || die "utmctl not found (is UTM installed?)"
[ -d /Applications/UTM.app ] || die "/Applications/UTM.app not found"
need_abs "answer ISO" "${ANSWER_ISO}"
[ -f "${ANSWER_ISO}" ] || die "missing ${ANSWER_ISO}: run make-answer-iso.sh first"

is_arm64_windows_iso() { # is_arm64_windows_iso <iso>: mounts it read-only and looks for the arm64 boot loader
  local m rc=1
  m="$(mktemp -d "${TMPDIR:-/tmp}/mdi-isocheck.XXXXXX")"
  if hdiutil attach -readonly -nobrowse -noverify -mountpoint "${m}" "$1" >/dev/null 2>&1; then
    [ -f "${m}/efi/boot/bootaa64.efi" ] && [ -d "${m}/sources" ] && rc=0
    hdiutil detach "${m}" >/dev/null 2>&1 || true
  fi
  rmdir "${m}" 2>/dev/null || true
  return "${rc}"
}

if [ -z "${WIN_ISO}" ]; then
  found=()
  for f in "${HOME}"/Downloads/*.iso "${HOME}"/Downloads/*.ISO; do
    [ -f "${f}" ] || continue
    [ "$(stat -f %z "${f}")" -gt 3000000000 ] || continue
    if is_arm64_windows_iso "${f}"; then found+=("${f}"); fi
  done
  [ "${#found[@]}" -ge 1 ] || die "no Windows arm64 ISO (over 3 GB, with efi/boot/bootaa64.efi) in ~/Downloads"
  [ "${#found[@]}" -eq 1 ] || die "several Windows arm64 ISOs in ~/Downloads; pass the one to use: ${found[*]}"
  WIN_ISO="${found[0]}"
else
  need_abs "Windows ISO" "${WIN_ISO}"
  [ -f "${WIN_ISO}" ] || die "missing ${WIN_ISO}"
  is_arm64_windows_iso "${WIN_ISO}" || die "${WIN_ISO} is not a Windows arm64 install ISO"
fi
echo "Windows ISO: ${WIN_ISO}"
echo "answer ISO:  ${ANSWER_ISO}"

read -r -d '' CREATE_SCRIPT <<APPLESCRIPT || true
tell application "UTM"
  set vm to make new virtual machine with properties {backend:qemu, configuration:{name:"${VM_NAME}", architecture:"aarch64", machine:"virt", memory:${MEMORY_MIB}, cpu cores:${CORES}, hypervisor:true, uefi:true, tpm:true, rng device:true, notes:"MDI2TIF probe VM (Windows 11 Arm, unactivated)", drives:{{interface:NVMe, guest size:${DISK_MIB}}, {removable:true, interface:USB, source:POSIX file "${WIN_ISO}"}, {removable:true, interface:USB, source:POSIX file "${ANSWER_ISO}"}}, network interfaces:{{hardware:"virtio-net-pci", mode:emulated, port forwards:{{protocol:TCP, host address:"127.0.0.1", host port:${SSH_PORT}, guest port:22}}}}, displays:{{hardware:"virtio-ramfb"}}}}
  return id of vm
end tell
APPLESCRIPT

if [ "${DRY}" = 1 ]; then
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/mdi-osa.XXXXXX")"
  printf '%s\n' "${CREATE_SCRIPT}" > "${tmp}/create.applescript"
  osacompile -o "${tmp}/create.scpt" "${tmp}/create.applescript"
  echo "dry run: the AppleScript compiles; nothing created or started"
  rm -f "${tmp}/create.applescript" "${tmp}/create.scpt"; rmdir "${tmp}"
  exit 0
fi

if utmctl list 2>/dev/null | grep -q " ${VM_NAME}\$"; then die "a VM named ${VM_NAME} already exists (see README: stop and delete)"; fi

echo "creating ${VM_NAME}"
vm_id="$(osascript -e "${CREATE_SCRIPT}")"
echo "created, id ${vm_id}"

echo "starting ${VM_NAME}: a UTM window opens now and stays for the install (30-60 min)"
osascript -e "tell application \"UTM\" to start (virtual machine id \"${vm_id}\")"

# "Press any key to boot from CD or DVD": tap Space (set-1 scan codes make 0x39 = 57, break 0xB9 = 185) every
# second for 90 s. Ignored by the firmware once the prompt has passed; the first boot is the only one that needs it.
for _ in $(seq 1 90); do
  osascript -e "tell application \"UTM\" to input scan code (virtual machine id \"${vm_id}\") codes {57, 185}" >/dev/null 2>&1 || true
  sleep 1
done
echo "keys sent. Windows now installs itself. Next: wait-ssh.sh"
