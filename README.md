<p align="center">
  <img src="desktop/klink.svg" width="96" alt="KLINK logo">
</p>

<h1 align="center">KLINK</h1>

<p align="center">
  <b>Your phone and your computer, as one.</b><br>
  Files, clipboard, notifications, texts, calls, media, remote control, screen mirroring and a gamepad,<br>
  over Wi-Fi, USB or Bluetooth. Desktop app written in Rust.
</p>

<p align="center">
  <img alt="version" src="https://img.shields.io/badge/version-0.1.0-E0218A">
  <img alt="desktop" src="https://img.shields.io/badge/desktop-Linux-333">
  <img alt="phone" src="https://img.shields.io/badge/phone-Android-333">
  <img alt="license" src="https://img.shields.io/badge/license-GPL-333">
</p>

---

<p align="center">
<img src="docs/screenshots/device.jpg" width="200" alt="Device page: Send files, Remote input, Drawing tablet, Presentation, Run command, Wi-Fi mirror">
<img src="docs/screenshots/send.jpg" width="200" alt="Send: File, Folder, Media, Clipboard, a picked folder and the computer to send to">
<img src="docs/screenshots/remote-input.jpg" width="200" alt="Remote input: touchpad, mouse buttons, Keyboard and Type and send">
<img src="docs/screenshots/drawing.jpg" width="200" alt="Drawing tablet in Finger mode with fading pink ink">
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
| ⇄ | **Send files and folders** | Pick files, whole folders (subfolders kept), photos or the clipboard, then tap the computer. Works both ways. |
| ⧉ | **Clipboard** | Copy on one, paste on the other. |
| ◉ | **Notifications** | Phone notifications on the computer: reply, run their actions, dismiss. |
| ✉ | **Texts and calls** | Read and send SMS (pictures, group messages) from the computer. Calls pop up, and music pauses while you talk. |
| ♫ | **Media control** | Lyrics, cover art and controls for whatever plays on the computer, plus its volume. |
| ◐ | **Sound, either way** | Play the computer's sound on the phone, or the phone's sound on the computer. One tap. |
| ⌖ | **Remote input** | Touchpad, keyboard, *Type and send*, and a TV remote. |
| ✛ | **Game controller** | The phone becomes a standard Linux gamepad (sticks, triggers, ABXY, D-pad) for Steam, SDL and any game. |
| ▷ | **Presentation remote** | Next and previous slide, plus a laser pointer you aim by tilting the phone. |
| ✎ | **Drawing tablet** | Draw on the computer's screen with a finger or a stylus. |
| ❯ | **Run commands** | Your own commands, run from the phone. Lock and Unlock ask for your fingerprint, face or PIN. |
| ▣ | **Screen mirroring** | Show and control the phone on the computer, over USB or Wi-Fi. The phone's camera can also be used as a webcam over USB. |
| ▤ | **Browse files** | Open the phone's storage in your file manager, or the computer's folders from the phone. |
| ⌕ | **Find my phone** | Ring the phone, even on silent. Or ring the computer from the phone. |
| ▮ | **Battery and signal** | The phone's charge and network on the computer. |
| ⌁ | **Any connection** | Same Wi-Fi, a hotspot, Bluetooth, a cable, an address on another network, or your own relay. |
| ◈ | **Private** | Paired devices only, end-to-end TLS, no account and no cloud. |

## Install

### Computer

Fedora, Debian, Ubuntu or Arch, as your own user (not root):

```sh
curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/KDE-Connect-enhance/main/install.sh | sh
```

This installs the missing packages, builds KLINK, starts it as a user service (also at every login), opens ports 1714–1764 in the firewall, and adds the **KLINK** panel widget and app on Plasma 6. Run it again to update.

To remove it (add `-s -- --purge` after `sh` to also delete keys and paired devices):

```sh
curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/KDE-Connect-enhance/main/uninstall.sh | sh
```

### Phone

Install the KLINK APK from [Releases](https://github.com/l41n-pr0t0/KDE-Connect-enhance/releases) (Android 6 or later), open it, and pair with your computer. Accept the pairing on the computer, either in the widget or with `klink ctl accept <device>`.

### Upgrading from Rust-connect

Running the installer again moves your keys and paired devices over and removes the old `kdeconnect-rs` service. The phone app has a new package id, so install KLINK and pair once more. Then add the **KLINK** widget back to your panel.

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
android/build-apk.sh                        # phone: ../apk-build/klink.apk (fetches JDK and SDK)
```

Tests: `cd desktop/klink && cargo test`, plus the end-to-end scripts in `desktop/klink/e2e/`. Design decisions are in [`docs/DECISIONS.md`](docs/DECISIONS.md).

## Project layout

```
desktop/klink/    the computer app in Rust: service, `klink` command, relay
desktop/widget/   the Plasma panel widget
android/          the current phone app: patch, icons, build script
phone/            the new phone app, all our own code, on the shared Rust core (in progress)
protocol/         the packet codec shared by both apps
docs/             design decisions, notes, screenshots
install.sh        installer and updater (uninstall.sh removes it)
```

## License

GPL-2.0-only or GPL-3.0-only. KLINK is inspired by KDE Connect and speaks its protocol. The Android app is built on the GPL source of KDE Connect Android 1.37.6 (our changes are in `android/klink.patch`), and its authors are credited in the app's About screen.
