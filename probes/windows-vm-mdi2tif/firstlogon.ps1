# Runs once, at first logon, from the answer CD. Log: C:\mdi-firstlogon.log. Done marker: C:\mdi-ready.txt
$ErrorActionPreference = 'Continue'
Start-Transcript -Path C:\mdi-firstlogon.log -Force | Out-Null
$here = $PSScriptRoot

# Power: never sleep, never turn the display off, no hibernation.
powercfg /change standby-timeout-ac 0
powercfg /change monitor-timeout-ac 0
powercfg /change disk-timeout-ac 0
powercfg /hibernate off

# Updates: no automatic reboot while someone is logged on.
$au = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU'
New-Item -Path $au -Force | Out-Null
New-ItemProperty -Path $au -Name NoAutoRebootWithLoggedOnUsers -Value 1 -PropertyType DWord -Force | Out-Null

# Network: wait for the VirtIO NIC and for the Microsoft download host.
$ok = $false
for ($i = 0; $i -lt 120 -and -not $ok; $i++) {
  try { $c = New-Object Net.Sockets.TcpClient; $c.Connect('download.microsoft.com', 443); $ok = $c.Connected; $c.Close() }
  catch { Start-Sleep -Seconds 5 }
}
"network up: $ok"

# OpenSSH Server (a Windows feature on demand: needs Windows Update reachable).
$cap = 'OpenSSH.Server~~~~0.0.1.0'
for ($i = 0; $i -lt 5; $i++) {
  if ((Get-WindowsCapability -Online -Name $cap).State -eq 'Installed') { break }
  try { Add-WindowsCapability -Online -Name $cap } catch { "capability try $i failed: $_" }
  Start-Sleep -Seconds 10
}
Set-Service -Name sshd -StartupType Automatic
Start-Service sshd
if (-not (Get-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -ErrorAction SilentlyContinue)) {
  New-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -DisplayName 'OpenSSH Server (sshd)' `
    -Enabled True -Direction Inbound -Protocol TCP -Action Allow -LocalPort 22 -Profile Any
}
# The capability's own rule may cover only some profiles; the VM's network is Public.
Set-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -Profile Any -Enabled True
# Remote commands run in PowerShell.
New-Item -Path 'HKLM:\SOFTWARE\OpenSSH' -Force | Out-Null
New-ItemProperty -Path 'HKLM:\SOFTWARE\OpenSSH' -Name DefaultShell `
  -Value 'C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe' -PropertyType String -Force | Out-Null

# Key for administrators (sshd_config's "Match Group administrators" reads this file).
$keyfile = 'C:\ProgramData\ssh\administrators_authorized_keys'
New-Item -ItemType Directory -Path 'C:\ProgramData\ssh' -Force | Out-Null
Get-Content -Path (Join-Path $here 'ssh_key.pub') | Set-Content -Path $keyfile -Encoding ascii
icacls.exe $keyfile /inheritance:r /grant 'Administrators:F' /grant 'SYSTEM:F'
Restart-Service sshd

# Updates: stop the service now that the capability is in, so nothing reboots mid-run.
Stop-Service wuauserv -ErrorAction SilentlyContinue
Set-Service wuauserv -StartupType Disabled -ErrorAction SilentlyContinue
New-ItemProperty -Path $au -Name NoAutoUpdate -Value 1 -PropertyType DWord -Force | Out-Null

New-Item -ItemType Directory -Path C:\mdi-work -Force | Out-Null
# Do not leave the cached answer file (it holds the password) lying about.
Remove-Item C:\Windows\Panther\unattend.xml, C:\Windows\Panther\Unattend\unattend.xml -Force -ErrorAction SilentlyContinue
Get-Service sshd | Out-String
"ready" | Set-Content C:\mdi-ready.txt
Stop-Transcript | Out-Null
