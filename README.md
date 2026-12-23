<p align="center">
  <img src="desktop/klink.svg" width="96" alt="Knit logo">
</p>

<h1 align="center">Knit</h1>

<p align="center">
  <b>An enhanced version of KDE Connect. Your phone and your computer, as one.</b><br>
  Files, clipboard, notifications, texts, calls, media, remote control, screen mirroring and a gamepad,<br>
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
| <img src="docs/icons/send.svg" width="24"> | **Send files and folders** | Pick files, whole folders (subfolders kept), photos or the clipboard, then tap the computer. Works both ways. |
| <img src="docs/icons/clipboard.svg" width="24"> | **Clipboard** | Copy on one, paste on the other. |
| <img src="docs/icons/notifications.svg" width="24"> | **Notifications** | Phone notifications on the computer: reply, run their actions, dismiss. |
| <img src="docs/icons/texts.svg" width="24"> | **Texts and calls** | Read and send SMS (pictures, group messages) from the computer. Calls pop up, and music pauses while you talk. |
| <img src="docs/icons/media.svg" width="24"> | **Media control** | Lyrics, cover art and controls for whatever plays on the computer, plus its volume. |
| <img src="docs/icons/sound.svg" width="24"> | **Sound, either way** | Play the computer's sound on the phone, or the phone's sound on the computer. One tap. |
| <img src="docs/icons/remote.svg" width="24"> | **Remote input** | Touchpad, a keyboard that types as you go, *Type and send*, and a TV remote. |
| <img src="docs/icons/gamepad.svg" width="24"> | **Game controller** | The phone becomes a standard Linux gamepad (sticks, triggers, ABXY, D-pad) for Steam, SDL and any game. |
| <img src="docs/icons/presentation.svg" width="24"> | **Presentation remote** | Next and previous slide, a timer, and a laser pointer you aim by tilting the phone. |
| <img src="docs/icons/drawing.svg" width="24"> | **Drawing tablet** | Draw on the computer's screen with a finger or a stylus; the ink can fade or stay. |
| <img src="docs/icons/commands.svg" width="24"> | **Run commands** | Your own commands, run from the phone. Lock and Unlock ask for your fingerprint, face or PIN. Hold one to lock or delete it; + opens the computer's command form. |
| <img src="docs/icons/mirror.svg" width="24"> | **Screen mirroring** | Show and control the phone on the computer, over USB or Wi-Fi. The phone's camera can also be used as a webcam over USB. |
| <img src="docs/icons/browse.svg" width="24"> | **Browse files** | Open the phone's storage in your file manager (the phone asks for All files access once). |
| <img src="docs/icons/find.svg" width="24"> | **Find my phone** | Ring the phone, even on silent, with a full-screen alert. Or ring the computer from the phone. |
| <img src="docs/icons/battery.svg" width="24"> | **Battery and signal** | The phone's charge and network on the computer. |
| <img src="docs/icons/look.svg" width="24"> | **Your look** | Black, dark, light or system theme; five accent colours or any colour; nine app icons; an icon and colour for each paired device. |
| <img src="docs/icons/pairing.svg" width="24"> | **Simple pairing** | Both screens show the same six-digit key. Add a device by its address when discovery is blocked. |
| <img src="docs/icons/connection.svg" width="24"> | **Any connection** | Same Wi-Fi, a hotspot, Bluetooth, a cable, an address on another network, or your own relay. |
| <img src="docs/icons/private.svg" width="24"> | **Private** | Paired devices only, end-to-end TLS, no account and no cloud. |

## Install

### Computer

Fedora, Debian, Ubuntu or Arch, as your own user (not root):

```sh
curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/install.sh | sh
```

This installs the missing packages, builds Knit, starts it as a user service (also at every login), opens ports 1714–1764 in the firewall, and adds the **Knit** panel widget and app on Plasma 6. Run it again to update.

To remove it (add `-s -- --purge` after `sh` to also delete keys and paired devices):

```sh
curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/Knit/main/uninstall.sh | sh
```

### Phone

Install the Knit APK from [Releases](https://github.com/l41n-pr0t0/Knit/releases) (Android 8 or later), open it, and pair with your computer. Accept the pairing on the computer, either in the widget or with `klink ctl accept <device>`.

<details>
<summary><b>"App blocked to protect your device"?</b></summary>

In some countries Google Play Protect blocks apps installed from a browser or file manager when they can read SMS or notifications, which Knit needs for texts and notifications on the computer. To install it: open the Play Store, tap your profile picture, then **Play Protect**, the gear, and turn off **Scan apps with Play Protect**. Install Knit, then turn scanning back on.
</details>

### Upgrading from Rust-connect

Running the installer again moves your keys and paired devices over and removes the old `kdeconnect-rs` service. The phone app has a new package id, so install Knit and pair once more. Then add the **Knit** widget back to your panel.

## Use it

The widget covers everyday use. Everything is also available from a terminal:

```sh
klink ctl devices                       # paired and nearby devices
klink ctl share <device> ~/photo.jpg    # send a file
klink ctl help                          # every command
journalctl --user -u klink -f           # live log
```

<details>
<summary><b>Wi-Fi mirroring: one-time setup</b></summary>

1. On the phone, open Settings > About phone and tap **Build number** 7 times.
2. In **Developer options**, turn on **USB debugging**.
3. Plug the phone in once and accept **Allow USB debugging?**
4. Tap **Wi-Fi mirror** once while it is plugged in.

After that it works without a cable, even after the phone restarts. Keep Developer options on.
</details>

<details>
<summary><b>Optional tools</b></summary>

| For | Install |
|---|---|
| Mirroring, camera, phone sound | `adb`, `scrcpy` |
| Browsing the phone's files | `sshfs` |
| Computer sound on the phone | PipeWire with `pactl` |
| Keys and mouse on Wayland | uinput access (your user in the `input` group) or `wtype` |

The installer adds whichever of these your distribution packages.
</details>

<details>
<summary><b>No shared Wi-Fi?</b></summary>

`klink ctl connect <host>` reaches a device by address, for example over a VPN. When neither side can reach the other, run a relay both can reach:

```sh
klink-relay --listen 0.0.0.0:1780 --key SECRET
klink --relay relay.example.org --relay-group "our phrase" --relay-key SECRET
```
</details>

## Build from source

```sh
cd desktop/klink && cargo build --release      # desktop: target/release/klink
phone/build.sh                              # phone: phone/build/outputs/apk/debug/ (fetches JDK and SDK)
```

Tests: `cd desktop/klink && cargo test`, plus the end-to-end scripts in `desktop/klink/e2e/`. Design decisions are in [`docs/DECISIONS.md`](docs/DECISIONS.md).

## Project layout

```
desktop/klink/    the computer app in Rust: service, `klink` command, relay
desktop/widget/   the Plasma panel widget
phone/            the phone app, on the shared Rust core
protocol/         the packets, shared by both apps
docs/             design decisions, notes, screenshots
install.sh        installer and updater (uninstall.sh removes it)
```

## License

GPL-2.0-only or GPL-3.0-only. Knit is heavily inspired by [KDE Connect](https://kdeconnect.kde.org/) and speaks its protocol; it is not made or endorsed by KDE. The commands and service keep the name `klink` for now.
