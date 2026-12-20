# KDE Connect Enhanced: KDE Connect in Rust

An experiment: how far can [rust-anything](https://github.com/erkamyaman/rust-anything) take
[KDE Connect Android](https://invent.kde.org/network/kdeconnect-android) to Rust?

- `rust/` holds the Rust crates, the recordings (`cases.jsonl`) and the port's plan (`rust/MAP.md`).

## Install

On Fedora, Debian, Ubuntu or Arch, as your own user (not root):

```sh
curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/KDE-Connect-enhance/main/install.sh | sh
```

It installs what is missing with your package manager (git, a C compiler, pkg-config; and when
packaged: adb, scrcpy, sshfs, wl-clipboard, xclip, notify-send, paplay, wtype; asking for sudo
only then), Rust with rustup if `cargo` is missing or too old, builds the client from
`~/.local/share/kdeconnect-rs/src`, puts `kdeconnect-rs` and `kdeconnect-relay` in
`~/.local/bin`, starts the systemd user service `kdeconnect-rs` (and at every login), and opens
UDP and TCP 1714-1764 in firewalld or an active ufw. Run it again to update. Stop a desktop
KDE Connect (`kdeconnectd`) first: both use the same ports.

The service listens for commands on `$XDG_RUNTIME_DIR/kdeconnect-rs.sock`:

```sh
kdeconnect-rs ctl devices                 # any command from the list below; prints the reply
kdeconnect-rs ctl pair <device>
journalctl --user -u kdeconnect-rs -f     # every event the client prints
systemctl --user restart kdeconnect-rs    # options: systemctl --user edit kdeconnect-rs
```

`ctl` prints what comes back until it has been quiet for 0.7 s (`ctl --control PATH ...` for
another socket); any program can instead keep a connection to the socket open, write commands
one per line and read events as they come. To remove it (`-s -- --purge` also deletes the
keys, paired devices and the source):

```sh
curl -fsSL https://raw.githubusercontent.com/l41n-pr0t0/KDE-Connect-enhance/main/uninstall.sh | sh
```

To install from another clone or branch: `KDECONNECT_RS_REPO=/path/or/url KDECONNECT_RS_BRANCH=name sh install.sh`.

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

### Every feature, and how it was checked

| Feature | Command or option | Checked by |
| --- | --- | --- |
| Discovery, TLS, pairing both ways | `devices`, `pair`, `accept`, `unpair` | `e2e/desktop.sh` vs desktop 23.08 |
| Ping, clipboard both ways, battery | `ping`, `clip`, `battery` | `e2e/desktop.sh` |
| Share files, text and URLs both ways | `share`, `share-text`, `share-url`, `--downloads` | `e2e/desktop.sh` |
| Offline transfer queue: shares to an away device wait and go out in order when it is back | `queue`, `queue-clear` | `e2e/runqueue.sh` |
| Offer this computer's commands to the phone ("Run command") | `command-add`, `command-remove`, `command-list` | `e2e/runqueue.sh` |
| Browse this computer's folders from the desktop (SFTP) | `--sftp-dir` | `e2e/desktop.sh` (sshfs mount) |
| Browse the phone's files from this computer (sshfs mount) | `browse`, `unmount` | `e2e/browse.sh` (two copies, real sshfs mount) |
| Find my phone, both ways; this computer rings with a real sound and a notification | `find`, `found` | `e2e/desktop.sh`, `e2e/runqueue.sh` |
| Notifications: send, reply, actions, dismiss; receive the other device's (on by default) | `notify`, `notify-cancel`, `receive-notifications` | `e2e/desktop.sh`, `e2e/runqueue.sh` |
| Calls and network signal | `call`, `block-number`, `signal` | `e2e/desktop.sh` |
| Run commands, touchpad, keyboard, TV remote; the desktop's remote keyboard here | `commands`, `run`, `mouse`, `type`, `key`, `tv` | `e2e/remote.sh` |
| SMS and contacts | `sms-*`, `contact-add`, `--contacts` | `e2e/messages.sh` |
| Texting and calls from the computer with a paired phone: conversations, history, send to a number, contact or group, pictures both ways, contact sync and search, call notifications, mute, music paused during calls | `sms-conversations`, `sms-thread`, `sms-send`, `sms-reply`, `sms-attachment`, `contacts`, `mute` | `e2e/sms-desktop.sh` (two copies) |
| Media control both ways, album art, system volume, "continue watching" links | `mpris`, `media-players`, `volume` | `e2e/media.sh` |
| Presentation remote with laser pointer, drawing tablet (built from scratch) | `--input`, `present`, `pointer`, `draw-*`, `overlay-save` | `e2e/presenter.sh` (X11, with and without a compositor); Wayland by hand on sway |
| Mirror and control the phone over USB (scrcpy) | `--mirror`, `mirror`, `usb-*` | `e2e/mirror.sh` (stand-in adb and scrcpy) |
| Start mirroring, the camera or the sound from Rust-connect: buttons shown only while plugged in | `kdeconnect.rustconnect.usb(.request)` | unit tests; emulator with stand-in adb and scrcpy |
| Desktop panel: Plasma widget and app (tray), tiles for the phone | `desktop/`, installed by `install.sh` | by hand on Plasma 6.8 |
| No shared Wi-Fi: hotspot, connect by address, mDNS, remembered addresses, relay | `connect`, `--peer`, `--relay*` | `e2e/connectivity.sh` |
| Bluetooth | on by default, `--no-bluetooth` | unit tests and two copies over one stream; no radio in the test machine |

Not ported: the Android UI itself, and the phone's own SMS database and address book (a local
store and a vCard folder stand in). The last full run of every script above passed on 2026-12-18.

## Try the client

```sh
cd rust/kdeconnect-rs && cargo build --release
./target/release/kdeconnect-rs --name "My Rust device"      # add --peer IP for a device off your subnet
```

Type commands on stdin: `devices`, `refresh`, `pair <device>`, `accept <device>`,
`reject <device>`, `unpair <device>`, `ping <device> [message]`, `clip <text>`,
`battery <charge> <0|1>`, `share <device> <path>`, `share-text <device> <text>`,
`share-url <device> <url>`, `quit`. `--control PATH` also takes commands on a unix socket
(see Install). Received files go to `--downloads` (default `~/Downloads`).
Add `--sftp-dir DIR` (repeatable) to let paired desktops browse those folders with "Browse device";
nothing outside them is served.
The other way, `browse <device>` mounts a paired phone's storage with sshfs (as the desktop's
"Browse device" does) in `$XDG_RUNTIME_DIR/kdeconnect-rs/<device name>`, so any file manager
(Dolphin, Nautilus) or shell can open it; `browse-mounted` and `browse-folder` events give the
mount and the phone's storage folders. `unmount <device>` undoes it, as do a disconnect, an
unpair and `quit`. Needs `sshfs`, and on the phone the KDE Connect app's file access permission.
Phone features: `find <device>`, `notify <key> <app> | <title> | <text> [| <actions>] [| reply]`,
`notify-cancel <key>`, `receive-notifications on|off`, `call ringing|talking|idle <number> [name]`,
`signal <subscription> <type|off> [0-4] [carrier]`. `help` lists every command.

A share to a paired device that is away is queued in the config folder (`queue.json`; files by
path, not copied) and sent, in order, when the device connects; `queue` lists it and
`queue-clear [device]` empties it. `command-add <name> | <shell command>` offers a command to
paired devices (the phone's "Run command"); it runs with `sh -c` here, and the list is kept in
`runcommand.json` in the desktop's format (`command-remove <name|key>`, `command-list`).
"Ring this computer" from the phone loops a freedesktop ring tone for up to 30 s and shows a
notification; `found` stops it.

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
the gyroscope moves a red laser pointer over everything (hold the round button and tilt the
phone), and what you draw on the phone appears on screen. In **Finger** mode one finger draws
and two fingers move the pointer; in **Pen** mode only a stylus draws (the app switches to it
the first time it sees one). On the phone the ink fades after a second, so the pad stays clean
while the computer keeps the drawing; **Ink** changes that to Stays or Hidden. The overlay never takes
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

`--mirror auto|manual|off` (default `manual`; `auto`: mirror as soon as it is plugged in; `manual`:
only report it), `--adb PATH`, `--scrcpy PATH`, `--scrcpy-arg ARG` (repeatable; replaces the
default `--stay-awake`, for example `--scrcpy-arg --max-size=1280`). Commands: `usb` lists USB
phones, `mirror [device|name|serial] [scrcpy args]` opens a window, `mirror-stop`,
`usb-link <serial> <device>` says which paired device an unmatched phone is, and
`usb-input <device> key home|back|app_switch|power|... | text <text> | tap <x> <y> | swipe <x1> <y1> <x2> <y2> [ms]`
drives the phone without a window. `e2e/mirror.sh` tests it with stand-ins for adb and scrcpy.

Without the cable: `mirror-wifi [device]` turns on adb over Wi-Fi through the cable when the
phone is plugged in, then connects to it at its KDE Connect address and mirrors it; adb keeps
listening until the phone restarts, so afterwards `mirror-wifi` works with no cable at all.
`mirror-audio [device]` plays the phone's sound on this computer without a window (Android 11+;
an ordinary `mirror` window carries sound too). `phone-set <device> wifi|bluetooth|data|dnd|location on|off`
switches the phone's settings. Any scrcpy option passes through `mirror`, for example
`mirror <device> --new-display=1920x1080 --start-app=org.mozilla.firefox` opens one phone app
in its own desktop-sized window.

### Sound on the phone or the computer, and sync play

The device page on the phone has **Sound** (the phone's sound plays here: scrcpy, over the cable,
or over Wi-Fi without it) and **Sound on phone** (this computer's sound plays on the phone). Each
stops the other, so the sound never loops. Sound on phone needs PipeWire (with pipewire-pulse,
`pactl` and `parec`): a "Phone" output becomes the default, its sound goes to the phone as raw PCM
over the paired TLS connection, and stopping puts every stream back where it was. It also comes
back by itself if the phone app closes or the link drops. Commands: `sound-phone <device>`,
`sound-stop`. The delay is about 130 ms to a Galaxy S24's speaker (ADR-038).

**Sync play** plays one song or video on both at once: `sync-play <device> <link|file>`, or
**Sync play** on the phone with a link. mpv plays here and keeps time (install `mpv` and `yt-dlp`).
The phone gets the link's media address from yt-dlp, or the file itself over the paired
connection (no HTTP port). Play, pause and seek on either side act on both. The phone stays
within about one video frame (ADR-039). `sync-stop` closes it.

### Media players and volume

`mpris <device> players` lists the other device's players; `mpris <device> play|pause|play-pause|next|previous|stop|status|art [player]`,
`seek <+ms|-ms>`, `position <ms>`, `volume <0-100>`, `loop None|Track|Playlist` and
`shuffle on|off` control them, and their state comes out as `mpris …` events (album art lands in
the cache). This computer's own MPRIS players (any app on the session bus) are shared the other
way: `media-players` lists them. When a video playing in the other device's browser is paused,
an `mpris-continue-watching` event gives its link at the paused time, to carry on here.
`volume <device> list|set <value> [sink]|mute|unmute|default <sink>` drives the other device's
sound outputs. The other way round, the phone's **Multimedia control → Devices** tab lists this
computer's outputs (through `pactl`) and sets their volume, mute and default.

### SMS and contacts

A computer has no SMS database, so the client keeps one in `messages.json` in its config
folder. The desktop's SMS app lists the conversations, loads a thread, downloads attachments,
replies and starts new conversations; what it sends is stored as sent. `sms-receive <number> <text> [| <file>,...]`
adds an incoming message, `sms-list` and `sms-read <thread>` show them. Contacts are the vCard
files in `--contacts DIR` (or `contacts-dir DIR`); `contact-add <name> | <number>` adds one.
Without a folder nothing is shared, as on Android until you agree.

### Texting and calls from your computer

With a paired Android phone (SMS, Contacts and Telephony enabled in its KDE Connect app), the
computer side works like the desktop's SMS app (ADR-024). Conversations and contacts are fetched
as soon as the phone connects and kept in the config folder, so listing and reading also work
while the phone is away.

```text
sms-conversations <device>                       latest message of each conversation
sms-thread <device> <thread> [older]             newest 20 messages; "older" pages back
sms-send <device> <number|contact name>[,...] | <text> [| <file>,...]   new or group message, pictures
sms-reply <device> <thread> <text> [| <file>,...]
sms-attachment <device> <part id>                download a picture into sms-cache/<device>/attachments
contacts <device> [name or number]               search the synced address book
mute <device>                                    silence the ringing phone
```

New messages print as `sms-message` lines as they arrive. A contact name that matches more than
one number is refused, with the candidates listed. Incoming and missed calls print a `telephony`
line and show a notification through `notify-send`, and playing media players are paused while
the phone rings or you talk and resumed after the call.

## Android app

`android/build-apk.sh` builds **Rust-connect** (`io.github.l41n_pr0t0.rustconnect`): the KDE
Connect Android app at v1.37.6 with its own name and icons (`android/branding`, ADR-029; nine
launcher icons, K · Barbie Pink by default, chosen in Settings > App icon) and
`rust/api-rs` linked through JNI, so every packet the phone sends or receives is encoded and
decoded by the Rust codec (ADR-027). It is a separate app and can sit beside KDE Connect.

```sh
android/build-apk.sh            # fetches a JDK 21 and the Android SDK into your home if missing
adb install ../apk-build/rust-connect.apk
adb logcat -s KDE/RustCodec     # "Rust packet codec loaded: true"
```

<p>
<img src="docs/screenshots/device.jpg" width="200" alt="Device page: Send files, Remote input, Drawing tablet, Presentation, Run command, Wi-Fi mirror">
<img src="docs/screenshots/drawing.jpg" width="200" alt="Drawing tablet in Finger mode with fading pink ink">
<img src="docs/screenshots/presentation.jpg" width="200" alt="Presentation remote: timer, big Next, Previous and the pointer button">
<img src="docs/screenshots/remote-input.jpg" width="200" alt="Remote input: touchpad, mouse buttons, Keyboard and Type and send">
</p>
<p>
<img src="docs/screenshots/drawing-landscape.jpg" width="410" alt="Drawing tablet in landscape with the Ink options beside the pad">
<img src="docs/screenshots/presentation-landscape.jpg" width="410" alt="Presentation remote in landscape: Next on the right half">
</p>
<p>
<img src="docs/screenshots/send.jpg" width="200" alt="Send: File, Folder, Media, Clipboard, a picked folder and the computer to send to">
<img src="docs/screenshots/run-command.jpg" width="200" alt="Run command: Ping, Lock, Unlock and Add">
<img src="docs/screenshots/type-and-send.jpg" width="200" alt="Type and send: text, Press Enter after sending, Send to computer">
<img src="docs/screenshots/find-my-phone.jpg" width="200" alt="Find my phone: a ringing bell and Found it">
</p>

Every screen also works in landscape and on tablets: the device page puts its small buttons in four columns, the
drawing tablet's bar becomes a rail with its options beside the pad, and the presentation
remote puts Next on the right half.

### Mirror over Wi-Fi: the one-time setup

The **Wi-Fi mirror** button shows the phone's screen on the computer with no cable. It needs a
cable only for the first setup:

1. Turn on **Developer options** on the phone (Settings > About phone, tap **Build number**
   7 times).
2. Turn on **USB debugging** in Developer options.
3. Plug the phone into the computer once and accept the **Allow USB debugging?** prompt.
4. Tap **Wi-Fi mirror** once while it is plugged in. That gives Rust-connect permission to
   switch on Wireless debugging by itself from then on.

After that no cable is needed and you don't touch any settings, even after the phone restarts.
Leave USB debugging switched on, though: Wireless debugging lives under Developer options, so
turning Developer options off breaks the Wi-Fi mirror until you set it up again. (The app could
switch USB debugging back on by itself with the permission it now has; it deliberately does
not, because quietly re-enabling debugging you turned off would be a security surprise.)
Leaving both USB debugging and Developer options on is the tested setup.

Skipping Developer options completely would need Android's own screen sharing
(MediaProjection), which is planned: it needs no debugging, but you could only watch the phone,
not control it.

### Where things are

- **Send files** works like LocalSend: pick a file, a folder, photos and videos or the
  clipboard, then tap the computer. A folder keeps its subfolders on a Rust-connect desktop;
  KDE Connect's own desktop receives its files side by side.
- **Received files** go to Downloads; the gear on the device page > **Share and receive** chooses
  another folder.
- **Run command**: the commands come from the computer; **All** opens the full list, and
  Lock and Unlock ask for your fingerprint, face or PIN.
- **Ring computer** makes the computer ring; **Find my phone** on the computer rings the phone,
  even on silent.
- **N more features need a permission** at the bottom of the device page lists what is off and
  asks for each permission in turn.
- Sharing a file from any app's share sheet to Rust-connect needs no storage permission: Android
  hands over only that file.

The app's source is fetched outside the repository; `android/kdeconnect-rs.patch` holds our
changes. Needs rustup's `aarch64-linux-android` target and `cargo-ndk`.

## Testing

```sh
cd rust/kdeconnect-rs && cargo test && cargo build --release --examples
e2e/presenter.sh; e2e/mirror.sh; e2e/connectivity.sh; e2e/browse.sh; e2e/sms-desktop.sh   # need no desktop
e2e/desktop.sh <LAN IP>; e2e/remote.sh <LAN IP>; e2e/messages.sh <LAN IP>; e2e/media.sh <LAN IP>
```

The last four run against a real KDE Connect desktop (`kdeconnectd`) on the same machine; each
script's header lists what it needs (Xvfb, PulseAudio sinks, a fresh `kdeconnectd` for media).

## Reproduce

The recordings in each crate's `cases.jsonl` are replayed against the Rust port; the original
Kotlin sources are not kept in this repository.

```sh
cargo install --git https://github.com/erkamyaman/rust-anything   # 6.2 or later; needs a JDK 21
rust-anything build rust/api-rs && rust-anything diff rust/api-rs
```

Licensed like KDE Connect: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL.
