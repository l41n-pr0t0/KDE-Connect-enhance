# KDE Connect Enhanced: KDE Connect in Rust

An experiment: how far can [rust-anything](https://github.com/erkamyaman/rust-anything) take
[KDE Connect Android](https://invent.kde.org/network/kdeconnect-android) to Rust?

- `rust/` holds the Rust crates, the recordings (`cases.jsonl`) and the port's plan (`rust/MAP.md`).

## Status

| Unit | Recorded cases | Rust matches |
| --- | ---: | ---: |
| NetworkPacket + kotlinx JSON codec | 39,483 | 39,480 (3 lone-surrogate cases differ by design), gate passed |
| Identity, device name filter, pairing verification key | 6,867 | 6,866 (1 lone-surrogate case accepted), gate passed |
| Share: received file names, share packet rules | 1,848 | 1,809 (39 lone-surrogate cases accepted), gate passed |
| SFTP: packets, password check, storage paths | 2,469 | 2,469, gate passed |
| Notifications, telephony, connectivity report | 5,218 | 5,218, gate passed |

The networking client in `rust/kdeconnect-rs` (LAN discovery, TLS, pairing, ping, battery,
clipboard, sharing files, text and URLs) is ported by reading, since sockets and timers cannot be recorded (ADR-010). It pairs
with KDE Connect desktop 23.08 both ways and passes `e2e/desktop.sh`, and two copies pair with
each other over protocol 8.

## Try the client

```sh
cd rust/kdeconnect-rs && cargo build --release
./target/release/kdeconnect-rs --name "My Rust device"      # add --peer IP for a device off your subnet
```

Type commands on stdin: `devices`, `refresh`, `pair <device>`, `accept <device>`,
`reject <device>`, `unpair <device>`, `ping <device> [message]`, `clip <text>`,
`battery <charge> <0|1>`, `share <device> <path>`, `share-text <device> <text>`,
`share-url <device> <url>`, `quit`. Received files go to `--downloads` (default `~/Downloads`).
Add `--sftp-dir DIR` (repeatable) to let paired desktops browse those folders with "Browse device";
nothing outside them is served.
Phone features: `find <device>`, `notify <key> <app> | <title> | <text> [| <actions>] [| reply]`,
`notify-cancel <key>`, `receive-notifications on|off`, `call ringing|talking|idle <number> [name]`,
`signal <subscription> <type|off> [0-4] [carrier]`. `help` lists every command.

### Connecting without a shared Wi-Fi

Devices are found by broadcast on every interface (a phone's hotspot works from either side),
by mDNS, and at the address where a paired device was last seen. For a device on another
network, `connect <host[:port]>` or `--peer HOST[:PORT]` (an address or host name, through a
VPN or a forwarded port); connections from public addresses are taken only from paired devices
unless `--accept-remote all`. When neither side can reach the other, run a relay that both can
reach and give each device the same phrase; TLS still runs end to end through it:

```sh
./target/release/kdeconnect-relay --listen 0.0.0.0:1780 --key SECRET
./target/release/kdeconnect-rs --relay relay.example.org --relay-group "our phrase" --relay-key SECRET
```

Bluetooth works with no network at all: pair the phone with the computer in the system's
Bluetooth settings, turn on Bluetooth in the KDE Connect Android app's settings, and the client
connects to it (`refresh` looks again now; `--no-bluetooth` turns it off). It speaks the Android
app's and the desktop's own Bluetooth protocol (ADR-021). Several links to one device are kept,
and the best (LAN, then Bluetooth, then the relay) carries the packets.

`e2e/connectivity.sh` checks the relay, `connect`, remembered addresses and mDNS (ADR-019).

### Controlling a computer: run commands, touchpad and keyboard

What the Android app's **Run command** and **Remote input** do, from the client:
`commands <device>` lists the commands the desktop offers (they also arrive when it connects),
`run <device> <key or name>` runs one, `run-setup` and `run-stop` open its settings or stop what
runs. `mouse <device> move <dx> <dy>|scroll <dx> <dy>|click|double-click|middle-click|right-click|hold|release`
drives its pointer, `type <device> <text>` types, `key <device> ctrl+shift+t` (or `enter`,
`esc`, `f5`, `left`...) presses keys, and `tv <device> left|right|up|down|select|home|back|close`
is the TV remote. The desktop's **Remote keyboard** types here too, and every key is echoed back.

### Presenting and drawing from your phone

Pair your phone with the client running on the computer you present from, then use the
Android app's **Presentation remote** and **Drawing tablet**: slide keys go to the focused app,
the gyroscope moves a red laser pointer over everything, and what you draw on the phone (with a
stylus, or a finger while holding the draw button) appears on screen. The overlay never takes
focus and lets clicks through. Keys need one of:

- uinput, for any session including Wayland: `sudo modprobe uinput` and a udev rule such as
  `KERNEL=="uinput", GROUP="input", MODE="0660"`, with your user in the `input` group;
- `wtype` on wlroots compositors (sway, Hyprland, river);
- X11 (XTEST), which needs nothing.

`--input auto|uinput|wtype|x11|none` picks one (default `auto`). The overlay needs X11 or
XWayland. `overlay-save <file.png>` saves what it shows. From another client:
`present <device> next|previous|start|stop|zoom-in|zoom-out`, `pointer <device> <dx> <dy>`,
`draw-start <device> <w> <h>`, `draw-pen|draw-erase|draw-hover <device> <x> <y>`, `draw-end`. A device can be named by a unique prefix of its id. Events
(`connected`, `pair-request … key=…`, `paired`, `ping`, `clipboard`, `battery`, …) come out on
stdout, one per line.

### Mirroring and controlling your phone over USB

Plug a paired phone into the computer with a cable and its screen opens in a window you can
use with the mouse and keyboard (scrcpy). The phone does not need to be on the same Wi-Fi.
Install `adb` and `scrcpy` (for example `sudo apt install adb scrcpy`), turn on **USB
debugging** in the phone's Developer options, and accept the "Allow USB debugging?" prompt the
first time. The client watches for phones and matches each one to its paired device by Wi-Fi
address, then by name; a match by address is remembered for the next time. Unplugging closes
the window, and a window you close stays closed until the phone is plugged in again.

`--mirror auto|manual|off` (default `auto`: mirror as soon as it is plugged in; `manual`:
only report it), `--adb PATH`, `--scrcpy PATH`, `--scrcpy-arg ARG` (repeatable; replaces the
default `--stay-awake`, for example `--scrcpy-arg --max-size=1280`). Commands: `usb` lists USB
phones, `mirror [device|name|serial] [scrcpy args]` opens a window, `mirror-stop`,
`usb-link <serial> <device>` says which paired device an unmatched phone is, and
`usb-input <device> key home|back|app_switch|power|... | text <text> | tap <x> <y> | swipe <x1> <y1> <x2> <y2> [ms]`
drives the phone without a window. `e2e/mirror.sh` tests it with stand-ins for adb and scrcpy.

## Reproduce

The recordings in each crate's `cases.jsonl` are replayed against the Rust port; the original
Kotlin sources are not kept in this repository.

```sh
cargo install --git https://github.com/erkamyaman/rust-anything   # 6.2 or later; needs a JDK 21
rust-anything build rust/api-rs && rust-anything diff rust/api-rs
```

Licensed like KDE Connect: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL.
