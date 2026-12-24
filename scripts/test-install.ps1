# Installs Knit the way the README says (irm | iex), updates it and removes it, on a throwaway Windows
# machine: test-install.ps1 <folder with knit-x86_64-windows.zip and .sha256>. It changes this user's setup.
param([Parameter(Mandatory)][string]$Site)
$ErrorActionPreference = 'Stop'
$Root = Split-Path $PSScriptRoot
$Dir = Join-Path $env:LOCALAPPDATA 'Programs\Knit'
$Links = "$([Environment]::GetFolderPath('Programs'))\Knit.lnk", "$([Environment]::GetFolderPath('Startup'))\Knit.lnk"
Copy-Item "$Root\install.ps1", "$Root\uninstall.ps1" $Site
$Web = Start-Process python -ArgumentList '-m', 'http.server', '8123', '--bind', '127.0.0.1', '--directory', "`"$((Resolve-Path $Site).Path)`"" -PassThru -WindowStyle Hidden
Start-Sleep 3
$env:KNIT_RELEASE = 'http://127.0.0.1:8123'

function Check($What, $Ok) { if (-not $Ok) { throw "FAIL: $What" }; Write-Host "ok: $What" }
function Running($Name) { @(Get-Process $Name -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Dir\*" }).Count -gt 0 }

function UserPath { (Get-Item HKCU:\Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames') }
Set-ItemProperty HKCU:\Environment Path '%USERPROFILE%\knit-test' -Type ExpandString

try {
    foreach ($Round in 'install', 'update') {
        Invoke-RestMethod "$env:KNIT_RELEASE/install.ps1" | Invoke-Expression
        foreach ($File in 'knit.exe', 'bin\knit.exe', 'klink.exe', 'klink-relay.exe', 'knit_unlock.dll', 'VERSION', 'scrcpy\scrcpy.exe', 'scrcpy\adb.exe') {
            Check "${Round}: $File" (Test-Path "$Dir\$File")
        }
        foreach ($Link in $Links) { Check "${Round}: $Link" (Test-Path $Link) }
        foreach ($Rule in 'Knit (TCP)', 'Knit (UDP)') { Check "${Round}: one firewall rule $Rule" (@(Get-NetFirewallRule -DisplayName $Rule).Count -eq 1) }
        for ($i = 0; $i -lt 30 -and -not (Get-NetTCPConnection -State Listen -LocalPort 1716 -ErrorAction SilentlyContinue); $i++) { Start-Sleep 1 }
        Check "${Round}: the tray and the service run" ((Running 'knit') -and (Running 'klink'))
        Check "${Round}: the service listens for phones" (Get-NetTCPConnection -State Listen -LocalPort 1716 -ErrorAction SilentlyContinue)
        Check "${Round}: Unlock from phone is off" (-not (Test-Path "$env:ProgramFiles\Knit\knit_unlock.dll"))
        Check "${Round}: PATH has Knit once, the rest as it was" ((UserPath) -eq "%USERPROFILE%\knit-test;$Dir\bin")
        Check "${Round}: knit is the terminal command" ((Get-Command knit).Source -eq "$Dir\bin\knit.exe")
        $Help = (knit help) -join "`n"
        Check "${Round}: knit help lists the commands" ($LASTEXITCODE -eq 0 -and $Help -match 'commands: devices')
        # An administrator window has the desktop start Knit, or starts it itself where there is no desktop.
        $Parents = Get-CimInstance Win32_Process -Filter "Name = 'knit.exe'" | ForEach-Object { (Get-Process -Id $_.ParentProcessId -ErrorAction SilentlyContinue).Name }
        Write-Host "${Round}: Knit was started by: $($Parents -join ', ')"
        & "$Dir\scrcpy\adb.exe" version
        Check "${Round}: adb starts" ($LASTEXITCODE -eq 0)
    }
    Invoke-RestMethod "$env:KNIT_RELEASE/uninstall.ps1" | Invoke-Expression
    Check 'removed: PATH is as it was' ((UserPath) -eq '%USERPROFILE%\knit-test')
    Check 'removed: the programs' (-not (Test-Path $Dir))
    foreach ($Link in $Links) { Check "removed: $Link" (-not (Test-Path $Link)) }
    Check 'removed: the firewall rules' (-not (Get-NetFirewallRule -DisplayName 'Knit (*' -ErrorAction SilentlyContinue))
} finally { Stop-Process $Web -Force -ErrorAction SilentlyContinue }
