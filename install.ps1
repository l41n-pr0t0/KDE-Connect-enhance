# Knit for Windows, as your own user: irm https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/install.ps1 | iex
# Installs into %LOCALAPPDATA%\Programs\Knit with scrcpy (mirroring), a Start menu entry, a start at
# sign-in, and firewall rules for ports 1714-1764 (one administrator prompt). Run it again to update.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
# The Windows preview; releases/latest/download once a release has the Windows zip. KNIT_RELEASE is for tests.
$Release = if ($env:KNIT_RELEASE) { $env:KNIT_RELEASE } else { 'https://github.com/l41n-pr0t0/Knit/releases/download/windows-preview' }
$ScrcpyVersion = '5.2'
$ScrcpySha256 = 'f5f70ed1f7fa09577f1b6d79743623bfd52f325c5e4d3c37eec6771d8234e0fa'
$Dir = Join-Path $env:LOCALAPPDATA 'Programs\Knit'
$Tmp = Join-Path $env:TEMP 'knit-install'

function Get-Checked($Url, $File, $Sha256) {
    Invoke-WebRequest $Url -OutFile $File -UseBasicParsing
    if ((Get-FileHash $File -Algorithm SHA256).Hash -ne $Sha256.ToUpper()) { throw "$Url does not match its checksum" }
}

Remove-Item $Tmp -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $Tmp, $Dir | Out-Null

Write-Host 'Downloading Knit'
Invoke-WebRequest "$Release/knit-x86_64-windows.zip.sha256" -OutFile "$Tmp\knit.sha256" -UseBasicParsing
$Sha = ((Get-Content "$Tmp\knit.sha256" -Raw).Trim() -split '\s+')[0]
Get-Checked "$Release/knit-x86_64-windows.zip" "$Tmp\knit.zip" $Sha
Expand-Archive "$Tmp\knit.zip" $Tmp -Force

# An update replaces running programs: stop Knit's own first.
Get-Process klink, knit, klink-relay, scrcpy, adb -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Dir\*" } | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500
Copy-Item "$Tmp\knit-x86_64-windows\*" $Dir -Recurse -Force

# The lock screen's add-on (Unlock from phone) is off until it is turned on in Knit. One that is on has its
# own copy, updated here (Windows asks for permission).
$AddOn = Join-Path $env:ProgramFiles 'Knit\knit_unlock.dll'
if ((Test-Path $AddOn) -and (Get-FileHash $AddOn).Hash -ne (Get-FileHash "$Dir\knit_unlock.dll").Hash) {
    Start-Process "$Dir\klink.exe" -ArgumentList 'unlock', 'on' -Wait -WindowStyle Hidden
}

if (-not (Test-Path "$Dir\scrcpy\scrcpy.exe") -or -not (Select-String -Quiet -SimpleMatch $ScrcpyVersion "$Dir\scrcpy\VERSION" -ErrorAction SilentlyContinue)) {
    Write-Host "Downloading scrcpy $ScrcpyVersion (mirroring and the camera)"
    Get-Checked "https://github.com/Genymobile/scrcpy/releases/download/v$ScrcpyVersion/scrcpy-win64-v$ScrcpyVersion.zip" "$Tmp\scrcpy.zip" $ScrcpySha256
    Expand-Archive "$Tmp\scrcpy.zip" $Tmp -Force
    Remove-Item "$Dir\scrcpy" -Recurse -Force -ErrorAction SilentlyContinue
    Move-Item "$Tmp\scrcpy-win64-v$ScrcpyVersion" "$Dir\scrcpy"
    Set-Content "$Dir\scrcpy\VERSION" $ScrcpyVersion
}

$Shell = New-Object -ComObject WScript.Shell
$Programs = [Environment]::GetFolderPath('Programs')
$Startup = [Environment]::GetFolderPath('Startup')
$Link = $Shell.CreateShortcut("$Programs\Knit.lnk"); $Link.TargetPath = "$Dir\knit.exe"; $Link.Save()
$Link = $Shell.CreateShortcut("$Startup\Knit.lnk"); $Link.TargetPath = "$Dir\knit.exe"; $Link.Arguments = '--tray'; $Link.Save()

# `knit devices` and the like, in this terminal and new ones: Knit\bin on this user's PATH. Written through
# the registry, as SetEnvironmentVariable would expand the %NAMES% already in it.
if (Test-Path "$Dir\bin\knit.exe") {
    $Key = Get-Item HKCU:\Environment
    $UserPath = $Key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    if (($UserPath -split ';') -notcontains "$Dir\bin") {
        Set-ItemProperty HKCU:\Environment Path ((@($UserPath.TrimEnd(';'), "$Dir\bin") | Where-Object { $_ }) -join ';') -Type ExpandString
        [Environment]::SetEnvironmentVariable('KNIT_PATH_CHANGED', $null, 'User') # tells Windows to read it again
    }
    if (($env:Path -split ';') -notcontains "$Dir\bin") { $env:Path = "$($env:Path.TrimEnd(';'));$Dir\bin" }
}

# Phones find and reach the computer on ports 1714-1764, TCP and UDP, for klink.exe only.
if (-not (Get-NetFirewallRule -DisplayName 'Knit (TCP)' -ErrorAction SilentlyContinue)) {
    Write-Host 'Allowing Knit through the firewall (Windows asks for permission)'
    $Rules = "New-NetFirewallRule -DisplayName 'Knit (TCP)' -Direction Inbound -Action Allow -Protocol TCP -LocalPort 1714-1764 -Program '$Dir\klink.exe' | Out-Null; " +
             "New-NetFirewallRule -DisplayName 'Knit (UDP)' -Direction Inbound -Action Allow -Protocol UDP -LocalPort 1714-1764 -Program '$Dir\klink.exe' | Out-Null"
    try { Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', $Rules }
    catch { Write-Warning 'Firewall rules not added: phones may not find this computer. Run this again and accept the prompt.' }
}

Remove-Item $Tmp -Recurse -Force -ErrorAction SilentlyContinue
Start-Process "$Dir\knit.exe" -ArgumentList '--tray'
Start-Process "$Dir\knit.exe"
if (-not (Test-Path "$env:ProgramFiles\SSHFS-Win\bin\sshfs.exe")) { Write-Host 'To open the phone''s files as a drive: winget install SSHFS-Win.SSHFS-Win' }
if (-not (Get-Service ViGEmBus -ErrorAction SilentlyContinue)) { Write-Host 'To use the phone as a gamepad: winget install ViGEm.ViGEmBus, then restart Knit' }
Write-Host "Knit $(Get-Content "$Dir\VERSION") is installed. Open Knit on your phone and tap this computer to pair."
if (Test-Path "$Dir\bin\knit.exe") { Write-Host 'In a terminal: knit devices, or knit help for every command.' }
