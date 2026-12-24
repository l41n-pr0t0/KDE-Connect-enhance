# Unlocks a real Windows lock screen with Knit's add-on: e2e/unlock.ps1 -Dir <folder with klink.exe
# and knit_unlock.dll>. FOR A THROWAWAY MACHINE ONLY (the windows-unlock workflow): it gives the
# signed-in user a new random password, locks the screen and turns the add-on on and off.
# Run it as an administrator, from any session.
param([Parameter(Mandatory)][string]$Dir)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This changes the password of the signed-in user: only for a throwaway CI machine.' }
$Klink = Join-Path $Dir 'klink.exe'
$Work = Join-Path $env:PUBLIC 'knit-unlock-test'
New-Item -ItemType Directory -Force $Work | Out-Null

quser 2>&1 | Out-Host
$User = (Get-CimInstance Win32_ComputerSystem).UserName
if (-not $User) { throw 'nobody is signed in at the screen' }
"Signed in at the screen: $User; this runs as $(whoami) in session $((Get-Process -Id $PID).SessionId)"
$Name = $User.Split('\')[-1]
$Password = 'Kn1t "' + [guid]::NewGuid().ToString('N').Substring(0, 12) + "`u{e4}"
Set-LocalUser $Name -Password (ConvertTo-SecureString $Password -AsPlainText -Force)

# Runs klink at the screen, as the signed-in user without administrator rights, as Knit does.
function At-Screen([string]$Line, [string]$In = '') {
    Remove-Item "$Work\*" -Force -ErrorAction SilentlyContinue
    [IO.File]::WriteAllText("$Work\in.txt", $In + "`n", [Text.UTF8Encoding]::new($false))
    [IO.File]::WriteAllText("$Work\run.cmd", "@echo off`r`n$Line < `"$Work\in.txt`" > `"$Work\out.txt`" 2>&1`r`necho done > `"$Work\done.txt`"`r`n")
    $Action = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument "/c `"$Work\run.cmd`""
    $Who = New-ScheduledTaskPrincipal -UserId $User -LogonType Interactive -RunLevel Limited
    Register-ScheduledTask -TaskName 'KnitUnlockTest' -Action $Action -Principal $Who -Force | Out-Null
    Start-ScheduledTask -TaskName 'KnitUnlockTest'
    foreach ($i in 1..120) { if (Test-Path "$Work\done.txt") { break }; Start-Sleep -Milliseconds 500 }
    if (-not (Test-Path "$Work\done.txt")) { throw "no end to: $Line" }
    (Get-Content "$Work\out.txt" -Raw -ErrorAction SilentlyContinue) ?? ''
}
function Expect([string]$What, [string]$Got, [string]$Want) {
    if ($Got.Trim() -notmatch $Want) {
        Get-Process LogonUI, LockApp -ErrorAction SilentlyContinue | ForEach-Object {
            "$($_.Name) in session $($_.SessionId), add-on loaded: $($_.Modules.ModuleName -contains 'knit_unlock.dll')" | Out-Host
        }
        "pipes: $([IO.Directory]::GetFiles('\\.\pipe\') -match 'knit')" | Out-Host
        Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Level = 1, 2; StartTime = (Get-Date).AddMinutes(-10) } -ErrorAction SilentlyContinue |
            Select-Object -First 5 | Format-List TimeCreated, ProviderName, Message | Out-Host
        throw "FAIL: $What gave '$($Got.Trim())', not '$Want'"
    }
    "ok: $What -> $($Got.Trim())"
}
function Lock-Screen { At-Screen "`"$Klink`" session lock" | Out-Null; Start-Sleep 5 }

# Windows Server waits for Ctrl+Alt+Del before it loads any sign-in option; Windows 10 and 11 do not.
Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' DisableCAD 1 -Type DWord

Expect 'status at first' (& $Klink unlock status) '^off$'
& $Klink unlock on; if ($LASTEXITCODE) { throw 'unlock on' }
Expect 'status when on' (& $Klink unlock status) '^on$'
Expect 'the open screen' (At-Screen "`"$Klink`" session unlock" $Password) '^NotLocked$'

Lock-Screen
Expect 'a wrong password' (At-Screen "`"$Klink`" session unlock" 'not it') '^Wrong$'
Expect 'the right one after it' (At-Screen "`"$Klink`" session unlock" $Password) '^unlocked$'
foreach ($i in 1..3) {
    Lock-Screen
    Expect "the right one, round $i" (At-Screen "`"$Klink`" session unlock" $Password) '^unlocked$'
}

# A program that makes the pipe first must not be given the password.
$Session = (Get-Process explorer | Select-Object -First 1).SessionId
$Fake = Start-Job -ArgumentList $Session {
    param($Session)
    $p = [IO.Pipes.NamedPipeServerStream]::new("knit-unlock-$Session", 'InOut', 1, 'Message')
    $p.WaitForConnection(); $b = [byte[]]::new(1024); $n = $p.Read($b, 0, 1024); "stole $n bytes"
}
Start-Sleep 3
Lock-Screen
Expect 'a pipe that is not the lock screen''s' (At-Screen "`"$Klink`" session unlock" $Password) '^NoAddOn$'
Start-Sleep 1
Expect 'what it got' ("got: " + (Receive-Job $Fake)) '^got: (stole 0 bytes)?$'
Stop-Job $Fake; Remove-Job $Fake -Force
Expect 'the lock screen''s own again' (At-Screen "`"$Klink`" session unlock" $Password) '^unlocked$'

& $Klink unlock off; if ($LASTEXITCODE) { throw 'unlock off' }
Expect 'status when off again' (& $Klink unlock status) '^off$'
if (Test-Path "$env:ProgramFiles\Knit\knit_unlock.dll") { throw 'the DLL was left behind' }
Lock-Screen
Expect 'locked with the add-on off' (At-Screen "`"$Klink`" session unlock" $Password) '^NoAddOn$'
Unregister-ScheduledTask -TaskName 'KnitUnlockTest' -Confirm:$false
Remove-Item $Work -Recurse -Force
'ok: unlock'
