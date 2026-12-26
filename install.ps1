# Knit for Windows, as your own user: irm https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/install.ps1 | iex
# Installs into %LOCALAPPDATA%\Programs\Knit with scrcpy (mirroring), a Start menu entry, a start at
# sign-in, and firewall rules for ports 1714-1764 (one administrator prompt). Run it again to update.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
# KNIT_RELEASE is for tests and for the window's Update button.
$Release = if ($env:KNIT_RELEASE) { $env:KNIT_RELEASE } else { 'https://github.com/l41n-pr0t0/Knit/releases/latest/download' }
$ScrcpyVersion = '5.2'
$ScrcpySha256 = 'f5f70ed1f7fa09577f1b6d79743623bfd52f325c5e4d3c37eec6771d8234e0fa'
$Dir = Join-Path $env:LOCALAPPDATA 'Programs\Knit'
$Tmp = Join-Path $env:TEMP 'knit-install'
$Elevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
$Notes = New-Object System.Collections.Generic.List[string]

# The loading animation. Windows without colour, small windows and pipes get plain lines instead.
$Loading = @'
using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Threading;

// A wire that lights up as far as the install has come, and under it the current step and the percentage.
// Now and then someone takes the step's text over. It erases itself. C# 5 only: Windows PowerShell 5.1
// compiles this. A window keeps the class it loaded first: give it a new name when its public methods change.
public static class KnitLine {
    const int Length = 42;
    // Older console fonts lack the heavy line.
    static readonly char wire = Environment.GetEnvironmentVariable("WT_SESSION") != null ? '\u2501' : '\u2500';
    static readonly object gate = new object();
    static double target;
    static string text = "", words = "";
    static bool notice;
    static volatile bool finish, stop;
    static Thread thread;
    static Encoding oldEncoding;
    static readonly Random rnd = new Random();
    public static string Error = "";  // why it stopped early, for tests

    public static bool Start() {
        try {
            if (Console.IsOutputRedirected || Console.WindowWidth < 60) return false;
            oldEncoding = Console.OutputEncoding;
            Console.OutputEncoding = new UTF8Encoding(false);
        } catch { return false; }
        target = 0; text = ""; words = ""; phase = 0; field = ""; notice = false; finish = false; stop = false;
        thread = new Thread(Run);
        thread.IsBackground = true;
        thread.Start();
        return true;
    }
    public static void Step(string name, string takeover, bool important) { lock (gate) { text = name; words = takeover; notice = important; } }
    public static void Progress(double done) { lock (gate) target = done; }
    public static void Finish() { finish = true; thread.Join(); }
    public static void Close() {
        if (thread == null) return;
        stop = true;
        thread.Join();
        thread = null;
        try { Console.OutputEncoding = oldEncoding; } catch { }
    }

    static void Run() {
        Stream o = Console.OpenStandardOutput();
        try {
            Send(o, "\u001b[?25l\n\u001b[A\r");
            Loop(o);
        } catch (Exception e) { Error = e.ToString(); }
        try { Send(o, "\u001b[0m\r\u001b[J\u001b[?25h"); } catch { }
    }
    static void Send(Stream o, string s) {
        byte[] b = Encoding.UTF8.GetBytes(s);
        o.Write(b, 0, b.Length);
        o.Flush();
    }

    static void Loop(Stream o) {
        Stopwatch clock = Stopwatch.StartNew();
        double shown = 0, last = 0, end = -1, nextTear = 1.2, tearUntil = 0, since = 0;
        string label = "", say = "";
        double takeAt = 0;
        bool final = false;
        while (!stop) {
            double t = clock.Elapsed.TotalSeconds, goal;
            string now, over;
            bool bright;
            lock (gate) { goal = finish ? 1 : target; now = text; over = words; bright = notice; }
            if (now != label) { label = now; since = t; takeAt = t + 1.5; }
            shown += (goal - shown) * (1 - Math.Exp(-(t - last) * 7));
            last = t;
            if (finish && !final && shown > 0.995) { final = true; say = over; if (say != "") { if (phase == 0) field = label; phase = 1; } }
            if (bright) phase = 0;  // what the user has to do stays readable
            if (phase == 0 && !final && !bright && over != "" && t > takeAt) { say = over; field = label; phase = 1; due = t + 0.3; }
            if (phase > 0) { Take(t, say, label, final); takeAt = t + 11; since = t - 1; }
            if (final && end < 0 && (say == "" || phase == 5)) end = t;
            double fade = end < 0 ? 1 : Math.Max(0, 1 - (t - end) / 0.5);
            if (end >= 0 && t - end > 0.5) return;
            if (t > nextTear) { tearUntil = t + 0.2; nextTear = t + 0.9 + rnd.NextDouble() * 1.6; }
            Draw(o, t, shown * Length, t < tearUntil || (end >= 0 && t - end < 0.15), phase > 0 ? field : label, bright, Math.Min(1, (t - since) / 0.35) * fade, end < 0 ? 0 : fade, fade);
            Thread.Sleep(33);
        }
    }

    // The takeover: the text is deleted, other words are typed as a person would, and it is put back.
    // 1 deleting, 2 typing, 3 reading time, 4 deleting, 5 putting back; at the end it stays with the words.
    static int phase;
    static double due;
    static string field = "";
    static void Take(double t, string say, string label, bool final) {
        if (t < due) return;
        if (phase == 1 || phase == 4) {
            field = field.Substring(0, Math.Max(0, field.Length - 2));
            if (field == "") { phase = phase == 1 ? 2 : 5; due = t + 0.2; }
        } else if (phase == 2) {
            field = say.Substring(0, field.Length + 1);
            due = t + 0.03 + rnd.NextDouble() * 0.07;
            if (field == say) { phase = 3; due = t + 0.8; }
        } else if (phase == 3) phase = final ? 5 : 4;
        else if (!final) {
            field = label.Substring(0, Math.Min(label.Length, field.Length + 2));
            if (field == label) phase = 0;
        }
    }

    static void Draw(Stream o, double t, double head, bool tear, string label, bool bright, double ink, double surge, double fade) {
        StringBuilder s = new StringBuilder("\u001b[?2026h\r ");
        int gap = tear ? rnd.Next(Length - 4) : -9, wide = rnd.Next(2, 5);
        for (int x = 0; x < Length; x++) {
            double lit = Math.Max(0, Math.Min(1, head - x));
            // Light runs along the wire to where it ends, and glows there.
            double tail = ((t * 30 - x) % 24 + 24) % 24, pulse = Math.Exp(-tail / 5) * lit;
            double tip = Math.Exp(-Math.Abs(head - 0.5 - x) / 1.3) * (0.75 + 0.25 * Math.Sin(t * 11));
            double glow = Math.Max(surge, Math.Max(pulse * 0.75, tip));
            double r = 84 + lit * 140, g = 22 + lit * 11, b = 54 + lit * 84;  // Knit's pink, E0218A
            r += (255 - r) * glow; g += (206 - g) * glow; b += (232 - b) * glow;
            char c = wire;
            if (x >= gap && x < gap + wide) {
                // Interference: the wire breaks for a moment, and its colours come apart.
                if (x == gap) { r = 90; g = 240; b = 230; } else if (x == gap + wide - 1) { r = 255; g = 255; b = 255; } else c = ' ';
            }
            Color(s, r * fade, g * fade, b * fade);
            s.Append(c);
        }
        s.Append("\u001b[K\r\n ");
        double back = 40 * (1 - ink);
        if (phase == 2 || phase == 3 || (phase == 4 && field != "") || (phase == 5 && surge > 0)) Color(s, 90 * fade, 240 * fade, 230 * fade);
        else if (bright) Color(s, 255 * ink, 140 * ink + back, 198 * ink + back);  // FF8CC6
        else Color(s, 190 * ink + back, 180 * ink + back, 182 * ink + back);
        s.Append(label);
        int room = Length - 4 - label.Length;
        if (phase > 0 && room > 0) { Color(s, 90 * fade, 240 * fade, 230 * fade); s.Append('\u2588'); room--; }  // the cursor
        s.Append(' ', Math.Max(0, room));
        Percent(s, (int)Math.Min(100, head / Length * 100 + 0.5), tear, fade);
        s.Append("\u001b[0m\u001b[K\u001b[A\r\u001b[?2026l");
        if (Console.WindowWidth > Length + 4) Send(o, s.ToString());
    }
    // The number, four wide. In a glitch some of its digits are wrong, broken or in another colour.
    static void Percent(StringBuilder s, int percent, bool tear, double fade) {
        string number = (percent + "%").PadLeft(4);
        s.Append("\u001b[1m");
        foreach (char digit in number) {
            char c = digit;
            double r = 255, g = 140, b = 198;
            if (tear && c != ' ' && rnd.Next(3) > 0) {
                int kind = rnd.Next(4);
                if (c != '%') c = kind == 0 ? '\u2592' : (char)('0' + rnd.Next(10));
                if (kind == 1) { r = 90; g = 240; b = 230; } else if (kind == 2) { g = 255; b = 255; } else { r = 224; g = 33; b = 138; }
            }
            Color(s, r * fade, g * fade, b * fade);
            s.Append(c);
        }
        s.Append("\u001b[22m");
    }
    static void Color(StringBuilder s, double r, double g, double b) {
        s.Append("\u001b[38;2;").Append(Byte(r)).Append(';').Append(Byte(g)).Append(';').Append(Byte(b)).Append('m');
    }
    static int Byte(double v) { return v <= 0 ? 0 : v >= 255 ? 255 : (int)v; }
}
'@
# What someone types over a step's name while it runs. Up to 36 characters; '' for nothing.
$Takeovers = @{
    'Downloading Knit'   = 'your phone is looking for you'
    'Downloading scrcpy' = 'its screen is on the way'
    'Starting Knit'      = 'now open knit on your phone'
}
$Animated = $false
if ($Host.UI.SupportsVirtualTerminal -and -not $env:NO_COLOR) {
    try {
        if (-not ('KnitLine' -as [type])) { Add-Type -TypeDefinition $Loading }
        $Animated = [KnitLine]::Start()
    } catch { }
}
# The name of a step, and how much of the whole install is done when it starts.
function Write-Step($Text, $Done, [switch]$Important) {
    if ($Animated) { [KnitLine]::Step($Text, [string]$Takeovers[$Text], $Important); [KnitLine]::Progress($Done) } else { Write-Host $Text }
}

# A Windows notification, so the permission prompt is expected and not missed behind other windows.
function Show-Notification($Text) {
    try {
        Add-Type -AssemblyName System.Windows.Forms, System.Drawing
        $Icon = New-Object System.Windows.Forms.NotifyIcon
        $Icon.Icon = [System.Drawing.Icon]::ExtractAssociatedIcon("$Dir\knit.exe")
        $Icon.Visible = $true
        $Icon.ShowBalloonTip(10000, 'Knit', $Text, [System.Windows.Forms.ToolTipIcon]::Info)
        $Icon
    } catch { }
}

# Get-FileHash is missing in a Windows PowerShell that was started from PowerShell 7.
function Get-Sha256($File) {
    $Hash = [Security.Cryptography.SHA256]::Create()
    $In = [IO.File]::OpenRead($File)
    try { [BitConverter]::ToString($Hash.ComputeHash($In)).Replace('-', '') } finally { $In.Dispose(); $Hash.Dispose() }
}

# Downloads piece by piece, so the line shows how far it is: from $From to $To of the whole install.
function Save-Stream($In, $Length, $File, $From, $To) {
    $Out = [IO.File]::Create($File)
    try {
        $Buffer = New-Object byte[] 262144
        $Got = 0
        while (($Read = $In.Read($Buffer, 0, $Buffer.Length)) -gt 0) {
            $Out.Write($Buffer, 0, $Read)
            $Got += $Read
            if ($Length -is [scriptblock]) { $Length = & $Length }
            if ($Animated -and $Length -gt 0) { [KnitLine]::Progress($From + ($To - $From) * [Math]::Min(1.0, $Got / $Length)) }
        }
    } finally { $Out.Dispose() }
}

# With Windows' own curl: GitHub's downloads have four addresses, and where one does not answer, .NET waits 21
# seconds for it before each file, curl 4 at most. False when curl is missing or fails (behind a proxy, for example).
function Get-WithCurl($Url, $File, $SumUrl, $From, $To) {
    $Curl = Get-Command curl.exe -CommandType Application -ErrorAction Ignore | Select-Object -First 1
    if (-not $Curl) { return $false }
    $Info = New-Object Diagnostics.ProcessStartInfo $Curl.Path
    $Info.Arguments = "-fsSL --connect-timeout 8 --speed-limit 1 --speed-time 30 -D `"$File.head`" " +
                      $(if ($SumUrl) { "-o `"$File.sha256`" `"$SumUrl`" " }) + "-o - `"$Url`""
    $Info.UseShellExecute = $false
    $Info.CreateNoWindow = $true
    $Info.RedirectStandardOutput = $Info.RedirectStandardError = $true
    $Process = $null
    try {
        $Process = [Diagnostics.Process]::Start($Info)
        # The last length is this file's: the ones before it belong to redirects and the checksum.
        Save-Stream $Process.StandardOutput.BaseStream {
            $Lengths = @(if (Test-Path "$File.head") { Select-String '^content-length: *(\d+)' "$File.head" })
            if ($Lengths) { [long]$Lengths[-1].Matches[0].Groups[1].Value } else { 0 }
        } $File $From $To
        $Process.WaitForExit()
        return $Process.ExitCode -eq 0
    } catch { return $false }
    finally { if ($Process) { if (-not $Process.HasExited) { $Process.Kill() }; $Process.Dispose() } }
}

# Downloads a file and checks it, against $Url.sha256 when no checksum is given.
function Get-Checked($Url, $File, $Sha256, $From, $To) {
    $SumUrl = if (-not $Sha256) { "$Url.sha256" }
    if (-not (Get-WithCurl $Url $File $SumUrl $From $To)) {
        if ($SumUrl) { Invoke-WebRequest $SumUrl -OutFile "$File.sha256" -UseBasicParsing }
        $Request = [Net.WebRequest]::Create($Url)
        $Request.UserAgent = 'Knit'
        $Response = $Request.GetResponse()
        try { Save-Stream $Response.GetResponseStream() $Response.ContentLength $File $From $To } finally { $Response.Close() }
    }
    if ($SumUrl) { $Sha256 = ((Get-Content "$File.sha256" -Raw).Trim() -split '\s+')[0] }
    if ((Get-Sha256 $File) -ne $Sha256.ToUpper()) { throw "$Url does not match its checksum" }
}

# The folder and version of a scrcpy with its adb that is already on this computer: from the PATH, winget or Scoop.
function Find-Scrcpy {
    $Places = @($env:Path -split ';' | Where-Object { $_ } | ForEach-Object { "$_\scrcpy.exe" }) +
              "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\Genymobile.scrcpy*\scrcpy.exe" +
              "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\Genymobile.scrcpy*\*\scrcpy.exe" +
              "$env:USERPROFILE\scoop\apps\scrcpy\current\scrcpy.exe"
    foreach ($Exe in Get-Item $Places -ErrorAction Ignore) {
        try {
            $Folder = Split-Path $(if ($Exe.Target) { @($Exe.Target)[0] } else { $Exe.FullName })
            if (-not (Test-Path "$Folder\scrcpy-server") -or -not (Test-Path "$Folder\adb.exe")) { continue }
            # Older ones do not work with new Android versions.
            if ((& "$Folder\scrcpy.exe" --version | Out-String) -match 'scrcpy v?(\d+\.\d+)' -and [version]$Matches[1] -ge [version]'3.0') {
                return [pscustomobject]@{ Folder = $Folder; Version = $Matches[1] }
            }
        } catch { }
    }
}

# Runs a command as administrator. Windows asks for permission first, except in an administrator window.
function Invoke-Elevated($Command, $Text, $Done, $Why) {
    $Notice = $null
    if (-not $Elevated) {
        Write-Step $Text $Done -Important
        $Notice = Show-Notification "Press Yes when Windows asks. $Why"
        Start-Sleep 3  # time to read it before the prompt covers the screen
    }
    try { Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', $Command }
    finally { if ($Notice) { $Notice.Dispose() } }
}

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
function Stop-Knit {
    Invoke-Expression $StopCommand
    Wait-NotInUse
    if ((Test-InUse) -and -not $Elevated) {
        try { Invoke-Elevated $StopCommand 'Press Yes to close the running Knit' 0.5 'Knit runs as administrator and has to close for the update.' } catch { }
        Wait-NotInUse
        Write-Step 'Installing Knit' 0.52
    }
}

try {
    Remove-Item $Tmp -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $Tmp, $Dir | Out-Null

    Write-Step 'Downloading Knit' 0
    Get-Checked "$Release/knit-x86_64-windows.zip" "$Tmp\knit.zip" '' 0 0.5
    Write-Step 'Installing Knit' 0.5
    Expand-Archive "$Tmp\knit.zip" $Tmp -Force

    # An update replaces running programs: stop Knit's own first.
    Stop-Knit
    try { Copy-Item "$Tmp\knit-x86_64-windows\*" $Dir -Recurse -Force }
    catch {
        if (Test-InUse) { throw 'Knit is still running, so it was not updated. Restart Windows and run this again.' }
        throw
    }

    # The lock screen's add-on (Unlock from phone) is off until it is turned on in Knit. One that is on has its
    # own copy, updated here (Windows asks for permission).
    $AddOn = Join-Path $env:ProgramFiles 'Knit\knit_unlock.dll'
    if ((Test-Path $AddOn) -and (Get-Sha256 $AddOn) -ne (Get-Sha256 "$Dir\knit_unlock.dll")) {
        Start-Process "$Dir\klink.exe" -ArgumentList 'unlock', 'on' -Wait -WindowStyle Hidden
    }

    if (-not (Test-Path "$Dir\scrcpy\scrcpy.exe") -or -not (Select-String -Quiet -SimpleMatch $ScrcpyVersion "$Dir\scrcpy\VERSION" -ErrorAction SilentlyContinue)) {
        $Found = Find-Scrcpy
        if ($Found) {
            # Copied, so Knit keeps working when that one is moved or removed.
            Write-Step 'Installing scrcpy' 0.9
            Remove-Item "$Dir\scrcpy" -Recurse -Force -ErrorAction SilentlyContinue
            New-Item -ItemType Directory -Force "$Dir\scrcpy" | Out-Null
            Copy-Item "$($Found.Folder)\*" "$Dir\scrcpy" -Include 'scrcpy.exe', 'scrcpy-server', 'adb.exe', '*.dll', '*.png' -Force
            Set-Content "$Dir\scrcpy\VERSION" $Found.Version
        } else {
            Write-Step 'Downloading scrcpy' 0.55
            Get-Checked "https://github.com/Genymobile/scrcpy/releases/download/v$ScrcpyVersion/scrcpy-win64-v$ScrcpyVersion.zip" "$Tmp\scrcpy.zip" $ScrcpySha256 0.55 0.9
            Write-Step 'Installing scrcpy' 0.9
            Expand-Archive "$Tmp\scrcpy.zip" $Tmp -Force
            Remove-Item "$Dir\scrcpy" -Recurse -Force -ErrorAction SilentlyContinue
            Move-Item "$Tmp\scrcpy-win64-v$ScrcpyVersion" "$Dir\scrcpy"
            Set-Content "$Dir\scrcpy\VERSION" $ScrcpyVersion
        }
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
        $Rules = "New-NetFirewallRule -DisplayName 'Knit (TCP)' -Direction Inbound -Action Allow -Protocol TCP -LocalPort 1714-1764 -Program '$Dir\klink.exe' | Out-Null; " +
                 "New-NetFirewallRule -DisplayName 'Knit (UDP)' -Direction Inbound -Action Allow -Protocol UDP -LocalPort 1714-1764 -Program '$Dir\klink.exe' | Out-Null"
        try { Invoke-Elevated $Rules 'Press Yes to let your phone connect' 0.95 'It lets your phone find this computer.' }
        catch { $Notes.Add('Your phone may not find this computer: the firewall permission was not given. Run this again and press Yes.') }
    }

    Remove-Item $Tmp -Recurse -Force -ErrorAction SilentlyContinue
    if ($Animated) { [KnitLine]::Step('Starting Knit', [string]$Takeovers['Starting Knit'], $false); [KnitLine]::Finish() }
    # Always as the normal user: from an administrator window the desktop starts it, as Knit running as
    # administrator could not be closed or updated from a normal window later.
    $Started = $false
    if ($Elevated) {
        Start-Process explorer.exe -ArgumentList "`"$Startup\Knit.lnk`""
        for ($i = 0; $i -lt 20 -and -not $Started; $i++) {
            Start-Sleep -Milliseconds 300
            $Started = [bool](Get-Process knit -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Dir\*" })
        }
        if ($Started) { Start-Process explorer.exe -ArgumentList "`"$Programs\Knit.lnk`"" }
    }
    if (-not $Started) {
        Start-Process "$Dir\knit.exe" -ArgumentList '--tray'
        Start-Process "$Dir\knit.exe"
    }
} finally { if ($Animated) { [KnitLine]::Close() } }
$Notes | ForEach-Object { Write-Warning $_ }
if (-not (Test-Path "$env:ProgramFiles\SSHFS-Win\bin\sshfs.exe")) { Write-Host 'To open the phone''s files as a drive: winget install SSHFS-Win.SSHFS-Win' }
if (-not (Get-Service ViGEmBus -ErrorAction SilentlyContinue)) { Write-Host 'To use the phone as a gamepad: winget install ViGEm.ViGEmBus, then restart Knit' }
if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) { Write-Host 'To use the phone as a second monitor (with a secondary or virtual display): winget install Gyan.FFmpeg' }
Write-Host "Knit $(Get-Content "$Dir\VERSION") is installed. Open Knit on your phone and tap this computer to pair."
if (Test-Path "$Dir\bin\knit.exe") { Write-Host 'In a terminal: knit devices, or knit help for every command.' }
