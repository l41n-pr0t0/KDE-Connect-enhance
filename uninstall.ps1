# Removes Knit for Windows: irm https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/uninstall.ps1 | iex
# Pairings and settings in %APPDATA%\klink are kept; delete that folder too to forget them.
$ErrorActionPreference = 'Stop'
$Dir = Join-Path $env:LOCALAPPDATA 'Programs\Knit'
# Whether a program in Knit's folder still runs, also one that runs as administrator: a normal window can
# neither see its path nor stop it.
function Test-InUse {
    foreach ($File in Get-ChildItem $Dir -Recurse -Include *.exe, *.dll -ErrorAction SilentlyContinue) {
        try { [IO.File]::Open($File.FullName, 'Open', 'ReadWrite', 'None').Dispose() }
        catch { if ($_.Exception.InnerException -is [IO.IOException]) { return $true } }
    }
    $false
}
function Wait-NotInUse { for ($i = 0; $i -lt 10 -and (Test-InUse); $i++) { Start-Sleep -Milliseconds 300 } }

# adb keeps running after Knit and would hold its folder.
$StopCommand = "Get-Process klink, knit, klink-relay, scrcpy, adb -ErrorAction SilentlyContinue | " +
               "Where-Object { `$_.Path -like '$($Dir.Replace("'", "''"))\*' } | Stop-Process -Force -ErrorAction SilentlyContinue"
Invoke-Expression $StopCommand
Wait-NotInUse
if (Test-InUse) {
    Write-Host 'Knit runs as administrator: press Yes when Windows asks, to close it.'
    try { Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', $StopCommand } catch { }
    Wait-NotInUse
    if (Test-InUse) { throw 'Knit is still running, so it was not removed. Restart Windows and run this again.' }
}
# The lock screen's add-on first, while the program that takes it out is still here.
if (Test-Path "$env:ProgramFiles\Knit\knit_unlock.dll") {
    Start-Process "$Dir\klink.exe" -ArgumentList 'unlock', 'off' -Wait -WindowStyle Hidden
    if (Test-Path "$env:ProgramFiles\Knit\knit_unlock.dll") { throw 'Unlock from phone is still on: run this again and accept the prompt.' }
}
Remove-Item "$([Environment]::GetFolderPath('Programs'))\Knit.lnk", "$([Environment]::GetFolderPath('Startup'))\Knit.lnk" -Force -ErrorAction SilentlyContinue
Remove-Item "HKCU:\Software\Classes\AppUserModelId\io.github.l41n_pr0t0.klink" -Recurse -Force -ErrorAction SilentlyContinue
$UserPath = (Get-Item HKCU:\Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames')
if (($UserPath -split ';') -contains "$Dir\bin") {
    Set-ItemProperty HKCU:\Environment Path (($UserPath -split ';' | Where-Object { $_ -ne "$Dir\bin" }) -join ';') -Type ExpandString
    [Environment]::SetEnvironmentVariable('KNIT_PATH_CHANGED', $null, 'User') # tells Windows to read it again
}
$env:Path = ($env:Path -split ';' | Where-Object { $_ -ne "$Dir\bin" }) -join ';'
Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
if (Test-Path $Dir) { Write-Warning "Some files are still in use. Restart Windows, then delete $Dir." }
if (Get-NetFirewallRule -DisplayName 'Knit (TCP)' -ErrorAction SilentlyContinue) {
    try { Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', "Remove-NetFirewallRule -DisplayName 'Knit (TCP)', 'Knit (UDP)'" }
    catch { Write-Warning 'Firewall rules left in place: remove "Knit (TCP)" and "Knit (UDP)" in Windows Defender Firewall.' }
}
Write-Host 'Knit is removed.'
