<p align="center">
  <img src="desktop/klink.svg" width="96" alt="Knit logo">
</p>

<h1 align="center">Knit</h1>

<p align="center">
  <b>Your phone and your computer, as one.</b><br>
  An open-source KDE Connect alternative.<br>
  Files, clipboard, calls, media, remote control, screen mirroring and a gamepad,
  over Wi-Fi, USB or Bluetooth. Desktop app written in Rust, for Linux, with a Windows preview.
</p>

<p align="center">
  <img alt="version" src="https://img.shields.io/badge/version-0.2.0-E0218A">
  <img alt="desktop" src="https://img.shields.io/badge/desktop-Linux-333">
  <img alt="windows" src="https://img.shields.io/badge/Windows-preview-555">
  <img alt="phone" src="https://img.shields.io/badge/phone-Android-333">
  <img alt="license" src="https://img.shields.io/badge/license-GPL-333">
</p>

Knit is an open-source alternative to [KDE Connect](https://kdeconnect.kde.org/), heavily inspired by it, and speaks its protocol. It is a separate app, and adds a game controller, a drawing board, sound either way, screen mirroring and more. [How the two compare](#knit-and-kde-connect).

---

<p align="center">
<img src="docs/demo.gif" width="720" alt="Drawing on the phone's board (left) appears live on the computer's screen (right): wires, a portrait with a bob haircut, and the words present day, present time and let's all love knit">
<br><sub>Drawn on the phone (left), live on the computer (right).</sub>
</p>

<p align="center">
<img src="docs/screenshots/device.jpg" width="160" alt="Device page: Send files, Remote input, Drawing tablet, Presentation, Run command, Clipboard, Mirror, Camera">
<img src="docs/screenshots/send.jpg" width="160" alt="Send: File, Folder, Media, Clipboard and the computer to send to">
<img src="docs/screenshots/remote-input.jpg" width="160" alt="Remote input: touchpad, mouse buttons, Keyboard and Type and send">
<img src="docs/screenshots/drawing.jpg" width="160" alt="Drawing board: a portrait drawn in white and green, with the toolbar below">
</p>
<p align="center">
<img src="docs/screenshots/presentation.jpg" width="160" alt="Presentation remote: timer, big Next, Previous and the tilt-to-aim pointer">
<img src="docs/screenshots/run-command.jpg" width="160" alt="Run command: Lock, Unlock and Ping, with Add, More and drag handles">
<img src="docs/screenshots/type-and-send.jpg" width="160" alt="Type and send: text, Press Enter after sending, Send to computer">
<img src="docs/screenshots/settings.jpg" width="160" alt="Settings: theme, app icon, accent colour, name">
</p>

## Features

- <img src="docs/icons/send.svg" width="18" align="top"> **Send files and folders**: Files, whole folders, photos or the clipboard, both ways.
- <img src="docs/icons/clipboard.svg" width="18" align="top"> **Clipboard**: Copy text or a picture on one, paste it on the other, with a history on both.
- <img src="docs/icons/look.svg" width="18" align="top"> **Photos and wallpaper**: The phone's photos and videos in the Knit window, to look at or save, with its wallpaper softly behind the window.
- <img src="docs/icons/browse.svg" width="18" align="top"> **Folder sync**: Pick a folder on the phone and one on the computer; they stay the same whenever the two are connected.
- <img src="docs/icons/texts.svg" width="18" align="top"> **Calls**: Calls pop up on the computer, and music pauses while you talk.
- <img src="docs/icons/media.svg" width="18" align="top"> **Media control**: Lyrics, cover art, controls and volume for what plays on the computer.
- <img src="docs/icons/sound.svg" width="18" align="top"> **Sound, either way**: The computer's sound on the phone, the phone's on the computer, or both playing in sync, whichever one the sound comes from.
- <img src="docs/icons/remote.svg" width="18" align="top"> **Remote input**: Touchpad, live keyboard, *Type and send* and a TV remote.
- <img src="docs/icons/gamepad.svg" width="18" align="top"> **Game controller**: The phone becomes a Linux gamepad for Steam and any game.
- <img src="docs/icons/presentation.svg" width="18" align="top"> **Presentation remote**: Next, previous, a timer and a tilt-to-aim laser pointer.
- <img src="docs/icons/drawing.svg" width="18" align="top"> **Drawing board**: Draw on the computer's screen with a finger or stylus: colours, shapes, text, eraser, undo, pages, a white or black board with or without a grid, and the computer's screen on the phone. Save the board as a picture.
- <img src="docs/icons/commands.svg" width="18" align="top"> **Run commands**: Your own commands from the phone, in the order you drag them to. Lock and Unlock ask for your fingerprint.
- <img src="docs/icons/commands.svg" width="18" align="top"> **Unlock Windows**: Open the lock screen with your password, typed on the phone or kept there behind your fingerprint. Off until you turn it on.
- <img src="docs/icons/mirror.svg" width="18" align="top"> **Screen mirroring**: Show and control the phone on the computer, over a cable or wirelessly over Wi-Fi, with one tap.
- <img src="docs/icons/mirror.svg" width="18" align="top"> **Phone camera**: The phone's camera in a window on the computer, by cable or over Wi-Fi.
- <img src="docs/icons/mirror.svg" width="18" align="top"> **Second monitor**: The phone as an extra screen for the computer: tap to click, two fingers to scroll.
- <img src="docs/icons/browse.svg" width="18" align="top"> **Browse files, both ways**: The phone's storage in your file manager, and the computer's home folder on the phone.
- <img src="docs/icons/find.svg" width="18" align="top"> **Find my phone**: Ring the phone even on silent, or ring the computer from the phone.
- <img src="docs/icons/battery.svg" width="18" align="top"> **Phone status**: The phone's charge and network on the computer and in the tray.
- <img src="docs/icons/tray.svg" width="18" align="top"> **Tray**: Phone status, mirroring and the camera from the system tray on any desktop.
- <img src="docs/icons/settings.svg" width="18" align="top"> **Settings per device**: Each computer gets its own plugins and settings: pointer speed, volume keys, ink, ringtone and more.
- <img src="docs/icons/look.svg" width="18" align="top"> **Your look**: Themes, accent colours, app icons, an icon per device, and groups to sort your devices into.
- <img src="docs/icons/connection.svg" width="18" align="top"> **Any connection**: Wi-Fi, hotspot, Bluetooth, cable, or a relay. Paired devices only, encrypted, no account.

**[Every feature in detail →](docs/FEATURES.md)**: how to use each one, its settings and what it needs.

### Coming next

- **Texts (SMS)** and **phone notifications** on the computer. They work, but Google Play Protect blocks apps with them when installed from GitHub, so they wait for an app-store release.
- QR-code pairing.
- **Windows.** Everything but the second monitor is written, and the phone shows only what the computer has. A preview is out to try, see [Set up](#1-computer); the full release comes after more testing.

## Knit and KDE Connect

KDE Connect is the mature choice, on more platforms and in the app stores. Knit is young, and goes further on a few things.

| | Knit | KDE Connect |
|---|---|---|
| Drawing | **Full board** | Tablet |
| Gamepad | **Yes** | No |
| Computer sound on the phone | **Yes, or both in sync** | No |
| Screen mirroring | **Yes, with control** | No |
| Wireless mirroring | **Yes, over Wi-Fi** | No |
| Phone camera on the computer | **Yes** | No |
| Phone sound on the computer | **Yes** | No |
| Lyrics for what plays | **Yes** | No |
| Run commands | **Fingerprint, reorder** | Yes |
| No shared Wi-Fi | **Own relay** | VPN |
| Look | **Themes, app icons** | Light, dark |
| Files, clipboard, media, remote input and more | Yes | Yes |
| SMS, notifications | Not yet | **Yes** |
| Folder sync | **Yes** | No |
| Clipboard pictures and history | **Yes** | No |
| Phone's photos in the window | **Yes** | No |
| Second monitor | Yes | Yes |
| Computer | Linux (Windows preview) | **Linux, Windows, macOS** |
| Phone | Android | **Android, iPhone, more** |
| Phone app from | GitHub | **Play, F-Droid, App Store** |

**Pairing Knit with the KDE Connect app:** the keys will not match, because Knit shows six digits and KDE Connect shows letters and numbers. You can't use them to check that you are pairing with the right device, so use Knit on both sides.

Checked in December 2026. Something wrong or out of date? Please [open an issue](https://github.com/l41n-pr0t0/Knit/issues).

## Works on

<p>
<img src="docs/icons/os/fedora.svg" width="36" alt="Fedora" title="Fedora, including Silverblue, Kinoite and Bazzite">&nbsp;
<img src="docs/icons/os/debian.svg" width="36" alt="Debian" title="Debian">&nbsp;
<img src="docs/icons/os/ubuntu.svg" width="36" alt="Ubuntu" title="Ubuntu">&nbsp;
<img src="docs/icons/os/kali.svg" width="36" alt="Kali" title="Kali">&nbsp;
<img src="docs/icons/os/arch.svg" width="36" alt="Arch" title="Arch">&nbsp;
<img src="docs/icons/os/cachyos.svg" width="36" alt="CachyOS" title="CachyOS">&nbsp;
<img src="docs/icons/os/nixos.svg" width="36" alt="NixOS" title="NixOS">&nbsp;
<img src="docs/icons/os/android.svg" width="36" alt="Android" title="Android 8 or later">&nbsp;
<img src="docs/icons/os/windows.svg" width="36" alt="Windows" title="Windows: preview">
</p>

| Platform | Supported |
|---|---|
| **Linux** | Fedora (also Atomic: Silverblue, Kinoite, Bazzite), Debian, Ubuntu, Kali, Arch, CachyOS, NixOS. Other distros: build from source. |
| **Desktops** | KDE Plasma, GNOME, XFCE, Cinnamon, Hyprland, Sway and others, on Wayland or X11. |
| **Phone** | Android 8 or later. |
| **Windows** | Preview: one PowerShell command, see below. |

## Set up

Two parts: the computer first, then the phone.

### 1. Computer

One command, for your system.

#### <img src="docs/icons/os/linux.svg" width="20" align="top"> Linux

In a terminal, as your own user (not root):

```sh
curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/install.sh | sh
```

It installs Knit and the tools your distro packages, opens ports 1714-1764 in the firewall, and puts Knit in the system tray at every login. To update, press **Update** in Knit's settings, or run it again. What it did is in `~/.local/share/klink/install.log`. On Fedora Atomic, NixOS, Hyprland or Sway, open your system below too.

#### <img src="docs/icons/os/windows.svg" width="20" align="top"> Windows (preview)

In PowerShell, as your own user (not as administrator):

```powershell
irm https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/install.ps1 | iex
```

It installs Knit with everything for mirroring and the camera (scrcpy and adb; the ones you already have are used instead of a download), adds it to the Start menu, starts it at sign-in, and asks once for permission to open ports 1714-1764 in the firewall: a notification tells you when, press Yes. To update, press **Update** in Knit's settings, or run it again.

#### More

<details>
<summary><b>Windows</b>: what works, extras for the gamepad and the phone's files</summary>

Knit goes into `%LOCALAPPDATA%\Programs\Knit`, with its own copy of [scrcpy](https://github.com/Genymobile/scrcpy). The programs are not signed yet.

What Windows has: pairing, clipboard, sending files, the computer's files, notifications, calls, find my phone, Run command, Unlock from phone (off until you turn it on), remote input, the TV remote, presentation with the laser dot, drawing, media (titles, cover art, seeking), volume, sound both ways, mirroring, Bluetooth and the tray icon. Two features need a program of their own: the phone as a gamepad (`winget install ViGEm.ViGEmBus`, then restart Knit) and the phone's files as a drive (`winget install SSHFS-Win.SSHFS-Win`). The second monitor is Linux only. Tested on one Windows 11 PC. With a Galaxy S24 Ultra: pairing, typing, drawing, the presentation remote, Ping and Lock, media, Ring computer, sound both ways, mirroring by cable and Wi-Fi, and the camera. Between two copies of Knit on that PC: clipboard, files, folder sync, Run command and the ringing screen. Not tested there yet: Unlock, calls, Bluetooth, the gamepad and the phone's files as a drive. Please [open an issue](https://github.com/l41n-pr0t0/Knit/issues) if something fails.

Build it yourself: `sh scripts/build-windows.sh` (on Linux, with MinGW) makes `dist/knit-x86_64-windows.zip`.
</details>

<details>
<summary><b>Fedora Atomic</b> (Silverblue, Kinoite, Bazzite)</summary>

The script installs Knit and prints one `sudo rpm-ostree install ...` line for the tools. Run it, then reboot.
</details>

<details>
<summary><b>NixOS</b> and Nix</summary>

Add the flake to your system flake and turn it on:

```nix
inputs.knit.url = "github:l41n-pr0t0/Knit";
# in your nixosSystem modules:
knit.nixosModules.default
{ programs.knit.enable = true; }
```

Elsewhere with Nix: `nix run github:l41n-pr0t0/Knit#knit` (the service: `nix run github:l41n-pr0t0/Knit#klink`).
</details>

<details>
<summary><b>Hyprland, Sway</b> and other tiling setups</summary>

Start the tray from your config: `exec-once = knit --tray` (Hyprland) or `exec knit --tray` (Sway). Other desktops start it on their own.
</details>

<details>
<summary><b>Dependencies</b>: what each tool is for</summary>

`install.sh` and the NixOS module install these. All are optional: a missing tool turns off only the feature that needs it.

| <img src="docs/icons/deps.svg" width="20"> Tool | Package (Fedora / Debian, Ubuntu / Arch) | Needed for |
|---|---|---|
| [**scrcpy**](https://github.com/Genymobile/scrcpy) | `scrcpy` (Fedora: [zeno/scrcpy COPR](https://copr.fedorainfracloud.org/coprs/zeno/scrcpy/)) | Screen mirroring, the phone's camera in a window |
| **adb** | `android-tools` / `adb` / `android-tools` | Mirroring over USB and Wi-Fi |
| **sshfs** | `fuse-sshfs` / `sshfs` / `sshfs` | Browsing the phone's files |
| **wl-clipboard**, **xclip** | same names | Clipboard on Wayland and X11 |
| **wtype** | `wtype` | Typing from the phone on Wayland |
| **notify-send** | `libnotify` / `libnotify-bin` / `libnotify` | Notifications on the computer |
| **pactl**, **parec**, **pacat** | `pulseaudio-utils` / `pulseaudio-utils` / `libpulse` | Sound either way (works with PipeWire) |
| **spectacle** or **grim** | usually already there | The computer's screen on the drawing board, and saving the board |
| **GStreamer** with its PipeWire plugin and an H.264 encoder | `pipewire-gstreamer`, `gstreamer1-plugins-bad-free`, `gstreamer1-plugin-openh264` / `gstreamer1.0-tools`, `-pipewire`, `-plugins-bad`, `-plugins-ugly` / `gst-plugin-pipewire`, `gst-plugins-bad`, `gst-plugins-ugly` | The phone as a second monitor |
| **Rust** 1.97+ | installed with rustup if yours is older | Only when building from source |
</details>

<details>
<summary><b>scrcpy</b>: screen mirroring and the camera</summary>

Knit uses [scrcpy](https://github.com/Genymobile/scrcpy) by Genymobile to show and control the phone on the computer, and to show its camera in a window. Knit does not bundle it; `install.sh` installs it.

- **Fedora:** `sudo dnf copr enable zeno/scrcpy && sudo dnf install scrcpy`
- **Debian 12+, Ubuntu, Kali:** `sudo apt install scrcpy adb`
- **Arch, CachyOS:** `sudo pacman -S scrcpy android-tools`
- **NixOS:** included by the module.
- **No package for your distro?** `install.sh` downloads scrcpy's own Linux build from its [releases](https://github.com/Genymobile/scrcpy/releases), with a pinned checksum.

The phone side is in [Mirroring](#mirroring) below. More in scrcpy's [documentation](https://github.com/Genymobile/scrcpy#user-documentation).
</details>

<details>
<summary><b>No shared Wi-Fi?</b></summary>

`knit connect <address>` reaches a device directly, for example over a VPN. Or run a relay both can reach:

```sh
klink-relay --listen 0.0.0.0:1780 --key SECRET
klink --relay relay.example.org --relay-group "our phrase" --relay-key SECRET
```
</details>

<details>
<summary><b>Remove</b></summary>

Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/uninstall.sh | sh
```

Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/uninstall.ps1 | iex
```

Your pairings and settings stay on Windows; delete `%APPDATA%\klink` to forget them too.
</details>

### 2. Phone

Android 8 or later.

1. On the phone, download **Knit-x.y.z.apk** from the [latest release](https://github.com/l41n-pr0t0/Knit/releases/latest).
2. Open it. If Android asks, allow your browser or Files app to **install unknown apps**.
3. If Google Play Protect warns about an unknown developer, tap **More details › Install anyway**.
4. Open **Knit** and allow notifications.
5. Keep the phone on the same Wi-Fi as the computer. Your computer shows up in the list: tap it.
6. Accept on the computer (a notification, or the Knit window). Both show the same six-digit key.

If the computer asks first, the phone shows it, as a notification when Knit is not open: check that the key is the same, then **Accept**.

That's it. Each feature asks for its own permission the first time you use it (microphone for sound, and so on).

To check that the APK is ours, run `apksigner verify --print-certs` on it. The certificate's SHA-256 is:

```
275c0dfd4cbeb3d0c2e3ff639e8dcb17563e79ee179ae3a05757eca8e0a6eac1
```

<a id="mirroring"></a>

> [!IMPORTANT]
> **Mirroring and the camera need a one-time setup on the phone:**
> 1. Settings › About phone › Software information: tap **Build number** seven times to turn on Developer options.
> 2. Settings › Developer options: turn on **USB debugging**.
> 3. Plug the phone into the computer and accept **Allow USB debugging**.
> 4. In Knit, tap **Mirror**, or **Wi-Fi mirror** to keep going without the cable.

### 3. Use it

On the phone, tap your computer to open its page: every feature is a tile there, and its ⚙ holds the settings for that computer. On the computer, open **Knit** from the app menu or the tray. From a terminal:

```sh
knit devices       # paired and nearby devices
knit help          # every command
```

`knit` alone opens the window. In version 0.2.0, write `klink ctl` instead of `knit` (`klink ctl devices`); that keeps working in newer versions.

## Build from source

```sh
cd desktop/klink && cargo build --release    # computer: service and CLI
cd desktop/knit && cargo build --release     # computer: the window
phone/build.sh                               # phone
```

Want to help? See [CONTRIBUTING.md](CONTRIBUTING.md). Design decisions: [`docs/DECISIONS.md`](docs/DECISIONS.md). Security problems: [SECURITY.md](SECURITY.md). Privacy policy: [PRIVACY.md](PRIVACY.md).

## Credits

Parts of Knit's Rust core are ports of KDE Connect for Android and its desktop app (GPL): the network connection and discovery, encryption, pairing, Bluetooth and its multiplexing, sending files, the file server, browsing files, media control and volume, video links, Run command and remote input.

Thanks to their authors, among them Albert Vaca Cintora, Matthijs Tijink, Rob Emery, Saikrishna Arcot, Erik Duisters, Samoilenko Yuri, ShellWen Chen, Aleix Pol Gonzalez, Ahmed I. Khalil, Nicolas Fella, Vineet Garg and TPJ Schikhof.

App logo designed by Navya TS ([@NavyaTs22](https://github.com/NavyaTs22)).

## License

GPL-2.0-only or GPL-3.0-only. Knit is heavily inspired by [KDE Connect](https://kdeconnect.kde.org/) and speaks its protocol; it is not made or endorsed by KDE.
