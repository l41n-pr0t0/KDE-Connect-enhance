<p align="center">
  <img src="desktop/klink.svg" width="96" alt="Knit logo">
</p>

<h1 align="center">Knit</h1>

<p align="center">
  <b>An enhanced version of KDE Connect. Your phone and your computer, as one.</b><br>
  Files, clipboard, calls, media, remote control, screen mirroring and a gamepad,<br>
  over Wi-Fi, USB or Bluetooth. Desktop app written in Rust.
</p>

<p align="center">
  <img alt="version" src="https://img.shields.io/badge/version-0.1.0-E0218A">
  <img alt="desktop" src="https://img.shields.io/badge/desktop-Linux-333">
  <img alt="phone" src="https://img.shields.io/badge/phone-Android-333">
  <img alt="license" src="https://img.shields.io/badge/license-GPL-333">
</p>

Knit is heavily inspired by [KDE Connect](https://kdeconnect.kde.org/) and speaks its protocol. It keeps what KDE Connect does and adds a redesigned phone app, a game controller, a drawing tablet, a presentation remote with a laser pointer, sound either way, screen mirroring and more.

---

<p align="center">
<img src="docs/screenshots/device.jpg" width="200" alt="Device page: Send files, Remote input, Drawing tablet, Presentation, Run command, Wi-Fi mirror">
<img src="docs/screenshots/send.jpg" width="200" alt="Send: File, Folder, Media, Clipboard, a picked folder and the computer to send to">
<img src="docs/screenshots/remote-input.jpg" width="200" alt="Remote input: touchpad, mouse buttons, Keyboard and Type and send">
<img src="docs/screenshots/settings.jpg" width="200" alt="Settings: theme, app icon, accent colour, name">
</p>
<p align="center">
<img src="docs/screenshots/presentation.jpg" width="200" alt="Presentation remote: timer, big Next, Previous and the pointer button">
<img src="docs/screenshots/run-command.jpg" width="200" alt="Run command: Ping, Lock, Unlock and Add">
<img src="docs/screenshots/type-and-send.jpg" width="200" alt="Type and send: text, Press Enter after sending, Send to computer">
<img src="docs/screenshots/find-my-phone.jpg" width="200" alt="Find my phone: a ringing bell and Found it">
</p>
<p align="center">
<img src="docs/screenshots/drawing-landscape.jpg" width="410" alt="Drawing tablet in landscape with the Ink options beside the pad">
<img src="docs/screenshots/presentation-landscape.jpg" width="410" alt="Presentation remote in landscape: Next on the right half">
</p>

## Features

| | Feature | What it does |
|---|---|---|
| <img src="docs/icons/send.svg" width="24"> | **Send files and folders** | Files, whole folders, photos or the clipboard, both ways. |
| <img src="docs/icons/clipboard.svg" width="24"> | **Clipboard** | Copy on one, paste on the other. |
| <img src="docs/icons/texts.svg" width="24"> | **Calls** | Calls pop up on the computer, and music pauses while you talk. |
| <img src="docs/icons/media.svg" width="24"> | **Media control** | Lyrics, cover art, controls and volume for what plays on the computer. |
| <img src="docs/icons/sound.svg" width="24"> | **Sound, either way** | The computer's sound on the phone, or the phone's on the computer. |
| <img src="docs/icons/remote.svg" width="24"> | **Remote input** | Touchpad, live keyboard, *Type and send* and a TV remote. |
| <img src="docs/icons/gamepad.svg" width="24"> | **Game controller** | The phone becomes a Linux gamepad for Steam and any game. |
| <img src="docs/icons/presentation.svg" width="24"> | **Presentation remote** | Next, previous, a timer and a tilt-to-aim laser pointer. |
| <img src="docs/icons/drawing.svg" width="24"> | **Drawing tablet** | Draw on the computer's screen with a finger or stylus. |
| <img src="docs/icons/commands.svg" width="24"> | **Run commands** | Your own commands from the phone; Lock and Unlock ask for your fingerprint. |
| <img src="docs/icons/mirror.svg" width="24"> | **Screen mirroring** | Show and control the phone on the computer, over USB or Wi-Fi. |
| <img src="docs/icons/browse.svg" width="24"> | **Browse files** | The phone's storage in your file manager. |
| <img src="docs/icons/find.svg" width="24"> | **Find my phone** | Ring the phone even on silent, or ring the computer from the phone. |
| <img src="docs/icons/battery.svg" width="24"> | **Battery and signal** | The phone's charge and network on the computer. |
| <img src="docs/icons/look.svg" width="24"> | **Your look** | Themes, accent colours, app icons, and an icon per device. |
| <img src="docs/icons/connection.svg" width="24"> | **Any connection** | Wi-Fi, hotspot, Bluetooth, cable, or a relay. Paired devices only, encrypted, no account. |

### Coming next

- **Texts (SMS)** and **phone notifications** on the computer. They work, but Google Play Protect blocks apps with them when installed from GitHub, so they wait for an app-store release.
- Folder sync, image clipboard and clipboard history.
- The phone as a second monitor, and QR-code pairing.

## Install

**Computer** (Fedora, Debian, Ubuntu or Arch; any desktop: GNOME, KDE Plasma, Hyprland, Sway, XFCE...), as your own user:

```sh
curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/install.sh | sh
```

Run it again to update. To remove: `curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/uninstall.sh | sh`

**NixOS:** add the flake to your system flake and turn it on:

```nix
inputs.knit.url = "github:l41n-pr0t0/Knit";
# in your nixosSystem modules:
knit.nixosModules.default
{ programs.knit.enable = true; }
```

Elsewhere with Nix: `nix run github:l41n-pr0t0/Knit#knit` (start the service with `nix run github:l41n-pr0t0/Knit#klink`).

**Phone** (Android 8 or later): download the APK from [Releases](https://github.com/l41n-pr0t0/Knit/releases) and open it. If Android warns about an unknown app, choose to install anyway.

**Pair:** open Knit on the phone, tap your computer, and accept on the computer. Both show the same six-digit key.

## Use it

Open **Knit** from your app menu for presentation, mirroring, camera and the drawing tablet. On Plasma there is also a panel widget. From a terminal:

```sh
klink ctl devices       # paired and nearby devices
klink ctl help          # every command
```

<details>
<summary><b>Wi-Fi mirroring setup</b></summary>

Turn on **USB debugging** in Developer options, plug the phone in once, accept the prompt, and tap **Wi-Fi mirror**. After that it works without a cable.
</details>

<details>
<summary><b>No shared Wi-Fi?</b></summary>

`klink ctl connect <address>` reaches a device directly, for example over a VPN. Or run a relay both can reach:

```sh
klink-relay --listen 0.0.0.0:1780 --key SECRET
klink --relay relay.example.org --relay-group "our phrase" --relay-key SECRET
```
</details>

## Build from source

```sh
cd desktop/klink && cargo build --release    # computer: service and CLI
cd desktop/knit && cargo build --release     # computer: the window
phone/build.sh                               # phone
```

Design decisions: [`docs/DECISIONS.md`](docs/DECISIONS.md).

## License

GPL-2.0-only or GPL-3.0-only. Knit is heavily inspired by [KDE Connect](https://kdeconnect.kde.org/) and speaks its protocol; it is not made or endorsed by KDE.
