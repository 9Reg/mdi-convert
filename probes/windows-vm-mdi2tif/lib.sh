# Shared settings, sourced by the other scripts. Not run on its own.
VM_NAME="mdi2tif-win11"
SSH_PORT=2222
CFG_DIR="${HOME}/.config/mdi-vm"
KEY="${CFG_DIR}/id_ed25519"
PASSFILE="${CFG_DIR}/password"
VM_USER="mdi"
SSH_OPTS=(-i "${KEY}" -p "${SSH_PORT}" -o BatchMode=yes -o IdentitiesOnly=yes
          -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR
          -o ConnectTimeout=8)
SCP_OPTS=(-i "${KEY}" -P "${SSH_PORT}" -o BatchMode=yes -o IdentitiesOnly=yes
          -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR
          -o ConnectTimeout=8)

die() { echo "error: $*" >&2; exit 1; }

need_abs() { # need_abs <label> <path>
  case "$2" in /*) ;; *) die "$1 must be an absolute path: $2" ;; esac
}

vm_ssh() { ssh "${SSH_OPTS[@]}" "${VM_USER}@127.0.0.1" "$@"; }

# vm_ps '<PowerShell script>': run a script in the VM, passed as -EncodedCommand (no quoting trouble).
vm_ps() {
  local enc
  enc=$(printf '%s' "\$ProgressPreference='SilentlyContinue'; $1" | iconv -f UTF-8 -t UTF-16LE | base64 | tr -d '\n')
  ssh "${SSH_OPTS[@]}" "${VM_USER}@127.0.0.1" "powershell -NoProfile -NonInteractive -OutputFormat Text -EncodedCommand ${enc}"
}
