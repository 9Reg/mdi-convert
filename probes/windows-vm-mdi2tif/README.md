# windows-vm-mdi2tif

Runs Microsoft's "MDI to TIFF File Converter" (MDI2TIF.EXE) as a black box inside an unattended Windows 11 Arm
VM (UTM, QEMU backend) on an Apple Silicon Mac, to get reference TIFFs of MDI files. Nothing here is a
dependency of any product; it is a measuring probe.

## Sources (pinned)

| What | URL | SHA-256 |
|---|---|---|
| Windows 11 (multi-edition ISO for Arm64), English (United States) | https://www.microsoft.com/en-us/software-download/windows11arm64 | not pinned (Microsoft re-issues it); the script checks it is an arm64 install ISO |
| VirtIO drivers (virtio-win 0.1.302-1, Fedora archive; ARM64 NetKVM, viogpudo, ...) | https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/archive-virtio/virtio-win-0.1.302-1/virtio-win-0.1.302.iso | `303f7ae40dad495d6ae474fdc571df58958a4dbc5c37a522d80f9a203867949d` (computed at first fetch; Fedora publishes MD5 only for the rpms) |
| MDI2TIF converter (self-extracting, holds modiconv.msi) | https://download.microsoft.com/download/8/e/0/8e055361-8cc8-4dd5-93d6-09c85c8df21e/MDI2TIFConverter.exe | `4920630c22520361e259e9f6b69a040a70619e39baeff865f738d8d8cbf82a59` |
| Windows 11 Pro generic install key (published by Microsoft; selects the edition, does not activate) | in `autounattend.xml` | n/a |

Fetch the two downloads into a cache folder (not committed), e.g. `<scratch>/winvm/cache/`:
`curl -fL -o virtio-win-0.1.302.iso <url>`, then `shasum -a 256` and compare. `convert.sh` fetches and checks the
converter itself (`MDI_VM_CACHE` overrides its cache folder, default `../cache` beside this folder).

## What 9Reg must do

Only: download the Windows 11 Arm64 ISO from the link above to `~/Downloads` (any `*.iso` name).

## Steps, in order

All paths absolute. UTM 5 (`/Applications/UTM.app`, `utmctl`) must be installed.

1. `make-answer-iso.sh /abs/cache/virtio-win-0.1.302.iso ~/.config/mdi-vm/answer.iso`
   Makes `~/.config/mdi-vm/` (0700) with an ed25519 key and a random password (0600), and an ISO holding
   `autounattend.xml` (password filled in), `firstlogon.ps1`, the public key and the ARM64 drivers.
   The ISO contains the password: keep it out of the repo. `MDI_BYPASS_TPM=1` adds the TPM/RAM LabConfig bypass
   (only needed if setup refuses the VM's TPM 2.0).
2. `create-vm.sh [--dry-run] [/abs/windows.iso]` creates the VM `mdi2tif-win11` (aarch64, UEFI, TPM 2.0, 6 cores,
   8 GiB, 64 GiB NVMe, emulated-VLAN network, host 127.0.0.1:2222 -> guest 22, localhost only), attaches the Windows
   ISO and the answer ISO as USB CD drives, starts it, and taps Space every second for 90 s so the firmware's
   "Press any key to boot from CD or DVD" cannot stall the install (UTM scripting `input scan code`). With no
   argument it finds the Windows ISO in `~/Downloads`.
3. `wait-ssh.sh [seconds]` polls until SSH answers and first-logon setup has finished (default 90 min).
4. `convert.sh /abs/in-dir /abs/out-dir` converts every `*.mdi` in `in-dir`: checks `inkobj.dll` (Tablet PC Ink
   COM classes) and reports, installs the converter if missing, copies the inputs in under neutral names, runs
   `MDI2TIF.EXE -source -dest -log -overwrite`, copies the TIFFs and `convert.log` back under the original names,
   and deletes the copied inputs and the job folder from the VM.

## On screen

The UTM window opens at step 2 and shows the Windows setup and first logon, 30-60 minutes, no clicks needed.
It can be minimised. It stays open until the VM is stopped.

## Stop and delete

- Stop: `utmctl stop mdi2tif-win11` (add `--kill` if it hangs). Start again: `utmctl start mdi2tif-win11`.
- Delete the VM: `utmctl delete mdi2tif-win11` (no confirmation; removes its disk).
- Secrets: `~/.config/mdi-vm/` (key, password, answer ISO): remove by hand when done.
- Log in by hand if needed: `ssh -i ~/.config/mdi-vm/id_ed25519 -p 2222 mdi@127.0.0.1`.

## Licence note

Ordinary Windows 11 for Arm (multi-edition ISO), installed with Microsoft's published generic Windows 11 Pro key
and left unactivated. It is used only to run Microsoft's converter for testing, not for any production work. No
real product key is anywhere in this folder. The converter is Microsoft's, downloaded from Microsoft, never
redistributed here. Unactivated Windows shows a watermark and locks personalisation; neither affects the converter.

## What the first real runs showed (2026-11-23)

- Setup accepted the VM without the TPM bypass. The firewall rule for SSH had to be added by hand once;
  `firstlogon.ps1` now adds it.
- The converter runs from the SSH session; no desktop session is needed.
- `/quiet /extract:` yields `modiconv.msi`; `msiexec /qn` installs it (exit 0) to
  `C:\Program Files (x86)\modiconv\MDI2TIF.EXE` (x86, run under Windows' emulation; it finds the Ink classes).
- Output: one multi-page TIFF per MDI, named as the input with `.tif`; `convert.log` lists errors per file.
- Speed: 15 files, 138 pages, about three minutes in all, the 53-page 50 MB file included.
- Run with `MDI_VM_CACHE` set to the session scratchpad so the installer never lands in the repo.
