#!/usr/bin/env bash
# Poll 127.0.0.1:2222 until the VM's SSH answers and firstlogon.ps1 has finished (C:\mdi-ready.txt).
# Usage: wait-ssh.sh [timeout-seconds]   (default 5400 = 90 min). Stops on its own.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
. "${HERE}/lib.sh"

timeout="${1:-5400}"
case "${timeout}" in ''|*[!0-9]*) die "timeout must be a number of seconds" ;; esac
[ -f "${KEY}" ] || die "no key at ${KEY}: run make-answer-iso.sh first"

start=$(date +%s)
last=""
while :; do
  elapsed=$(( $(date +%s) - start ))
  [ "${elapsed}" -lt "${timeout}" ] || die "no SSH after ${timeout}s ($(pgrep -qx UTM && echo 'UTM is running: look at the VM window' || echo 'UTM is not running: the VM is not started'))"
  if out=$(vm_ssh 'if (Test-Path C:\mdi-ready.txt) { "ready" } else { "installing" }' 2>/dev/null); then
    out="${out//$'\r'/}"
    if [ "${out}" = "ready" ]; then echo "SSH up and first-logon setup done after ${elapsed}s"; exit 0; fi
    state="ssh answers, first-logon setup still running"
  elif (exec 3<>"/dev/tcp/127.0.0.1/${SSH_PORT}") 2>/dev/null; then
    state="port ${SSH_PORT} open, SSH not ready"
  else
    state="waiting for Windows to install"
  fi
  if [ "${state}" != "${last}" ]; then echo "[${elapsed}s] ${state}"; last="${state}"; fi
  sleep 15
done
