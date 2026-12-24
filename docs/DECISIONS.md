# Decisions

ADRs for the KDE Connect Android to Rust port. Numbered in order, never renumbered.

## ADR-001: Shape is a Rust protocol core plus a Rust CLI client
Status: accepted (2026-12-18)
Context: `rust-anything analyze --whole-app --lang kotlin` on kdeconnect-android (211 Kotlin files,
25.9k lines) blocks 17 of 19 units on the Android framework (activities, services, intents,
Compose). Those have no Rust equivalent; replacing them is an application rewrite, not a port.
The protocol layer is plain logic and is what the desktop app also speaks.
Decision: port the protocol core (packets, identity, pairing, TLS, LAN discovery, plugin packet
logic) to Rust crates, and add a Rust command-line client that pairs with a real KDE Connect
desktop. The Android UI stays in Kotlin; it can call the core over JNI later.
Consequences: UI, notifications, SMS, SFTP over SAF and other Android-only plugins are out of
scope for now. Each ported unit is checked against the Kotlin original with rust-anything.

## ADR-002: Wave 1 scope
Status: accepted (2026-12-18)
Decision: wave 1 is NetworkPacket, identity, LAN discovery (UDP 1716), TLS pairing, and the
ping, battery and clipboard plugins.

## ADR-003: Equivalence bar is wire compatibility with protocol v8
Status: accepted (2026-12-18)
Decision: packet JSON must match what the Kotlin app produces byte for byte, except the `id`
field (a timestamp), which facades normalize to 0. Errors match by exception class
(rust-anything's default for Kotlin); messages are close but not compared.
Consequences: the port re-implements kotlinx.serialization's lenient corners (unquoted
literals, missing commas between object fields, number re-typing on output), not serde_json's
stricter behavior.

## ADR-004: Code lives in l41n-pr0t0/KDE-Connect-enhance
Status: accepted (2026-12-18)
Decision: the Kotlin reference sources, the recordings and the Rust crates live in this repo.

## ADR-005: Stop for review after each wave
Status: accepted (2026-12-18)

## ADR-006: Record Kotlin classes through data-only facades
Status: accepted (2026-12-18)
Context: rust-anything bridges top-level Kotlin functions with data arguments; `NetworkPacket`
is a class whose wire form is a String.
Decision: each class gets a facade file under `src/main/kotlin/org/kde/kdeconnect/api/` that
takes and returns wire JSON and calls the unchanged original. The facade is the recorded unit;
the Rust port implements the class and the facade on top of it.
Consequences: `gate`'s `size` check compares the port with the facade's line count, not the
class it really ports, so it reads high.

## ADR-007: A kotlinx-compatible JSON codec, `kdeconnect-json`, instead of serde_json
Status: accepted (2026-12-18)
Context: serde_json rejects or rewrites inputs kotlinx accepts (`{"k":abc}`, `{"a":1 "b":2}`,
quoted ids, `1e3` printed as `1000.0`, ULong literals, `4.9E-324`). No crate reproduces
kotlinx.serialization 1.13's lexer.
Decision: port `AbstractJsonLexer`, `StringJsonLexer`, `JsonTreeReader`, the
`SerializedPacket` decoder and `JsonElementSerializers` to `rust/kjson`, working on UTF-16 code
units like the original, plus Kotlin/JVM number conversions and `Double.toString`.
Consequences: a lone UTF-16 surrogate (`"\ud800"`) cannot live in a Rust `String`; the port reads
it as U+FFFD (3 recorded cases differ).

## ADR-008: Record Android-bound code through verbatim excerpts
Status: accepted (2026-12-18)
Context: `DeviceInfo.kt`, `DeviceHelper.kt` and `PairingHandler.kt` mix pure logic with Android
types (Context, R, Log, Certificate from the device store), so rust-anything cannot compile them
on a plain JVM.
Decision: copy the pure functions unchanged into `src/main/kotlin/org/kde/kdeconnect/identityapi/` (next to its facade, so the unit holds the ported code),
each with the source file and lines it came from, and record them through a facade
(`identityapi/`). Where a function read a value from an Android object (a Certificate's public
key, the clock), the excerpt takes that value as a parameter.
Consequences: code that only orchestrates sockets, threads and callbacks (LanLinkProvider,
LanLink, the PairingHandler state machine, plugins) is ported by reading and checked with unit
tests and an end-to-end run against a real KDE Connect desktop, not by recorded cases.

## ADR-009: Gate waivers for `src/main/kotlin/org/kde/kdeconnect/api/` (NetworkPacket)
Status: accepted (2026-12-18), chosen by Navi
Context: gate's `size` check compares the port with the 44-line facade, while the port really
re-implements NetworkPacket.kt and kotlinx-serialization-json's lexer, tree reader, decoder and
encoder (ADR-007), which no crate reproduces. Three recorded cases hold a lone UTF-16 surrogate,
which a Rust String cannot represent.
Decision: allow the unit up to 40x the facade's lines plus 50 (`[[size]]` in
`rust/obligations-decisions.toml`), and accept the 3 lone-surrogate cases in
`protocol/api-rs/known-diffs.jsonl`.

## ADR-010: The networking client, `desktop/klink`, is ported by reading
Status: accepted (2026-12-18)
Context: `LanLinkProvider`, `LanLink`, `SslHelper`, the `PairingHandler` state machine and the
plugins are sockets, threads, timers and callbacks; rust-anything records data in and data out,
so it cannot record them (ADR-008).
Decision: port them by hand on tokio and rustls in `desktop/klink`, building on the gated
units (`api-rs` for packets, `identityapi-rs` for identity and verification keys). The pairing
state machine and plugins are pure and unit-tested branch by branch; the whole client is checked
end to end against KDE Connect desktop 23.08 (`e2e/desktop.sh`, protocol 7) and against a
second copy of itself (protocol 8: identity inside TLS, pairing timestamps).
Deviations, each on purpose:
- A malformed identity that throws a non-`SerializationException` (for example
  `"body":{"k":}`, an `IllegalArgumentException`) escapes the original's TCP worker thread,
  which on Android ends the app. The port drops that connection and logs it.
- The certificate is signed with ECDSA P-384 SHA-384, not SHA-512 (ring cannot sign that
  pairing); peers do not check the signature algorithm of a self-signed certificate.
- `sendPacket` succeeds once the packet is queued on the link, not once it is written.
- Trust of a paired device's certificate is checked right after the handshake, comparing it
  with the stored one, where the original's trust manager checks it inside the handshake.
- Left out for now: payload transfers, mDNS, the trusted-network setting (every network is
  trusted), network-change handling, custom device list settings (`--peer` stands in).
Consequences: wave 1 is usable as a real client; payload-bearing plugins (share, SFTP) need
payload transfers first.

## ADR-011: Accept the identity unit's lone-surrogate case
Status: accepted (2026-12-18), chosen by Navi
Context: `filterDeviceName` keeps the first 32 UTF-16 units, so a name of 31 letters and an
emoji keeps half of the emoji's surrogate pair. A Rust String cannot hold it.
Decision: accept that one case in `protocol/identityapi-rs/known-diffs.jsonl`; the port gives U+FFFD.

## ADR-012: Wave 2 is payload transfers and the share plugin
Status: accepted (2026-12-18)
Context: share and SFTP need payloads; Navi asked to go ahead with the recommended wave 2.
Decision: port `FilesHelper`'s file-name cleaning and `SharePlugin`'s receive decisions through
verbatim excerpts in `src/main/kotlin/org/kde/kdeconnect/shareapi/` (ADR-008), recorded and gated
as `protocol/shareapi-rs`. Port `LanLink`'s payload sockets, `CompositeUploadFileJob` and
`CompositeReceiveFileJob` by reading, in `desktop/klink` (`lan.rs`, `share.rs`).
Deviations, each on purpose:
- KDE Connect desktop closes payload sockets without a TLS close_notify. The JVM reads that as
  the end of the stream and rustls as an error, so the port ends the stream there too; the size
  check still catches a short payload, as in the original.
- Received files go to `--downloads` (default `~/Downloads`); there are no notifications, and
  received text and URLs are printed (text still goes to the clipboard, which, as on Android,
  sends it on to every paired device's clipboard).
Finding: `trimFilename` cuts names longer than 255 UTF-8 bytes by deleting UTF-16 units from the
middle and inserting `...` there, so a long name with emoji can be saved with half an emoji
(a lone surrogate) on each side of the `...`. 39 recorded cases show it; a Rust String cannot
hold that, so the port gives U+FFFD (`protocol/shareapi-rs/known-diffs.jsonl`), accepted by Navi on
2026-12-18.

## ADR-013: Wave 3 is SFTP file browsing
Status: accepted (2026-12-18)
Context: Navi asked to go ahead with wave 3; the desktop's "Browse device" mounts the phone with
sshfs after a `kdeconnect.sftp.request`.
Decision: port `SftpPlugin`'s packets, `SimplePasswordAuthenticator` and the storage-dir path rules
of `NativeStorageFileSystemFactory` through verbatim excerpts in
`src/main/kotlin/org/kde/kdeconnect/sftpapi/` (ADR-008), recorded and gated as `protocol/sftpapi-rs`
(2,469/2,469 cases match, nothing to accept). The SSH server (`SimpleSftpServer`, Apache MINA SSHD
on Android) is replaced by russh 0.66 and russh-sftp 4 in `desktop/klink/src/sftp.rs`, built
on ring only. As on Android: ports 1739 to 1764, user `kdeconnect`, a fresh 28-character password
per request compared in constant time, or the paired device's certificate key; the host key is the
device's own key; `{serverRunning:false}` is sent when the plugin loads.
Deviations, each on purpose:
- Android serves the whole native file system from "/" and shows only the way to the storage
  folders where Android refuses access. The client serves only the folders given with
  `--sftp-dir`: their ancestors list only the way to them, everything else is refused, and a
  symbolic link cannot lead out of them. A desktop client has no Android permission wall, so
  serving "/" would expose the whole computer.
- No `--sftp-dir` means the plugin answers with Android's "No storage locations configured" error.
- The local address in the packet is the one the OS routes toward the peer (a UDP connect), where
  Android reads the address of the link's socket; they are the same on a LAN.
E2E: `e2e/desktop.sh` mounts the folder from desktop 23.08 with sshfs, reads, writes, renames,
deletes, and checks that `/etc` and a symlink to it are refused.

## ADR-014: Wave 4 is the phone-side plugins; originals stay out of the repository
Status: accepted (2026-12-18)
Context: Navi asked for every KDE Connect feature in Rust, pushed straight to main, with no
copied KDE Connect sources in the repository.
Decision: the rules of `NotificationsPlugin`, `ReceiveNotificationsPlugin`, `TelephonyPlugin`
and `ConnectivityReportPlugin` are recorded from excerpts kept outside the repository and gated
as `protocol/phoneapi-rs` (5,218/5,218 cases match). The recordings stay; the Kotlin does not, so
gate's stale-recording check is skipped. `kdeconnect-rs` gains `more.rs`, a small plugin
interface, and `phone.rs`, which drives the ported rules from commands: `find`, `notify`,
`notify-cancel`, `receive-notifications on|off`, `call`, `block-number`, `signal`.
Deviations, each on purpose:
- A computer has no notification shade, modem or SIM, so notifications, calls and signal
  strength come from commands. Contact names come with the `call` command.
- `PhoneNumberUtils.compare` (Android only) becomes a digits comparison that also matches on
  the last 7 or more digits.
- Notifications are sent at once, without Android's 50 ms debounce.
- Find my phone prints `find-my-phone` and rings the terminal bell.
E2E: desktop 23.08 rings us, we ring it, it shows our LTE signal, shows, replies to, triggers
actions on and dismisses our notifications, and forwards its own notifications to us.

## ADR-015: Remote presentation and drawing, built from scratch on this computer
Status: accepted (2026-12-18)
Context: Navi reports that KDE Connect's presentation remote does not work for them, and asked
for it to be rebuilt here and work properly, together with drawing on the phone showing on the
computer. The Android app already sends `kdeconnect.mousepad.request` (slide keys),
`kdeconnect.presenter` (gyroscope pointer) and `kdeconnect.digitizer(.session)` (drawing pad);
the computer side is what needs building, so this is new code, not a port.
Decision:
- `input.rs`: the desktop `MousepadPlugin`'s request handling, on three backends: uinput (any
  session, including Wayland; needs `/dev/uinput`), wtype (Wayland virtual keyboard on wlroots
  compositors) and XTEST (X11 and XWayland apps). `auto` tries them in that order.
- `overlay.rs`: a full-screen, click-through overlay that never takes focus: an
  override-redirect X11 window with an empty input shape; real transparency with a compositor,
  a window shaped to the drawn pixels without one. On Wayland it runs through XWayland and shows
  over native full-screen apps (checked on sway).
- `present.rs`: the pointer follows the desktop's rules (starts centred, adds dx and dy scaled
  by the screen's aspect ratio, clamps, hides on `stop` or after 500 ms); the drawing pad maps
  onto the screen with its aspect kept and centred; pen width follows pressure; the rubber
  erases; a ring shows where a hovering pen is. A finger draws while the app's draw button
  is held: the app then reports pressure 1.0 but `touching: false`, which a plain tablet
  mapping would not draw.
- The phone's side is here too (`present`, `pointer`, `pointer-stop`, `draw-*`), so two
  clients can drive each other and the tests need no phone.
Checked: `e2e/presenter.sh` (keys reach the focused window, pointer and ink land on the expected
pixels and go away, clicks go through the ink, with and without a compositor), plus a manual
run on sway with a full-screen native Wayland app (keys through wtype, overlay through XWayland).
Not checked here: uinput (no `/dev/uinput` in the test machine).

## ADR-016: Run command and remote input, phone side, ported by reading
Status: accepted (2026-12-18)
Context: Navi asked for every KDE Connect feature in Rust. The computer side of remote input was
built in ADR-015; what was left is the Android app's controls: `RunCommandPlugin` (list and run
the desktop's commands, follow their output), `MousePadPlugin` with `KeyListenerView` (touchpad,
keyboard, TV remote) and `RemoteKeyboardPlugin`'s echo.
Decision: port them by reading into `desktop/klink/src/remote.rs`, behind `more::Plugin`,
with no rust-anything unit: the logic is packet building, and the one rule worth recording, the
command list's decoding, follows kotlinx exactly through `api-rs`'s ported codec (insertion order,
quoted strings only, a bad entry skipped, a non-object entry voids the list, stable sort by
lowercase name). The echo (`kdeconnect.mousepad.echo` with `isAck`) is added to the existing
`RemoteInputReceiver` in `present.rs`, sent only after a key was typed, as on Android.
Deviations, each on purpose:
- Touch gestures and `PointerAccelerationProfile` belong to the touch UI: `mouse move` sends the
  deltas as given.
- `run` takes a command's key or, failing that, its name (case ignored); an unknown key is sent
  as is. The command list is printed, not kept for widgets or device controls.
- `key` follows `onKeyUp`: Shift goes only with a special key or another modifier, and with a
  modifier the letter is sent lowercase.
E2E: `e2e/remote.sh` against desktop 23.08 on Xvfb: the desktop sends its list on connect and runs
commands by name and key; the pointer moves, clicks (left, right), scrolls, types text, a
Ctrl chord, F5 and the TV keys reach an X window; the desktop sees our keyboard, its remote
keyboard types here and gets each echo (`keyPressReceived`). Command output and `run-stop` are
newer than 23.08, so they are unit-tested only.

## ADR-017: SMS and contacts from a local store, ported by reading
Status: accepted (2026-12-18)
Context: Navi asked for every KDE Connect feature in Rust. Android's `SMSPlugin` and
`ContactsPlugin` read the phone's SMS/MMS provider and address book; a computer has neither.
Decision: port both by reading into `desktop/klink/src/messages.rs`, behind `more::Plugin`,
with no rust-anything unit (the logic is packet building and a few selection rules, unit-tested
against the Android sources' behaviour). The data comes from this computer instead:
- Messages live in `messages.json` in the config folder, attachments in `attachments/` next to
  it. `sms-receive <numbers> <text> [| files]` adds an incoming message; a desktop's
  `kdeconnect.sms.request` is stored as sent (with its attachments decoded), as Android's provider
  records a sent message. Every change goes to each device that has asked for messages, from its
  last seen timestamp (`sendLatestMessage`, inclusive, as on Android). Conversations,
  `request_conversation` ranges (whole groups of equal dates, newest first) and the message
  fields and their order follow `SMSHelper`. Attachments are sent with
  `kdeconnect.sms.attachment_file` payloads, which needed `Out.files` in the plugin interface.
- Contacts are the `.vcf` files in `--contacts DIR` (or `contacts-dir`); `contact-add` writes one.
  A card's uID is its `UID:` (kept to file-name-safe characters) or its file name; its timestamp
  is the file's mtime. Cards go out through `VCardBuilder`'s rules: the body up to `END:VCARD`,
  then `X-KDECONNECT-ID-DEV-<desktop id>:<uid>` and `REV:<timestamp>`.
Deviations, each on purpose:
- No folder means no contacts are sent, which stands in for Android's per-device consent.
- Thread ids group the same set of numbers, matched like `TelephonyPlugin`'s numbers (ADR-014).
- Sending does not reach a phone network; the message is recorded and printed (`sms-send`), and a
  self-addressed copy is not dropped from group recipients (no own number is known).
- No `encoded_thumbnail` is sent for image attachments; the field is optional.
- The remote keyboard needed nothing more than ADR-016's echo; `e2e/messages.sh` checks it again.
E2E: `e2e/messages.sh` against desktop 23.08: the address book gets our cards on pairing and a
new one on resync; the desktop lists conversations (group and attachment included), loads a
thread, downloads an attachment, replies, starts a conversation with an attachment and sees each
change pushed back, sees an incoming message, and types into an X window with acknowledgements.

## ADR-018: Android screen mirroring and control over USB with scrcpy
Status: accepted (2026-12-18)
Context: Navi wants the phone's screen on the computer, with remote interaction, through scrcpy
and adb USB debugging when the phone is wired, which also works without a shared Wi-Fi network.
KDE Connect has no such plugin, so this is new code on this computer and nothing on the wire.
Decision:
- `mirror.rs`, a `more::Plugin` with a watcher thread that polls `adb devices -l` every 1.5 s
  (only USB transports: no emulators, no adb over TCP). An unauthorized phone is reported and
  left alone until it accepts the computer's key.
- An authorized phone is matched to a paired device: a pinned serial (`usb.json` in the config
  folder), then an IP address the phone reports (`ip -o addr`) equal to the device's link
  address, then a name (Settings device name, Bluetooth name, manufacturer + model, adb model),
  compared without case, spaces or punctuation. A match by address is pinned, so the next
  plug-in matches without Wi-Fi. Several name matches are not guessed (`usb-ambiguous`);
  `usb-link` pins one by hand.
- `--mirror auto` (default) opens `scrcpy --serial S --window-title "<name> (KDE Connect)"
  --stay-awake` for a matched phone; scrcpy's control (keyboard, mouse, clipboard) is on.
  `--scrcpy-arg` replaces the defaults. scrcpy's stdout is dropped (stdout carries events).
  Unplugging kills the window; a window the user closes is not reopened until the next plug-in;
  `quit` closes every window. `manual` reports only; `off` starts no watcher.
- `usb-input` sends `adb shell input` key, text, tap and swipe, for scripts without a window.
- Plugins learn the paired devices and their link addresses through a new `Plugin::devices`
  hook, called at start and when a device is paired, unpaired, reached or lost; commands that
  act on this computer only return the new `Target::Local`.
Checked: unit tests (adb output, phone facts, matching, input arguments) and `e2e/mirror.sh`
(plug-in unauthorized then authorized, match by name, mirror, input, unplug, closed by hand,
unknown phone linked, quit) with stand-ins for adb and scrcpy; real scrcpy 1.25 accepts the
arguments. Not checked here: a real phone (no USB in the test machine).

## ADR-019: Connecting without a shared Wi-Fi: hotspots, other networks, mDNS and a relay
Status: accepted (2026-12-18)
Context: Navi asked for devices that talk without sharing one local network: Bluetooth,
an internet relay, remote connections between networks, mobile hotspot support and automatic
discovery of nearby paired devices. The LAN backend only broadcast to 255.255.255.255 (which
leaves by the default route only, so not through a hotspot or second interface) and accepted
connections from private addresses and `--peer` IPs. Bluetooth is ADR-021.
Decision, all in `desktop/klink`, keeping the wire protocol where one exists:
- Hotspots (`lan.rs`): the identity broadcast goes out from every IPv4 address of every
  interface, to 255.255.255.255 and to the interface's own broadcast address, as the desktop
  does, then by unicast to the default gateways (`/proc/net/route`; the phone, when this
  computer is on its hotspot) and to the custom addresses. `KDECONNECT_DISABLE_UDP_BROADCAST`
  turns broadcasts off, as on the desktop.
- Other networks (`lan.rs`, `discovery.rs`): `connect <host[:port]>` and `--peer HOST[:PORT]`
  (host names allowed, re-resolved every minute) connect as the desktop's `deviceDiscovered`
  does: TCP to the device, this side's identity, TLS as server, the peer's identity inside TLS
  (protocol 8 only; an identity packet over UDP is sent too, so a device that cannot be reached
  can connect back). Connections from public addresses follow `--accept-remote`: `paired`
  (default; the claimed device must be paired, and TLS then checks its stored certificate),
  `none` (the original's rule) or `all` (the desktop's).
- Nearby paired devices (`discovery.rs`, `config.rs`): mDNS as `MdnsDiscovery.kt` and the
  desktop announce it (`<deviceId>._kdeconnect._udp.local.`, TXT `id`, `name`, `type`,
  `protocol`), with protocol-8 results connected to directly; each paired device's last direct
  address is kept in `addresses.json` and tried every minute while the device is away; a change
  in this machine's addresses is handled like `onNetworkChange` (broadcast and look again).
- Relay (`relay.rs`, `kdeconnect-relay`): new, as KDE Connect has none. The relay only joins two
  TCP streams by a token; the devices speak the LAN protocol through it unchanged, so TLS with
  the paired certificates runs end to end and the relay sees only the first identity line.
  Devices join a group by a shared phrase (sent hashed) and an optional relay key; the smaller
  device id opens each link. Payloads use a `relayToken` in `payloadTransferInfo` instead of a
  port. The relay listens on 1780 by default; nothing is deployed (any public relay is Navi's
  call).
- One device, several links: link ids are unique across backends; the link with the highest
  priority carries the packets (LAN 20, Bluetooth 10, relay 5, as `getPriority`), the others
  wait as spares and take over without the plugins reloading when it drops.
Checked: unit tests (gateways, host:port, peers, relay meet and control) and
`e2e/connectivity.sh` with broadcasts off: pairing, ping and 2 MB files both ways through the
relay; `connect` by address; a paired device found again at its remembered address after a
restart; two copies finding each other by mDNS. Not checked here: a real phone hotspot, NAT,
the Android app over mDNS (it answers by UDP, which `udp_packet_received` already takes).

## ADR-020: Media control and system volume, ported by reading
Status: accepted (2026-12-18)
Context: Navi asked for every KDE Connect feature in Rust. `MprisPlugin` controls the other
device's media players, `MprisReceiverPlugin` lets the other device control this one's, and
`SystemVolumePlugin` sets the other device's output volumes. They are packet handling around
Android media sessions, timers and callbacks, so they are ported by reading (ADR-010), as is
`VideoUrlsHelper`, whose upstream test cases are kept as unit tests.
Decision: `desktop/klink/src/media.rs` holds the three plugins; `mprisbus.rs` reads this
computer's players from the D-Bus session bus (zbus 5, `org.mpris.MediaPlayer2.*`), the
computer's counterpart of Android's `MediaSessionManager`; `videourls.rs` is `VideoUrlsHelper`.
`more::Plugin` gains `start` and `local` (messages from a plugin's own background task) and
`payload_to` (where a plugin's incoming payload is saved). Commands: `mpris <device> ...`,
`volume <device> ...`, `media-players`.
Deviations, each on purpose:
- Players are named by their MPRIS `Identity`; a second instance of one app gets its bus name
  after it, where Android keys players by app name and keeps one.
- A player without a `Volume` property reports volume -1 (the controller then hides volume),
  where Android always reports 0 to 100.
- `FastForward` and `Rewind` seek 10 s (MPRIS has no such calls). `Seek`, which Android's receiver
  ignores and the desktop sends, is carried out. The position is read from the player for each
  report, since MPRIS does not signal it.
- Album art is sent as the file behind the player's `file://` art url, not re-encoded as JPEG,
  and the url gets no `kdeArtHash`. Received art goes to `$XDG_CACHE_HOME/kdeconnect-rs/albumart`.
- "Continue watching" is an event line with the link, after the same 5 s and 500 ms checks;
  YouTube TV links become normal ones (a computer is not a TV).
- The sink list is asked for when the plugin loads, where Android asks when its volume screen
  opens; the desktop does not send it unasked on connect.
- No media-session notification or volume-key capture on this computer.
E2E: `e2e/media.sh` against desktop 23.08 (its player and PulseAudio sinks driven from Rust, our
player driven from its D-Bus `mprisremote`, players coming and going, continue watching) and
between two clients (album art payload).

## ADR-021: The Bluetooth backend, ported by reading
Status: accepted (2026-12-18)
Context: Navi asked for Bluetooth discovery and connection (ADR-019 covers the rest of
"connectivity without the same Wi-Fi"). The Android app has a Bluetooth backend
(`backends/bluetooth/`, a setting marked beta) and the desktop has one behind a build option;
both speak the same RFCOMM service and multiplexing protocol, so this is a port, not new
protocol.
Decision:
- `mux.rs` ports `ConnectionMultiplexer.kt`: protocol version 1, 19-byte headers, the default
  channel `a0d0aaf4-1072-4d81-aa35-902a954b1266`, credit-based `READ`/`WRITE` of at most 4096
  bytes, channels opened and closed by either side, and the same errors (no version first, a
  `WRITE` over the buffer). Each channel is a `DuplexStream`; a channel the peer opens is kept
  until its packet arrives, even if it is closed at once.
- `bluetooth.rs` ports `BluetoothLinkProvider.kt` and `BluetoothLink.kt` on BlueZ through
  `bluer`: the service `185f3df4-3268-4e3f-9fca-d4d5059915bd` ("KDE Connect") registered as a
  BlueZ profile, which also makes outgoing connections (`connect_profile`, BlueZ does the SDP
  lookup). Identity packets carry the certificate in PEM as `certificate`; the checks of
  `isCertificateValid` apply (common name = device id, the stored certificate for a paired
  device) plus the LAN's protocol-downgrade check. No TLS, as in the original. Payloads go on
  a new channel named by `uuid` in `payloadTransferInfo`.
- Deviations, on purpose: this side writes its identity first in both roles (the originals'
  server writes first and the client answers; each original reads one line whatever it has
  written, so both accept it), so the role BlueZ gave the connection need not be known.
  Devices are tried every minute and on `refresh` among the Bluetooth-paired devices whose
  class may run KDE Connect (`canRunKdeConnect`) and that list the service, or are phones or
  computers (their service list may predate KDE Connect).
- Built by default (`bluetooth` feature; libdbus is built from source, nothing to install);
  `--no-bluetooth` turns it off at run time; without BlueZ or an adapter it logs and stays off.
  A Bluetooth link has priority 10: it carries packets until a LAN link comes up and takes over
  again if the LAN link drops (ADR-019).
Checked: unit tests (version message bytes, refusing a message before the version, lines and a
300 kB payload both ways through the multiplexer, a quickly closed channel, service UUIDs
including the byte-reversed one, PEM from Qt and Android, device classes) and two copies of
the link code over one stream (identities, certificates, ping, 300 kB payloads both ways,
disconnect). Not checked here: real radios and the Android app over Bluetooth (no adapter in
the test machine); SFTP needs an IP address and is not offered over Bluetooth, as in the
original.

## ADR-022: Final full run after every feature landed

Status: accepted, 2026-12-18.

With every thread's work on main (through ADR-021), the whole port was checked again in one go:
`cargo fmt --check`, clippy (no warnings), `cargo test`; every rust-anything gate (api-rs,
identityapi-rs, shareapi-rs, sftpapi-rs, phoneapi-rs) passed on the current code; and every
end-to-end script passed: `desktop.sh`, `remote.sh`, `messages.sh` and `media.sh` against
desktop 23.08 (kdeconnectd on Xvfb with `QT_QPA_PLATFORM=xcb`, PulseAudio null sinks
`speakers` and `hdmi`, a fresh daemon for `media.sh`), and `presenter.sh`, `mirror.sh` and
`connectivity.sh` on their own.

Two faults found and fixed:
- The relay's rendezvous looked up and registered a waiting connection under two separate
  locks, so two connections for one token arriving together could both register as first; the
  second replaced the first's sender, one side got "nobody came" and the payload was lost (one
  `connectivity.sh` run in six). Lookup and registration now happen under one lock; a unit
  test meets 50 tokens with both sides at once (it fails on the old code).
- `mirror.sh` exited 1 after `PASS`: under `set -e` its exit trap's `kill` of the already
  stopped client failed. The trap now ignores that.

## ADR-023: Browsing the phone's files from this computer (desktop side of SFTP)

Status: accepted, 2026-12-19.

Context: the client served its own folders over SFTP (ADR-013) but could not open the phone's;
users ask to browse Android storage from their file manager and mount it. The desktop does this
in `plugins/sftp` (`sftpplugin.cpp`, `mounter.cpp`).
Decision: `src/browse.rs`, ported by reading. `browse <device>` sends
`kdeconnect.sftp.request {startBrowsing:true}`; the `kdeconnect.sftp` answer is mounted with
sshfs and the desktop's arguments: `user@ip:path` (`/` when `multiPaths` is there), `-p port -s
-f -F /dev/null`, `IdentityFile=` this device's key, `StrictHostKeyChecking=no`,
`UserKnownHostsFile=/dev/null`, `uid`/`gid`, `reconnect`, `ServerAliveInterval=30` and the
password on stdin. The address is the link's, as on the desktop (the packet's `ip` only when the
link has none). `errorMessage` ends it; `serverRunning:false` under a mount asks again
(`Mounter::restart`); answers nobody asked for are ignored. Unmounting runs `fusermount3 -u`,
then `fusermount -u`, then lazily (`-uz`), stops sshfs and removes the empty folder; it happens
on `unmount`, on disconnect, on unpair and on quit (the plugin's `Drop`). The plugin's types
(incoming `kdeconnect.sftp`, outgoing `kdeconnect.sftp.request`) are the desktop's, so the
Android app loads its SFTP plugin for us and is allowed to answer.
- Mount folder: `$XDG_RUNTIME_DIR/kdeconnect-rs/<device name>` (the temp folder without
  `XDG_RUNTIME_DIR`). The runtime folder is per user, mode 0700 and emptied at logout, so a
  stale mount point never outlives the session, as with the desktop's `$XDG_RUNTIME_DIR/<id>`.
  The name, not the id, because people open it by hand; the id when two paired devices share a
  name, or the name is empty, `.` or `..`; `/` becomes `_`.
- `browse-mounted` is printed once the mount shows in `/proc/self/mountinfo` (the desktop calls
  sshfs starting "mounted"), within the desktop's 10 s, else `browse-failed`.
- The private key file is now made mode 0600: ssh ignores a key others can read, and it is a
  private key.
- Not done: Dolphin's `kdeconnect://` places entry and KIO worker; the mount folder is a plain
  path any file manager opens.
E2E: `e2e/browse.sh` runs two copies on loopback; one serves a folder with `--sftp-dir`, the
other browses it, lists and reads files through a real sshfs mount, sees nothing outside the
folder, and checks the mount is gone after `unmount`, after the server's client quits and after
its own `quit`.

## ADR-027: An installable Android app with the Rust packet codec linked through JNI
Status: accepted (2026-12-19)
Context: the crates were checked against recordings and the CLI client, but nothing put Rust
inside the Android app itself, which ADR-001 left for later ("it can call the core over JNI").
`protocol/api-rs` already builds as a `cdylib` with generated JNI bindings (`rustanything.ApiRsNative`).
Decision: `android/build-apk.sh` builds "KDE Connect (Rust)", the KDE Connect Android app at tag
v1.37.6 with `android/kdeconnect-rs.patch` applied. The app's source is fetched outside the
repository (as ADR-014 does for the originals); only our diff is kept.
- applicationId `org.kde.kdeconnect_rs`, label "KDE Connect (Rust)", so it installs beside the
  store app (`org.kde.kdeconnect_tp`) and its debug build. The debug build type drops its
  `.debug` suffix. The only package-derived authority is `${applicationId}.fileprovider`; the
  one place that hard-coded `org.kde.kdeconnect_tp.fileprovider` (`CompositeReceiveFileJob`)
  now uses the package name, and the external Pictures path follows the new id. No
  `<permission>`, account type or other provider is declared.
- `libapi_rs.so` for arm64-v8a (cargo-ndk, NDK 30) goes into `src/main/jniLibs`, and the generated
  `rustanything/*.java` bindings are copied from the crate (class `rustanything.ApiRsNative`,
  symbols `Java_rustanything_ApiRsNative_*`, unchanged).
- `NetworkPacket.serialize()` and `unserialize()` go through the binding's `reserialize`
  (decode and re-encode with the kotlinx port): every incoming line is accepted or rejected by
  Rust, and Kotlin builds its object from Rust's normalized output; every outgoing line's bytes
  are Rust's encoding of the packet, with the real `id` put back (the facade writes 0, ADR-003).
  A Rust error becomes the `SerializationException` the callers catch. If the library does not
  load, a warning is logged (`KDE/RustCodec`) and Kotlin alone is used.
- The rest of the app (plugins, UI, TLS, discovery) is still Kotlin; getters and setters stay
  on Kotlin's map, since `reserialize` is the only whole-packet entry point the binding has.
Checked: `NetworkPacketTest` with a host build of the library (`API_RS_HOST_LIB`, passed to the
JVM as `rust-anything.lib.api_rs`), including a test that fails unless the Rust codec is active;
`aapt2 dump badging` (package, label, `native-code: 'arm64-v8a'`) and `lib/arm64-v8a/libapi_rs.so`
in the APK. Pairing on a phone is left to the person installing it.

## ADR-028: Mirroring without a cable, phone audio and phone settings, from real-phone testing
Status: accepted (2026-12-19)
Context: Testing on Navi's Galaxy S24 Ultra (One UI, Android app 1.37.6), and what users ask KDE
Connect for: screen mirroring "without the need to activate adb and to plug in USB" (bug 391624,
open since 2018; a KDE Discuss request of July 2026 for a scrcpy button over wireless debugging),
audio from the phone (bug 374017), and switching the phone's Wi-Fi, Bluetooth and Do Not Disturb
from the computer (bugs 439107, 394712). The phone's own KDE Connect app offers none of these,
so they go through adb and scrcpy, which ADR-018 already drives.
Decision, in `mirror.rs`:
- `mirror-wifi [device]`: with the phone on USB, `adb tcpip 5555`, then `adb connect` to the
  address of its KDE Connect link, and scrcpy on that serial. The wireless phone is kept while
  `adb devices` lists it (the USB watcher still reports only cables), so unplugging the cable
  leaves the window open. Without a cable it only connects, which works until the phone
  restarts; the error then says to plug it in once. adb over TCP still needs this computer's
  authorized key, as over USB. Android 11's pairing-code wireless debugging is not driven: it
  needs a code read from the phone's screen.
- `mirror-audio [device]`: scrcpy with `--no-video --no-window` (Android 11+).
- `phone-set <device> wifi|bluetooth|data|dnd|location on|off`: `svc`, `cmd notification
  set_dnd` and `cmd location` through `adb shell`, which the shell user may run.
- A phone app in its own window, or a second Android display, needs nothing new: scrcpy 3+'s
  `--new-display` and `--start-app` pass through `mirror`.
Also from the phone tests, separately committed: the remote keyboard always sends `specialKey`
(Android reads a missing one as -1 and drops the key), and the phone's Multimedia control
Devices tab now lists this computer's sinks (`LocalSinks` in `media.rs`, through `pactl`; the
desktop's `SystemVolumePlugin` was missing, only the controller side existed).
Checked: unit tests and `e2e/mirror.sh` (stand-ins: `phone-set` reaches `adb shell`,
`mirror-audio` arguments, `mirror-wifi` refuses a device with no address); the volume provider
on the phone (sinks listed with the right default and levels, a volume set from the phone);
`mirror-wifi` and `phone-set` on the phone: see the test report (the phone's USB link dropped
during the session).

## ADR-025: Run command for the phone, an offline transfer queue, notifications on, a real ring

Status: accepted, 2026-12-19.

Context: testing against a Galaxy S24 Ultra showed four gaps. The phone offered no "Run command"
for us: only the phone side (ADR-016) existed, and Android loads its `RunCommandPlugin` only for
a device that receives `kdeconnect.runcommand.request` or sends `kdeconnect.runcommand`. The
phone's notifications never showed, because `ReceiveNotifications` copied Android's default of
off. "Ring this computer" only wrote a terminal bell. And a queue for shares to a device that
is away is one of the most asked-for features in KDE Connect.

Decision:
- `RunCommandHost` in `remote.rs` is the desktop's `RunCommandPlugin`, written from its packets:
  commands live in `runcommand.json` in the config folder as the desktop's `commands` setting (a
  JSON object of `key -> {name, command}`, read back with ADR-016's `parse_command_list`). The
  list (`commandList` as a JSON string, `canAddCommand: true`) goes out when a device loads the
  plugin, on `requestCommandList`, and to every paired device after `command-add`,
  `command-remove`. A request's `key` runs with `sh -c`, input and output to `/dev/null` (stdout
  carries events), waited on by a task so no zombie is left; `command-run` is printed. `setup`
  prints `command-setup-requested`. Output packets and `stop` are left out. Both sides now load,
  each routed by its own packet type.
- Receive notifications is on by default: a computer is where the phone's notifications are
  meant to show. `receive-notifications off` still turns it off.
- `found` and a ring like `findthisdevice`: the first of `canberra-gtk-play -i
  phone-incoming-call`, `pw-play` or `paplay` with the freedesktop `phone-incoming-call.oga`
  loops in a task for up to 30 s, until `found` or a new request; `notify-send` shows who is
  looking. The bell stays for terminals without sound.
- `queue.rs`: `share`, `share-text`, `share-url` to a paired device without a link are appended
  to `queue.json` (files as absolute paths) and print `queued`. When the device's plugins load,
  one task sends its items in order, one at a time (a file's payload finishes before the next
  item), removing each from the file once sent (`queue-delivered`). A file that cannot be
  opened is dropped (`send-failed … unreadable`); if the link fails the rest waits for the next
  connection. `queue` lists, `queue-clear [device]` empties. Devices not paired still get an
  error, as before.

E2E: `e2e/runqueue.sh`, two copies with no broadcast, mDNS or Bluetooth: b's command, added
after pairing, reaches a's list and runs for a (a file appears, no zombie); a's notification
shows on b without turning it on; a rings b and `found` stops the player; five shares queued
while b is stopped survive a restart of a and arrive in order, the deleted file dropped.
Not checked here: the Galaxy S24 Ultra itself (another worker owns it), and `e2e/remote.sh`,
which needs its own kdeconnectd on Xvfb.

## ADR-024: Texting and calls from the computer: the desktop side of SMS, contacts and telephony

Status: accepted (2026-12-19)
Context: a complete SMS experience and desktop telephony are among the most asked-for KDE Connect
features, and the client only had the phone side (ADR-014, ADR-017): a real Android phone never
loaded its SMS, Contacts or Telephony plugins for us, because our capabilities only offered the
packets a phone sends.
Decision: port the desktop's `sms`, `contacts`, `telephony` and `pausemusic` plugins by reading
into `desktop/klink/src/deskphone.rs`, three `more::Plugin`s beside the phone-side ones, so
the capability lists now carry both directions and Android loads all three. Packet shapes and
selection rules are shared with `messages.rs` (`Message::from_json` is the reverse of `to_json`;
the cache is `messages::Store`).
- SMS: `request_conversations` goes out when the device loads (this is also what makes Android
  push new messages, `haveMessagesBeenRequested`). Every message received is kept by its `_id`
  in `sms-cache/<device>/messages.json` in the config folder. A message newer than anything
  cached prints as `sms-message`; history only counts (`sms-cached`). `sms-thread` asks for the
  newest page with `rangeStartTimestamp` -1 (`getMessagesInThread`, so a phone clock ahead of
  ours loses nothing) and for older pages from the oldest cached date, 20 at a time; its reply
  prints as `sms-msg` lines. Sending follows `SmsPlugin::sendSms` (version 2, `addresses`,
  `messageBody`, `subID` for replies, base64 attachments); attachments come back as
  `attachment_file` payloads into `sms-cache/<device>/attachments/`, keeping only the file
  name's last part as the desktop does.
- Contacts: uIDs and timestamps, then the changed vCards, stored as `<uid>.vcf` in
  `kpeoplevcard/kdeconnect-<device>/` (the desktop's per-device layout, under our config
  folder); cards the phone no longer lists are deleted. Names and numbers are read from `FN`,
  `N` and `TEL`, including vCard 2.1 quoted-printable names as Android writes them.
- Calls: a `telephony` line, `notify-send` for ringing and missed calls (title the device
  name, the caller's photo when sent), `mute` sends `request_mute`. Playing MPRIS players are
  paused on ringing or talking and resumed on `isCancel` (`pausemusic` defaults); a phone's own
  `org.mpris.MediaPlayer2.kdeconnect.*` players are left alone.
Deviations, each on purpose:
- The desktop compares a stored card's `X-KDECONNECT-TIMESTAMP`, a line Android never writes,
  so it never refreshes a changed card; we compare the `REV:` Android does write.
- Commands work from the cache when the phone is away (`*-cached-only <device> offline`);
  sending needs the phone.
- `sms-send` takes recipients before a ` | ` so contact names may hold spaces; a name matching
  several numbers is refused with the list, rather than picking one.
- The notification is not closed on `isCancel` (`notify-send` returns no handle to close).
E2E: `e2e/sms-desktop.sh`, two copies (phone with its store and `--contacts`, desk), each on its
own session bus with a fake player and a logging `notify-send`: contacts sync, search and
resync; list, thread, paging; download an image; send to a number with emoji, to a contact
name, a refused ambiguous name, a group with an image, a reply; an incoming push; ringing with
notification, pause, mute, missed call, resume; offline reading.

## ADR-026: One-command install on Linux, as a user service with a control socket

Status: accepted, 2026-12-19.

Context: running the client meant a checkout, a toolchain and a terminal kept open for stdin.
Navi asked for one command that installs it on Fedora, Debian/Ubuntu and Arch.

Decision:
- `install.sh` and `uninstall.sh` at the repository root, POSIX sh that works piped from curl.
  The installer finds dnf, apt-get or pacman; installs the missing build tools (git, a C
  compiler, pkg-config, curl; the rest of the crate, libdbus included, builds from source) and,
  when the distro packages them, the runtime tools (adb, scrcpy, sshfs, wl-clipboard, xclip,
  libnotify, a sound player, wtype); an unpackaged optional tool is skipped with a message.
  sudo runs only when something is missing; without root and without a terminal for the
  password it prints the command and goes on. Rust comes from rustup in the home folder when
  cargo is missing or older than the crate's `rust-version`.
- The source is cloned into `~/.local/share/kdeconnect-rs/src` (fetched and reset on later
  runs), built with `cargo build --release --locked` and copied into `~/.local/bin` by
  rename, so a running service keeps its binary until restarted. No prebuilt binaries: there
  are no release assets yet.
- A systemd user unit, enabled and restarted on every run. Without a user manager (containers)
  the unit is written and not enabled.
- The client has no terminal as a service, so `--control PATH` (`control.rs`) listens on a
  unix socket, mode 0600 (anyone who can write to it controls the device): each line is a
  command, and a connection receives every event line printed while it is open, plus its own
  parse errors. `kdeconnect-rs ctl` sends one command and prints the lines until 0.7 s of
  quiet. The client already kept running at stdin EOF.
- Firewall: UDP and TCP 1714-1764 in firewalld (permanent, then reload) or an active ufw. Only
  rules the installer added are recorded (`~/.local/share/kdeconnect-rs/firewall`) and
  `uninstall.sh` removes only those. `uninstall.sh --purge` also removes the configuration and
  the source; packages stay.
- `KDECONNECT_RS_REPO` and `KDECONNECT_RS_BRANCH` point the clone elsewhere (used by the tests).

Checked: a unit test of the socket (commands in, its own error and published events out, mode
0600); the installer piped into sh as a user with sudo in podman containers of Fedora 45,
Ubuntu 24.04, Debian stable and Arch: packages, `kdeconnect-rs --help`, the unit file
(`systemd-analyze --user verify` where present), a second run as an update with sudo taken
away, and `uninstall.sh --purge`; `ctl` against the installed client in a container without
network. Not checked: enabling the service under a real login session and the firewall steps
(no systemd or firewalld in the containers).


## ADR-029: The phone app is Rust-connect, with its own name, logo and package

Navi wants the phone side to be its own app, not something that looks like KDE Connect.

Decision: the APK from ADR-027 is renamed **Rust-connect**, package
`io.github.l41n_pr0t0.rustconnect` (no `org.kde` namespace), with Navi's icon set (the design
sheet kept outside the repo, in `Logo/`): a K and an open C on a true-black tile, in grey, Moss,
Rose, Blue and Lavender shades; K · Lavender is the default. `android/branding/make-icons.py`
draws them as vector icons from the sheet's measured shapes and shades (adaptive with a themed
variant on Android 8+, a plain vector on 6-7) into `android/branding/res`, together with the
default as the app's own icon and the K as the status-bar icon.

Settings > App icon picks one, in a picker laid out like the sheet. Each icon is an
`<activity-alias>` of MainActivity with the launcher intent; the chosen one is enabled and the
rest disabled (`AppIcon.kt`), the only way an Android app changes its own launcher icon. Switching
closes the app's windows (One UI removes every task of the package), and an app in the
background may not reopen itself, so picking an icon asks first: "Close now" applies it and the
user reopens the app from the new icon; "Later" applies it the next time the app goes to the
background.

Start-up animation (`StartupAnimation.kt`), after Morphe's: on a black splash the icon dissolves
into a large, blurred glow of the chosen mark, which pulls into focus at the centre, then fades
to the app, about a second. RenderEffect blur on Android 12+, a plain fade before; skipped when
the system's animations are off. `build-apk.sh` copies the branding over the app
and renames the strings that name this app, in every language; the four that mean KDE Connect on
the computer or KDE's credits keep the name, and the About KDE screen keeps KDE's logo, as the
licence's attribution. The code namespace (`org.kde.kdeconnect_tp.R`) is unchanged.

Found while doing it: the app skipped forwarding its own notifications by comparing against the
store package names, so under any other package it sent its own notifications to the computer.
It now compares against its own package name.

Checked on the Galaxy S24 Ultra: installed, "Rust-connect" with the new icon in the launcher and
notifications, Rust codec loaded, paired with the Rust desktop (phone-initiated) and a ping shown.

## ADR-030: A Black theme for AMOLED screens in Rust-connect

Navi asked for a "Black" option in the app's theme setting.

Decision: Settings > Choose theme gains "Black (AMOLED)": the dark theme with true-black
backgrounds and surfaces, and cards a step above black (#0B0B0B to #1C1C1C), the same tones as
the icon sheet. The views get it from a style laid over the theme before each screen is created
(after the dynamic colours, so it wins over them) and a black window background, as some screens
create their window before `super.onCreate`; the Compose screens get the same colours in
`KdeTheme`. The option is added in code, not in the translated theme lists, whose translations
would be one entry short. Dark and Black share Android's night mode, so switching between them
redraws the screen itself.

Checked on the Galaxy S24 Ultra: the device list, a device page and Settings are #000000.

## ADR-031: Rust-connect redesign, and USB actions started from the phone

Navi asked for a more modern phone app with less friction, after a mock-up (flat black sheets,
small monospace caps labels, large titles, white primary buttons), and for phone controls for the
desktop features that had none, the USB ones shown only while the cable is in.

Decision:
- The device list is home: a large "Devices" title, PAIRED and NEARBY sections, a "Pair" button
  on nearby devices (pairs in place, then opens the device), and Refresh at the bottom. The
  navigation drawer is locked closed on phones: Settings is a gear in the list's top bar, About
  in its menu, and every other screen has a back arrow to the list.
- The device page is one flat grid with hairlines, permissions below it, and "Plugin settings"
  and "Unpair" (with a confirmation) at the bottom. The pairing request is a full screen with
  the key large and Accept / Reject at the thumb.
- USB actions: the desktop's USB watcher reports to each Rust-connect phone whether it is plugged
  in here, authorized, and mirrored (`kdeconnect.rustconnect.usb`, sent on change and on request).
  The phone's UsbActionsPlugin shows Mirror screen, Camera on computer, Sound on computer and
  Mirror over Wi-Fi only then, Stop mirroring while mirrored, and sends
  `kdeconnect.rustconnect.usb.request` with the action, which runs the existing `mirror`,
  `mirror-audio`, `mirror-wifi` and `mirror-stop` commands for that device. Camera is
  `mirror --video-source=camera --camera-facing=back --no-audio` (scrcpy 2.2+, Android 12+), in a
  window. Errors come back in the state packet and show as a toast. Only the desktop knows which
  paired phone is on which cable, so the phone does not guess from its own USB state.
- The APK also carries the x86_64 Rust library, so it runs in the emulator.

Checked in the emulator against a second desktop with a stand-in adb and scrcpy: buttons appear on
plug-in, Camera starts scrcpy with the camera flags, the phone switches to Stop mirroring, Stop
closes the window, unplugging hides the buttons. Not yet checked on the Galaxy S24 Ultra.

Addendum (settings screens): Settings is grouped under the same monospace section labels
(Appearance, This phone, Connections, Help) and Plugin settings under one ("Plugins · <device>"),
with hairline dividers, and the top-bar gear is 24 dp in the theme's icon colour. Every screen
was checked in the emulator in Light, Dark and Black. The Black theme keeps true #000000 for
AMOLED, on purpose.

## ADR-032: The service joins the desktop session; the phone's clipboard reaches this computer

Navi found mirroring, the camera and clipboard sending broken from the phone. The phone's
requests arrived; the service failed to act on them. It starts at login (`default.target`),
before Plasma shares its display, D-Bus address and PATH with systemd, so scrcpy had no
display ("No available video device") and, with the bare PATH, used another adb build than
the one serving the phone, which killed the adb server. The pointer overlay, notifications,
typing and run commands needed the display too. Separately, the clipboard plugin kept what the
phone sent to itself: nothing put it on this computer's clipboard.

Decision: under systemd and without a display, the service watches
`systemctl --user show-environment`; once the desktop has shared a display, it exits for
`Restart=on-failure` to start it again with the desktop's environment (`session.rs`). One
restart fixes every helper and the overlay alike, and a headless login is left alone. The unit
also orders itself after `graphical-session.target`. The phone's clipboard is put on this
computer's with `wl-copy` (Wayland) or `xclip` (X11).

On the phone: one Settings. Opened from a device page (a gear in its top bar, or the
"Settings" link at its foot), it starts with that device's plugins (switches; a plugin's own
settings open from its row), then the app's settings. The separate Plugin settings entry opens
it too.

Checked on the Galaxy S24 Ultra: mirroring and the camera open windows from the service.

## ADR-033: A desktop panel for Rust-connect: Plasma widget and app

Navi asked for a desktop UI like a quick-settings panel (tiles, a volume slider, a media card),
both as a Plasma panel widget and as a standalone app.

Decision: one QML Plasma widget (`desktop/widget`), shown in a
panel or, through `plasmawindowed --statusnotifier`, as its own window with a tray icon (the
"Rust-connect" launcher). One design, one code. It drives the running service through
`kdeconnect-rs ctl`, polling `devices` and `usb` (every 3 s while open, 15 s closed) and the
phone's `mpris` status: a header card (the phone, battery, USB), tiles (Ping, Find phone, send
the clipboard, Send file, Files over sshfs; Mirror, Camera, Sound and Wi-Fi mirror only while
plugged in; Stop while mirrored), and the phone's media with a volume slider. Lavender, the app
icon's shade, is the one accent, for the active state. It says what to do when the service is
down (with a Start button) or nothing is paired.

To serve it, `devices` now shows each device's last battery report, and `ctl` sends clipboard
and shared text as a JSON string: the socket reads one command per line, and a line break in a
clipboard would otherwise have run the rest as commands. install.sh installs the widget and the
launcher when Plasma 6 is there; uninstall.sh removes them.

Shortcut: the panel shows the first reachable paired phone; a picker comes when someone pairs
several.

Addendum (Wi-Fi mirror): the user wants "Mirror over Wi-Fi" visible without the cable, as it
is the one mirroring action that does not need it. The state packet gains `wifi` (this
computer runs adb); the phone and the panel show the Wi-Fi button whenever it is true, and the
cable actions only while plugged in. Wi-Fi needs the cable once after the phone restarts (to
turn on adb over TCP); when it fails in the background, the reason now reaches the phone as
the state packet's error, shown as a toast.

## ADR-034: The media screen after Sung; run commands in the user's order

The user asked for the phone's media screen to look like Sung's player
(github.com/yappologistic/Sung, MIT), and for run commands in an order of their own.

Media: the Play tab is now one Compose screen. It has:
- the cover large, with rounded 28dp corners, and the cover blurred and dimmed behind it;
- the title, artist and album;
- Sung's seek bar: the played part a wave that moves while playing and lies flat when paused, the rest a pill with a stop dot;
- one row of controls: shuffle, previous, play/pause, next, repeat, where the play button is square while paused and round while playing;
- a volume slider;
- chips to pick the player when there are several.

Rewind, fast-forward and stop were dropped: the seek bar does their job. The time row is hidden when the player gives no length. Firefox's own MPRIS player gives none for many videos, which showed as "0:00 / 0:00".

Run commands: the computer keeps them in the order they were made, and the phone shows that order. Previously the phone sorted them by name, and the computer's saved file lost the order because its JSON map sorted the keys.
- On the phone, holding a command and dragging moves it. Holding and letting go opens its menu, which gains Delete.
- The phone sends `commandOrder` (the keys) or `removeCommand` in `kdeconnect.runcommand.request`. These fields are Rust-connect's own, offered only when the list says `canEditCommands`, so a KDE Connect desktop never gets them.
- A new install starts with one command, Ping, which shows a notification on the computer. It replaces the device menu's Ping entry. It is added only when there is no `runcommand.json` yet, so once deleted it stays deleted, updates included.

Also: IP devices can be deleted by holding them, as well as by swiping.

Addendum (lyrics): the media screen has four layouts, picked with a segmented row and remembered:
- Cover;
- Lyrics: every line, the one being sung bright and kept a third of the way down; tap a line to jump there;
- Split: a small cover and the title above the lyrics;
- Sing along: the current line large, the next one faded.

Lyrics come from LRCLIB (lrclib.net, free, no account), which the user chose. The phone sends the cleaned title and artist there. Video titles are cleaned to the song: "Artist - Song (Official Video)" from "ArtistVEVO" or "Artist - Topic" becomes the song and the artist. Of the results, the one closest in length is used, timed lyrics before plain ones.

Lyrics follow the song only when the player reports its position and length. Firefox often reports neither, and the screen says so.

The computer no longer offers `playerctld`: it only mirrors the active player, so every player showed twice.

Addendum (a cleaner player): Split is gone; it duplicated Lyrics with less room. Like a video player, while music plays the screen shows only the cover or lyrics, the title and previous/play/next. The Play/Devices tabs, the player chips, the layout picker, the time bar and the volume appear on a tap and hide 4 s after the last touch. While the controls are hidden, a tap only brings them back: it doesn't seek to a lyric line. They stay up while paused, and always with TalkBack on.

Run commands on the computer (this ADR's first part) are now in: kept in order, `commandOrder` and `removeCommand` accepted, and Ping added once to a new install. Tested from the phone: drag to reorder, hold for Delete, tap Ping, and the order survived a restart.

## ADR-035: Lock and Unlock as default commands, behind the owner's fingerprint

New installs start with three commands: Lock, Unlock and Ping. Lock and Unlock carry `"biometric": true` in the command list, a field stock KDE Connect ignores. Rust-connect sends every run (list, widget, quick controls, links) through one `runCommand`. For those two commands it first shows Android's `BiometricPrompt`, which falls back to the phone's PIN, pattern or password (`BIOMETRIC_STRONG | DEVICE_CREDENTIAL`; `KeyguardManager` before Android 9). A phone with no screen lock is refused with a message: otherwise anyone holding it could unlock the computer.

Both commands run `kdeconnect-rs session lock|unlock` (the absolute path of the installed binary), not a per-desktop shell line. The phone can't know which desktop the computer runs.
- Lock and unlock go to logind (or elogind) on the user's graphical session, found with `loginctl show-user <uid> -p Display`. That covers KDE, GNOME, Cinnamon, XFCE and LXQt on Fedora, Debian, Arch and others.
- Unlock also sends SIGUSR1 to hyprlock or swaylock, which ignore logind's Unlock.
- Lock waits 1.5 s. If logind's LockedHint is still off and no locker is running, it starts the desktop's own locker: hyprlock on Hyprland, swaylock on other wlroots desktops, then `xdg-screensaver lock`.
- Failures show as a desktop notification.

Windows and macOS are left for later ports.

Deleted defaults stay deleted. The phone's overflow menu has "Add default commands", which sends `restoreDefaults: true`, and `ctl command-defaults` does the same. Both add back only the missing ones (matched by key or name), at the end of the list. Rows show an icon: a lock, an open lock or a bell for the defaults, and a terminal for anything else.

Addendum to ADR-034 (screen sizes): the media screen's column is capped at 640 dp and centred, so the time bar, volume and layout picker don't stretch across a tablet. In the Cover layout, when the space is much wider than it is tall (a phone in landscape), the cover sits beside the title instead of shrinking to a thumbnail above it. Other screens were checked at 360×640 dp (small phone) and on a tablet in both orientations. The device page already goes to three columns there, and the lists are fine. Real phone landscape is still untested: Samsung kept snapping the phone back to portrait. On the emulator in landscape, the device list's footer (the hint and Refresh) stays pinned only when there are at least 480 dp of height; below that it scrolls as the last item, or it would hide the list.

## ADR-036: Notifications take the chosen app icon's colour

Every notification the app posts is built by `NotificationHelper.builder`, which sets `setColor` to the mid shade of the launcher icon chosen in Settings > App icon (Lavender `#8E78D9` by default). That colour tints the icon circle and the app name in the notification shade. The status-bar glyph itself stays white: Android draws every small icon as a white silhouette, whatever colour the app sets. A changed icon colours notifications posted after the change; ones already showing keep the old colour until they are updated.

## ADR-037: One look for the device page and the plugin screens

The device page and the screens behind it follow one design: true black, hairline borders, 22 dp tiles, the primary action filled white, and the chosen app icon's colour (`rcAccent()`) only for live things such as the connected dot, the pointer and ink. Text is kept to what a control can't say by itself: no device name repeated under titles, no how-to captions; "Tilt the phone to aim" stays because it tells you something you can't see.

- Device page (`PluginsScreen`): name and state, Send files, the three big tiles (Remote input, Drawing tablet, Presentation), Run command chips, then small tiles; features that need a permission collapse into one "N more features need a permission · Review" line. Four columns of small tiles from 600 dp.
- Drawing tablet (Compose, `DigitizerActivity`): no hold-to-draw button. Finger mode: one finger draws, a second finger lifts the pen and moves the pointer. Pen mode: only a stylus draws, fingers move the pointer or are ignored; the first stylus touch switches to it. Ink is drawn on the phone and fades after 0.5/1/2 s (or stays, or is hidden): the computer keeps the drawing, the phone stays clean. A bar in portrait, a rail with the options beside the pad in landscape. KDE's draw-button preferences are replaced by these four.
- Presentation: the timer is always shown; Next is the big white button (right half in landscape), Previous and the hold-to-point button beside it; full screen and end slideshow sit in the top bar, zoom in the overflow.
- Remote input: the touchpad is a bordered panel; mouse buttons use drawn icons (left or right half filled, the wheel in the accent); Keyboard and Type and send are buttons under it instead of toolbar icons.
- USB action labels are short (Mirror, Camera, Sound, Wi-Fi mirror) so they fit a small tile.

- Type and send: a large text box, "Press Enter after sending" (remembered), and Send to computer. With little height (landscape with the keyboard up) it becomes one line: the text and a round Send.
- TV remote: a round D-pad with OK in the middle; Back, Home, Speak and Close under it (beside it in landscape). Same view ids as KDE's layout.
- Run command: each row is an icon and the name, nothing else; Add is a white button.
- Find my phone: a pulsing bell in the accent, "<computer> is looking for this phone", and a big Found it.
- Send files: LocalSend's idea, not its look. File, Folder, Media (the photo picker) and Clipboard fill a selection chip; each paired, reachable computer is a card, and tapping one sends; the card shows the upload's percent (`SharePlugin.sendProgress`). There is no Receive tab: the phone always receives, and the download folder is in the plugin's settings.
- Folders: each file packet carries `relativePath` (`Trip/day1`, the picked folder's name first). The Rust desktop rebuilds it under the download folder, making each part a valid file name and dropping empty, `.` and `..` parts so nothing leaves that folder. KDE's desktop ignores the field and saves the files side by side.

Media stays as it is (ADR-034).

## ADR-038: Switching sound between the phone and the computer (issue #5)

Phone to computer stays scrcpy (`--no-video --no-window`, Android 11+). Without the cable, `mirror-audio` now goes over Wi-Fi the way `mirror-wifi` does (Wireless debugging).

Computer to phone is new (`sound.rs`). A null sink named "Phone" becomes the default output, and every playing stream is moved onto it. `parec` records its monitor as raw s16le, 48 kHz stereo (1.5 Mbit/s), and its pipe goes to the phone as one payload of unknown size (`payloadSize` -1; a non-regular file now gets -1 in the core). That uses the paired TLS payload socket, the same way files go. There is no codec: Wi-Fi carries 1.5 Mbit/s easily, and raw PCM adds no codec delay.
- Stop puts each moved stream back on the sink it came from, then the old default, then removes the sink. Restoring per stream matters: a filter's output (here "Speakers (enhanced)") would otherwise fall onto the filter's own input.
- When the payload ends (the phone app closes, the link drops), parec gets a broken pipe. A watcher sees it exit and restores the sound here; measured: within 2 s of force-stopping the app. A run killed while streaming leaves the sink behind; the next start removes it.
- Refused, with the reason shown on the phone: PulseAudio without PipeWire (untested there), and a phone that isn't reachable over Wi-Fi (otherwise the sound would go to a sink nobody hears).
- The phone plays with `AudioTrack` (low-latency mode, start threshold one 20 ms chunk on Android 12+). It drops any chunk that would leave more than 60 ms queued, so a Wi-Fi burst can't build up delay.
- The two buttons stop each other: both directions at once would loop the sound.

Latency, measured on the Galaxy S24 speaker over home Wi-Fi with the phone half off Wi-Fi: about 130 ms median (118–136 ms; a Wi-Fi hiccup reached ~200 ms). Method: a beep played into the Phone sink, logged on both sides; the phone logged when it arrived and when `AudioTimestamp` said it was heard; the clock offset came from `adb shell date` with the shortest round trip (±27 ms). Breakdown: ~35 ms from the computer to the phone, ~90 ms on the phone (≤60 ms queue plus the speaker path). Before the queue cap it was 210 ms. 130 ms is at the edge of noticeable lip-sync for video on the computer; music is fine.

Found while testing, fixed in `LanLink.kt`: when the phone is leaving a Wi-Fi network, its default network is mobile data. Its outgoing payload connection to the computer's LAN address then hangs, and because KDE connects without a timeout, the link's reader thread hangs with it (every payload, file sharing too). The payload socket is now bound to the network that carries the main link (`Network.bindSocket`), with a 10 s connect timeout. Payload sockets are also closed off the UI thread (Android refuses network writes there; it crashed the app).

## ADR-039: Sync play (issue #4)

**Removed 2026-12-21** at the owner's request: sync play is not a feature of the app. `syncplay.rs`, the phone's SyncPlay plugin and the widget's card are gone; `videourls.rs` stays for media links.

mpv plays on the computer and is the clock (`syncplay.rs`, JSON IPC socket). Its play/pause and position, read on every change and every 2 s, go to the phone with this computer's Unix time (`pos` at `at`). The phone (`SyncPlayPlugin`, Android MediaPlayer) learns the clock offset from five round trips, keeping the one with the shortest round trip, refreshed every 10 s. From that it knows where the computer is now.
- Every 500 ms it compares that with what it is playing: under 30 ms it leaves it alone; up to 500 ms it changes speed by up to ±10% (`PlaybackParams`, pitch kept); beyond that it seeks, aiming ahead by what the last seek lost.
- Its position is what is heard: `MediaPlayer.getTimestamp` counts the output latency, which with Bluetooth headphones is a few hundred ms.
- Play, pause and seek on the phone (the stock MediaController) are sent to the computer; mpv applies them, and the new state moves both.
- mpv starts paused and plays when the phone says it is ready. Commands that arrive before mpv's socket exists are queued. If the phone can't play something it tells the computer to go ahead alone.
- Links: mpv plays them through yt-dlp. The phone gets `yt-dlp -g -f b/ba --force-ipv4`'s direct address (IPv4 because sites like YouTube tie it to the asker's IP, and on one Wi-Fi the phone shares the computer's public IPv4, not its IPv6), or the link itself if yt-dlp can't resolve it.
- Local files go as a payload over the paired TLS connection; the phone plays while it arrives (a `MediaDataSource` that waits for the bytes it needs). No HTTP port is opened.
- Devices: one phone and the computer for now. The phone's Stop (in the notification) leaves; the computer keeps playing.

Measured on the S24 with a 30 fps test video: starting 150 ms off, the phone was within ±10 ms after about 2.5 s and then held within about ±30 ms, one frame (mpv reports position per frame). Pause, seek and play from either side reached the other. A YouTube link converged from 166 ms to ~21 ms within a second. The clock offset itself was not checked independently of the phone's own estimate.


## ADR-040: Phone or tablet as an extended second monitor via KRdp virtual output

Users want to extend their Linux desktop onto a phone or tablet as an independent workspace (move windows between displays, configure resolution/orientation, drag the mouse straight across), not just mirror the phone screen. On KDE Plasma 6 Wayland, `krdpserver` supports `--virtual-monitor WIDTHxHEIGHT@SCALE --mode AdditionalDisplay --plasma` natively with zero extra daemons or permission dialogs, and `kscreen-doctor` configures position, rotation and scale live.

Decision: `display.rs` manages `krdpserver` as a child process with a generated 12-character password and stable TLS certificate from `~/.local/share/krdpserver/krdp.{crt,key}` when present. Commands: `display-start`, `display-layout`, `display-stop`, and `display-status` (JSON state line). A watcher thread polls `kscreen-doctor -o` for the new `Virtual-*` output and applies the requested position (`left`, `right`, `above`, `below` relative to the primary output's logical geometry, accounting for scale and rotated axes) and orientation (`none`, `left`, `right`, `inverted`). Changing layout while connected runs `kscreen-doctor` live without dropping the session. Dropping the plugin stops `krdpserver`.

Desktop UI (`SecondMonitorPage.qml`) exposes tablet/phone resolution presets, custom width/height/scale, quality slider, orientation and position controls, copyable host/port/user/password, and a one-tap `share-url` button to send the `rdp://` link to the paired phone. Checked against `wlfreerdp` on Plasma 6.8.4 (KWin created `Virtual-1280x720@1` at `2048,0` beside `eDP-1`).


## ADR-041: Android phone as a standard Linux virtual gamepad (multiple simultaneous controllers)

Users want to turn one or more Android phones into standard Linux game controllers (on-screen analog sticks, configurable ABXY, D-pad, shoulder buttons, and analog triggers), all usable at the same time.

Decision: `gamepad.rs` handles `kdeconnect.rustconnect.gamepad` packets using `evdev::uinput::VirtualDevice`. Each phone device ID gets its own independent virtual gamepad named `Rust-connect Gamepad (<name>)` in the lowest free player slot (P1, P2, …), exposing standard Linux evdev axes (`ABS_X`, `ABS_Y`, `ABS_RX`, `ABS_RY` in `-32767..=32767`, `ABS_Z`, `ABS_RZ` triggers in `0..=255`, `ABS_HAT0X`/`ABS_HAT0Y` D-pad in `-1..=1`) and buttons (`BTN_SOUTH`/`EAST`/`WEST`/`NORTH`, `BTN_TL`/`TR`/`TL2`/`TR2`, `BTN_SELECT`, `BTN_START`, `BTN_MODE`, `BTN_THUMBL`/`THUMBR`). Disconnecting a phone, sending `close: true`, or running `ctl gamepad-disconnect <device>` destroys that controller cleanly. `ctl gamepad-list` reports all active controllers for the desktop app's Gamepads page.

On Android, `GamepadPlugin` + `GamepadActivity` (Compose, landscape immersive, true-black AMOLED matching ADR-037) tracks multi-touch pointers independently so dual sticks, triggers, D-pad, and ABXY all work simultaneously, with configurable ABXY layout (Xbox / Nintendo swap), D-pad visibility, button scale, and haptics persisted in `SharedPreferences`.


## ADR-042: The project is KLINK, version 0.1.0

The owner named the project KLINK (2026-12-21). The display name may change later; the identifiers stay `klink`.

Decision: the desktop crate, binary, relay and service are `klink`, `klink-relay` and `klink.service`; the config folder is `~/.config/klink`; the Plasma widget and Android package are `io.github.l41n_pr0t0.klink`; our own packet types are `kdeconnect.klink.*`, and the relay greeting is `KLINK-RELAY 1`. Nothing a user sees names KDE: the phone's About KDE button, KDE's bug, website and donate links, and every "KDE Connect" string except the credits line are gone or point to this repository. New certificates use OU = O = KLINK (peers read only the CN, so existing pairings keep working). `install.sh` stops the old `kdeconnect-rs` service, moves `~/.config/kdeconnect-rs` to `~/.config/klink` and removes the old widget.

Kept on purpose: the protocol's `kdeconnect.*` packet types and `kdeconnect://` URIs (both apps speak them), the Android app's `org.kde.kdeconnect` code (it is KDE's GPL code; its copyright notices and the About screen's authors are required), the generated `org/kde/...` Java stand-ins for KDE's Kotlin classes, comments naming the KDE files a part was ported from, and interop tests against a KDE desktop. Phone app: versionName 0.1.0, versionCode 1.


## ADR-043: Prebuilt desktop binaries

`install.sh` compiled KLINK on every user's machine: Rust (about 1 GB), a C compiler and minutes of CPU. Decision: pushing a `v*` tag runs `.github/workflows/release.yml`, which tests and builds `desktop/klink` on Ubuntu 22.04 (glibc 2.35; the binaries need only glibc) with `scripts/build-release.sh`, and attaches `klink-x86_64-linux.tar.gz` (binaries, widget, icon, launcher) and its `.sha256` to the release. On x86_64 the installer downloads the latest release, checks the checksum and that `klink --help` runs, and installs it; it builds from source when there is no release, on other CPUs, on an older C library, or with `KLINK_FROM_SOURCE=1`, `KLINK_REPO` or `KLINK_BRANCH`. Build tools are installed only for a source build.


## ADR-044: An independent phone app on the shared Rust core

The phone app is KDE Connect Android 1.37.6 plus an 8,500-line patch, so every upstream change means re-applying the patch, and the app is KDE's code. The owner wants an app that is entirely ours.

Decision: a new app in `phone/` (Kotlin, Jetpack Compose, our own code only; `phone/core` is the JNI bridge) runs the same Rust core as the desktop (`desktop/klink`, built for Android without the Linux-only plugins; it already compiles for arm64). The core runs in a foreground service and the UI talks to it over its control socket with the same command and event lines the desktop widget uses; Android-only work (battery, notifications, SMS, contacts, calls, clipboard, media sessions, sensors) is Kotlin that feeds those commands. It installs as `io.github.l41n_pr0t0.klink.dev` beside the current app until it has every feature, then takes over `io.github.l41n_pr0t0.klink` and the KDE-based patch is deleted.

Phases, one at a time, each tested on a phone before the next:
1. Foundation: shared start-up (`klink::serve`), JNI bridge, service, Devices list, pairing with the verification key, device page, Ping.
2. Everyday: battery, clipboard, Send and receive files and folders, notifications to the computer, Find my phone.
3. Control: Remote input, Type and send, Presentation, Drawing tablet, Game controller, TV remote, Run command with biometrics.
4. Phone data: SMS and contacts, calls, network signal.
5. Media and screen: media screen with lyrics, volume, sound either way, mirroring setup (Wireless debugging), USB actions.
6. Take over the package id, delete `android/` (the patch, its build script and the branding copy step); then replace the `protocol/` crates (machine ports of KDE's Kotlin) with our own packet code, so nothing in the project derives from KDE's source.
7. UI (added 2026-12-21 at the user's request): mock-ups of every page for approval, then the phone app's look and the PC app (the PC app is in poor shape: rename this computer, drop PC-useless features such as Lock/Unlock). First find out why the current UI differs from the design the user approved.

## ADR-045: Our own packet code (`protocol/klink-protocol`)

Phase 6 of ADR-044. The five `protocol/*-rs` crates were machine ports of KDE Connect Android's Kotlin, down to kotlinx.serialization's lenient JSON parser. They are replaced by one crate of our own, `protocol/klink-protocol`, with modules `packet` (the wire format, on `serde_json` with `preserve_order` and `arbitrary_precision`), `identity` (identity packet, device names and ids, the 6-digit pairing key), `share`, `sftp` and `phone`.

`tests/recorded.rs` replays the 56,000 cases recorded from the Kotlin code. Each gives the same answer or falls in a named difference, which the test counts:
- Invalid JSON is rejected (Kotlin read `{"k":abc}`, `NaN`, `0x10`, `007`, `+5`). Real peers send valid JSON.
- Nesting up to 128 levels is read (Kotlin: 64); numbers past f64 are kept as written; the `id` field is not read.
- Java-only spellings are not numbers: hex floats, `1f`, `1.5d`, non-ASCII digits; `ſ` does not match `s`.
- Exponents read back as `1e+3`; a name or file name cut to its limit never splits an emoji.
- Connectivity reports list SIMs by subscription id (Kotlin: Java's HashMap order); SFTP paths come back normalized.
- Not carried over, as KLINK does not use them: notification conversations, icons, blocked contents and the alert-once flag, the notification key and MD5 icon checksum helpers, and `networkTypeToString`. Pairing keys were recorded before KLINK's 6-digit key, so the test compares the SHA-256 they come from.

Tested on the user's phone with the new code on both sides: reconnecting on a saved pairing, a fresh pairing (both screens showed the same key), ping both ways, a 300 KB file to the phone (checksum matched).


## ADR-046: The phone app gets the approved look (phase 7 part 1)

Why the new app did not look approved: phases 1-5 of ADR-044 rebuilt the features on a five-colour placeholder palette; the approved designs (ADR-037's device page and screens, the Settings mock-up, the Big key pairing and the home card) lived only in the KDE-based app's Kotlin patch, deleted in phase 6, and no phase carried them over.

Decision: the screens follow those designs again, in Compose; no new mock-ups were needed, as every screen already had an approved one.
- `Look.kt`: the theme (System, Light, Dark, Black; Black by default), the accent colour (the logo sheet's five K colours or any colour, light shade on dark screens and mid shade on light ones), the app icon (one `activity-alias` per icon of `phone/branding`, which is now a resource folder; switching asks first, as Android closes the app), line icons drawn from the mock-ups' SVG paths, and the shared buttons. Colours are read while drawing, so a change redraws every open screen.
- Home: one card per paired computer with ⋮ → Unpair; nearby computers below with Pair; "Keep both on the same Wi-Fi" only while no paired computer is reachable. Settings is the gear.
- Pairing: the Big key (two lines of three digits), round ✕ and accent ✓; when the other side has to accept, a ring pulses where ✓ would be.
- Device page, Send, Remote input, Type and send, Presentation (timer with Pause and Reset), Drawing tablet (Finger/Pen, ink that fades after 0.5/1/2 s, stays or is hidden; the first stylus touch switches to Pen; full screen), TV remote (Speak types what Android's speech recognition heard), Run command (+ opens the computer's command settings) and Find my phone (its own screen, over the lock screen) as in ADR-037. Send counts files sent: the core reports each file, not bytes.
- Settings: Theme, App icon, Accent colour, Name, Add device by IP (saved addresses are connected whenever the core starts), About. The name is in `device.json`, which the core reads at start, so saving it restarts the app.
- Start-up animation: Android's splash on black, then the chosen icon's mark as a blurred glow pulling into focus (about 1.1 s; skipped when animations are off).

Left out of the Settings mock-up, as nothing behind them exists yet: persistent notification, trusted networks, Bluetooth, the plugin tile grid (the core has no way to turn a plugin off) and Export logs. Presentation's zoom is not offered.

## ADR-047: The desktop panel after the phone's new look (phase 7 part 2)

The panel (`desktop/widget`) already had its phase 7 look (commit 0666d58: black, accent presets, Pairing, About, rename this computer). Part 2 is what the phone's changes asked of it:
- The phone's + on Run command (`run-setup`) opens the panel as a window (`plasmawindowed`, which keeps one instance) and, as the panel only polls, `command-list` hands the request over once; the panel goes to Settings with the add-command form open and focused. Adding commands stays on the computer, as a phone that could add one could run anything here.
- Commands can be deleted from the phone (long press → Delete, `run-remove` → `removeCommand`).
- No status dot before "Connected": the user asked for it gone on the phone, and the panel follows.
Shortcut: "Stop PC ring" and "Unmount files" stay visible, as the panel cannot see whether the computer rings or the files are mounted.

## ADR-048: The service on Windows, offering only what works there

`desktop/klink` builds for Windows (`cargo build --target x86_64-pc-windows-gnu`, MinGW on Fedora). What a computer can do is the plugin list in `more::all`; its capabilities go to the phone, which hides any feature they leave out (`features::missing`, commit 8a8a46d). So Linux keeps every feature, and Windows announces only what it has:
- On Windows: pairing, ping, battery, clipboard (arboard), share, the computer's files over SFTP, notifications, SMS, contacts, calls, find my phone (PowerShell plays `Ring01.wav`), Run command (`cmd /C`; Lock with `LockWorkStation`, no Unlock, as Windows lets no program unlock it), remote input and presentation (SendInput through enigo), mirror and camera (scrcpy and adb, both have Windows builds).
- Left out on Windows, as each needs a Windows-only part of its own: drawing (the ink overlay is X11/Wayland), media (MPRIS; Windows has GlobalSystemMediaTransportControls), sound (PulseAudio; WASAPI loopback), browsing the phone's files (sshfs), gamepad (uinput; needs a driver), second display (krdpserver), Bluetooth (BlueZ). The presenter's laser pointer has no overlay either: slides change, the dot does not show.
- Control connection: loopback TCP, as a std named pipe serialises reads and writes on one handle and the Knit window forbids unsafe code. `%LOCALAPPDATA%\klink\control` (readable only by the user) holds the port and a random token; a client's first line must be the token. The service always listens there on Windows, as no service manager passes `--control`.
- Config in `%APPDATA%\klink`. The Knit window leaves the Drawing tile out on Windows (`Feature::here`).
Tests: `features::windows` pins the Windows missing list, `control::windows_tests` the token check, `input` that every special key maps to a Windows key; they run under Wine.

## ADR-049: Windows install and media keys

- `install.ps1` (as the user): `%LOCALAPPDATA%\Programs\Knit` from the release's `knit-x86_64-windows.zip` (cross-built with MinGW by `scripts/build-windows.sh`, checksum checked), scrcpy's own Windows build (pinned, checksum checked) in its `scrcpy` folder, a Start menu entry, a start at sign-in (`knit.exe --start-service`), and inbound rules for `klink.exe` on 1714-1764 TCP and UDP (one administrator prompt). `uninstall.ps1` undoes it and keeps `%APPDATA%\klink`.
- `knit.exe` is a windowed program (no console) and starts `klink.exe` hidden when the control port does not answer; `klink` uses `scrcpy\scrcpy.exe` and `scrcpy\adb.exe` beside it when they are there.
- Media on Windows (`winmedia.rs`): one player, "Windows", whose actions press VK_MEDIA_* keys through SendInput. Titles, cover art and volume need GlobalSystemMediaTransportControls and the audio endpoint API (WinRT/COM): left for later.

## ADR-050: Languages and failure codes

- The core reports failures as a stable code plus an English detail (`failure.rs`, `CODES`); the phone turns the code into a sentence in its language (`Failures.kt`). `TextsTest` keeps the two lists the same.
- Phone text is in Android's own string resources. The language is chosen in Settings, and once on a new install before anything else; System default is first and a language without a translation shows English. The choice is Android's own per-app language on 13 and later (so the two always agree) and AppCompat's stored copy below, which is why the activities are AppCompat ones. Text made outside an activity goes through `localized()`.
- Arabic, Hebrew and Urdu mirror the lists and settings. The control screens (touchpad, gamepad, TV remote, presentation, drawing, media) stay left to right (`Themed(controls = true)`), as their left and right stand for the computer's.
- Translations are AI drafts until a native speaker has reviewed them. The desktop window and the panel are still in English.

## ADR-051: Clipboard pictures and history

- `clips.rs` keeps the history: 50 entries, 10 of them pictures, in the config folder. Both sides merge their lists by time; a deletion is remembered, so it does not come back from the other side.
- Pictures travel as PNG in a payload (`kdeconnect.klink.clipboard.image`), 32 MB at most, only to devices that announce it.
- On Linux the computer watches its own clipboard (`wl-paste --watch`, or XFIXES on X11), so a copy goes out by itself. What a password manager marks is neither sent nor noted.
- On Windows `watch` reads the system's count of clipboard changes every 300 ms (ADR-055).

## ADR-052: Folder sync

- `sync.rs`, the same code on both sides. Each file has a version vector, so "changed there" and "changed on both" are told apart without trusting the clocks. On a conflict the newer file keeps the name and the older one is kept beside it.
- Nothing is deleted outright: replaced and deleted files go to `.knit-sync/trash/<day>` for 30 days. A folder without its marker file is not read as empty, so an unmounted card deletes nothing.
- Changes are found by scanning (5 s on the computer, 60 s on the phone), not by inotify: shared storage on Android reports changes unreliably, and one way is enough.
- The folder's place and direction (both, send, backup) are set per side; the computer never takes a path from the phone.
- A file whose connection fails is asked for again at once, up to three times.

## ADR-053: The phone as an extra screen, and the camera over Wi-Fi

- The desktop portal makes the screen (RemoteDesktop with a virtual ScreenCast source), so the user allows it once and it works without KDE-only code. The picture goes PipeWire → `gst-launch-1.0` → H.264 → the paired TLS connection → `MediaCodec`. The first encoder that runs is used: VA-API, NVENC, x264, OpenH264.
- `krdpserver` was not used: it needs its own login and an RDP app on the phone.
- The finger is sent as a mouse, not as a touch screen. Plasma's portal leaves out the extra screen's position for touches, so they land on the main screen, and it refuses a position that would make up for it. Plasma also counts smooth scrolling the other way round.
- `keepalive-time` repeats the last frame, as PipeWire sends nothing while the screen is still.
- The camera uses the cable when there is one, else adb over Wi-Fi as the mirror does. It feeds a webcam device only when one named "Knit Camera" exists, so it never writes to a camera another program made.

## ADR-054: The rest of the features on Windows

Replaces the "left out" list of ADR-048 and the media keys of ADR-049. Only the second display stays Linux only: Windows needs a signed virtual display driver for it.

- `desktop/klink-win` holds the raw Windows calls behind safe functions, and is the only crate with unsafe code; `klink` still forbids it. Overlay: a layered, click-through, topmost window over the primary monitor (`UpdateLayeredWindow`), fed the same frames as the X11 one. Screenshots: GDI. Sound and volume: WASAPI.
- Sound to the phone captures the default output (loopback). "Phone only" mutes that output meanwhile, which loopback does not hear; a note in the temporary folder lets the next start unmute it if Knit was killed. With "both", this computer plays ahead of the phone by the phone's buffering. The PCM goes through a named pipe, as the core sends and saves payloads by path.
- Media (`winmedia.rs`): the system media sessions, polled every second, behind the same events and controls as MPRIS. Volume: every active output; the default one cannot be changed (no public call).
- Bluetooth (`winbluetooth.rs`): WinRT RFCOMM, with the links of `bluetooth.rs`.
- Gamepad: a virtual Xbox 360 controller through ViGEmBus, announced only when that driver is there at start. Browsing the phone's files: SSHFS-Win, as a drive. Both are the user's to install; `install.ps1` says how and installs no driver.
- Tray (`wintray.rs`): `knit --tray`, which the sign-in shortcut now runs, starts the service too.
Checked under Wine: the unit tests, `e2e/windows.sh` (pairing, drawing, saving the board), playing and capturing sound. Not checked anywhere yet: see `docs/NEXT.md`.

## ADR-055: Fixes from the first test on a Windows PC

Found on Windows 11 26H2, where Wine had shown nothing wrong:

- Run command: `cmd` does not know the `\"` that Rust writes for a quote, so Lock and Ping did nothing. The line now goes to `cmd /D /S /C "<line>"` as it is (`raw_arg`).
- Clipboard: `clips::watch` notices copies on Windows, text and pictures. Knit's own copies are told apart by the change count taken right after them, as a picture comes back in another encoding and would otherwise go round between the devices. What a password manager marks (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory` or `CanUploadToCloudClipboard` of 0) is left alone.
- Notifications: calls, Find my phone, pairing requests and the phone's notifications are Windows toasts (`wintoast.rs`), sent under the id `io.github.l41n_pr0t0.klink`, which is registered in the user's registry at the first one.
- Folders: Pictures and Downloads are asked from Windows, as OneDrive or the user may have moved them.
- A missing adb says what to do instead of "program not found".

## ADR-056: What the first day with a phone on Windows showed

- **Every computer has its own state on the phone.** The phone app kept one "can mirror" answer, one list of volumes and one of players for all computers, so a computer without adb hid Mirror and Camera on every other one, and any computer that left cleared them. They are now kept per device (`MediaScreen.kt`). The sound that plays here belongs to one computer at a time; choosing another gives the first its sound back.
- **Stop ringing on the computer.** `ringing yes` and `ringing no` now also come as events, when a ring starts and ends. See ADR-057 for the screen; both trays have the entry.
- **Both, with the phone's own sound.** Both only spread the computer's sound. Now the phone also sends its own (Android's capture, asked for each time) into the computer's output, whose sound comes back to the phone, so both play it in the timing Both already had, with no change on the computer. The phone's media stream is muted meanwhile, as it would play ahead; what comes back plays as an alarm, which that mute and the capture leave out, on the output media uses and turned down to the media volume. The user's alarm volume is not touched, so a low one also limits this. If the capture is refused or ends, or before Android 10, Both plays the computer's sound only. Cost: the phone's own sound is late by the way there and back, so a video on the phone runs ahead of it.
- **Pop-ups in the corner on Windows** need a Start menu entry that carries the program's id; with only the registry key they went to the notification list unseen. klink makes the entry at its start, or adds the id to the one `install.ps1` made (`klink-win/src/shortcut.rs`).

## ADR-057: The computer rings with the phone's screen

When a phone rings the computer, Knit shows the phone's own ringing screen (`Find.kt`): who is looking, a pulsing bell, **Found it** (`knit/src/ring.rs`). An open window turns into it and comes to the front. With no window open, the tray (Windows and Linux) starts `knit --ring`, a small window above the others that goes when the ringing ends; closing it stops the ring. An open window holds a lock on `window.lock` in its settings folder, which is how the tray knows. The service's answer to `ringing` also names the device (`ringing-for`), for a window that opened after the ring began. The Plasma widget keeps its own.

## ADR-058: Groups of devices on the phone's home

- The user names the groups and drags devices into them, instead of a fixed filter by phone, Windows and Linux: a group can be a system, but also a place or a purpose. A device can be in several.
- Home opens on All, the list as it was. Groups are kept on the phone (`Groups.kt`), by device id, so a renamed computer stays in its groups; so does one that is unpaired and paired again.
- Dragging starts with a hold, as a tap opens the device. ⋮ › Groups does the same without dragging, for screen readers too.

## ADR-059: One page in the Knit window, and picking from the clipboard

- **No side panel.** What it held was not found, Ring above all. The window is one page: devices, what to send, features, clipboard, commands, synced folders. What only the cable can do shows only with a cable.
- **System dialogs** come from the `rfd` crate (Windows' own, the desktop portal on Linux with zenity behind it) instead of a PowerShell line, kdialog and zenity: several files at once, in front of the window. Dropping files works on Windows and X11; the window library does not take drops on Wayland, so the hint is left out there.
- **`clip-send <device> <key | "text" | png file>`** puts one thing on one device's clipboard, again if it was sent before, and leaves this side's clipboard alone. `clip` and `clip-image` go to every device and skip what is current, which is wrong for something the user picked.
- **On the phone** the Clipboard tile opens the list instead of sending at once. Android gives an app only the newest copy, so the list is that one, a picture from the gallery, and Knit's history. Pictures are turned upright and are at most 3000 pixels a side.
- **Folder sync** moved into Send files on the phone.

## ADR-060: Unlocking Windows from the phone

Windows opens a locked screen only for the account's password, given to it by a credential provider: a DLL that LogonUI loads as SYSTEM. This replaces "Windows lets no program unlock it" of ADR-048.

- **The password lives on the phone or nowhere** (the user's design). The first Unlock asks for it; then, per computer, it is typed each time or kept behind a fingerprint or face. The computer uses it once and wipes it. A kept one is AES-GCM under an Android Keystore key that needs a strong biometric for each use, not the PIN, and dies when a biometric is added; the file is in `noBackupFilesDir`. No screen can show it (`Unlock.kt`). It is kept only once Windows has accepted it.
- **`desktop/klink-unlock`** (`knit_unlock.dll`) shows nothing on the lock screen until a password comes, then offers one credential with automatic sign-in and takes it back. It is a crate of its own, with unsafe code, and may not panic: that would take LogonUI down. The packing follows Microsoft's V2 sample: KERB_INTERACTIVE_UNLOCK_LOGON for local and domain accounts, CredPackAuthenticationBuffer for Microsoft and Entra ones.
- **The pipe** `knit-unlock-<session>` is made by the DLL, one instance, open to SYSTEM and the locked user, not over the network. klink checks that SYSTEM owns it before it writes, or any program could make it first and collect the password.
- **Off by default.** `klink unlock on` (the switch in the Knit window) asks for administrator rights, copies the DLL to `Program Files\Knit`, where only administrators can change what SYSTEM will run, and registers it. `off` undoes all of it. The phone shows Unlock for Windows computers and says so when it is off.
- **Wrong passwords:** three in a row and klink takes none for 15 minutes, as Windows locks the account after ten. LogonUI shows an OK message after a wrong one and accepts nothing until it is closed, so the DLL presses Enter.
- **Never printed:** the packet is left out of `KLINK_LOG_PACKETS`, and no event or usage error repeats it. It is not sent over Bluetooth, which has no TLS here, and not queued for a computer that is away.
- **Tested** by `.github/workflows/windows-unlock.yml` on GitHub's Windows Server 2022 and 2025 machines, which lock their real screen and open it again (`e2e/unlock.ps1`): right and wrong passwords, repeated rounds, a pipe made by another program, and turning it off. Not covered there: Windows 10 and 11, Microsoft accounts, the switch in the Knit window, the installer, and the phone's screens.

## ADR-061: `knit` is the terminal command

- `knit devices`, `knit mirror` and every other command do what `klink ctl <command>` does; `knit` alone still opens the window. `klink`, `klink ctl` and the ids stay, as the service, the Plasma widget and people's own scripts use them.
- **How:** the window's program looks at its first word before anything else. An option (`--tray`, `--ring`) or nothing is for the window; the rest runs `klink` beside it (`desktop/knit/src/cli.rs`).
- **On Windows** `knit.exe` has no console, so a terminal shows nothing it prints. A small console program of the same name, `bin\knit.exe` (`src/bin/knit-cli.rs`), runs the commands and opens the window without one. `install.ps1` puts only `bin` on the user's PATH; `uninstall.ps1` takes it off. A `.cmd` file would be simpler, but cmd reads `&` in a web address as the end of the command.
- The release before this has no commands in `knit`: the installers look for them before they suggest any.

## ADR-062: One service per user, and a window that looks for devices

- **A second klink on the same `--control` path does not start** (a lock file beside it, taken before anything else). `install.ps1` opens the tray and the window at the same moment, and each started a service. The two split the network ports, the phone connected to one and the window talked to the other, so nothing nearby showed up.
- **The window asks for a new look every 10 seconds** while no device is reachable. Without a paired device it shows only what pairing needs.
- **`knit.exe` carries the logo** (`build.rs`, windres from MinGW). Shortcuts, search and the task bar take it from there. `assets/knit.ico` is `klink.svg` on a rounded tile, 16 to 256 pixels.

## ADR-063: Devices on the left, and the window's appearance

- **The list on the left** holds devices only, paired and nearby, with this computer at its foot (the user's pick of three designs). It replaces the one page of ADR-059: what belongs to one device is on its page, what belongs to the computer (name, commands, unlocking) is in the settings. Without a device there is only what pairing needs. A new pair opens its page at once.
- **One Mirror tile:** the cable when there is one, else Wi-Fi. The drawing tablet and second monitor start on the phone and have a tile only while they run.
- **A program on this same computer**, such as KDE Connect, is a device to klink but nothing to pair with: `devices` marks it `here=true` and the window leaves it out. The line also has the device's `type`.
- **Looking for devices** by itself only while none is in use, or on the page that adds one: a new announcement makes some peers connect again. Else the button does it.
- **Appearance** has the phone app's themes and colours (`look.rs`), kept in `look.json` by the window; AMOLED black with Barbie Pink stays the default.
- **No QR code** for the app until the phone app can read codes; links to the releases instead.
- **A new computer name** needs the service to start again. The window does that on Windows; systemd does on Linux.

## ADR-064: Updates are looked for only when asked

- **A button, nothing else.** The phone's Settings and the window's settings have **Check for updates**. Knit never looks by itself, and never downloads or installs: a newer version opens its page on GitHub. (Installing: see ADR-070.)
- It asks GitHub for the latest release and compares version numbers. The window does it with `curl`, which Windows has and `install.sh` needs, instead of an HTTP library.
- **Windows previews** share one version number, so a published one also carries its commit (`KNIT_COMMIT`), and the pre-release's text names the commit it was built from. Previews from before this cannot tell and say "Up to date" until a release with a higher number.

## ADR-065: The installers' loading line

- `install.ps1` and `install.sh` show a wire in Knit's pink that lights up as far as the install has come, and under it the step and a percentage that glitches now and then. During the downloads and at the end someone seems to take the step's text over and type their own (`$Takeovers`, `takeover`); never over the firewall's "Press Yes". Downloads are read piece by piece, so it moves with the bytes that arrive. It erases itself.
- In `install.ps1` it is C# inside the script, compiled by `Add-Type`, because PowerShell waits for each step and could not draw meanwhile. C# 5 only: Windows PowerShell 5.1 compiles it.
- Plain lines instead when the terminal has no colour, is under 60 columns, sends its output elsewhere, has `NO_COLOR`, or when compiling fails. The line never stops an install.
- Before the administrator prompt for the firewall, a Windows notification and the line say to press Yes, three seconds ahead. An administrator window gets no prompt, so it gets neither.
- A scrcpy with its adb that is already on the computer (PATH, winget, Scoop), 3.0 or newer, is copied into Knit's folder instead of downloading one. A copy, as klink prefers the folder beside it, and the other one may be moved or removed.
- In `install.sh` it is awk, which every supported distro has. All other output goes to `~/.local/share/klink/install.log`; warnings come after the line, and a failed install shows the end of the log. Before sudo asks for a password the line goes away, and comes back after it. Plain lines as before without a terminal, UTF-8 or colour. Whether it is UTF-8 is asked with `locale charmap`: `en_IN` is, and does not say so. It also no longer installs the distro's scrcpy or adb over one that is there already.
- **Knit never runs as administrator.** Installed from an administrator window, it used to, and then a normal window could neither see nor stop it, so the next update failed. Now the desktop (explorer.exe) starts it there. One that still runs so is noticed by its locked files, and closed after a permission prompt; `uninstall.ps1` does the same.
- **Downloads with Windows' own curl.** One of GitHub's four download addresses did not answer on a real PC, and .NET waited 21 seconds for it before each file, at 0%. curl goes to the next address after 4 seconds at most (current versions: under half a second), and takes the checksum and the zip in one go. Without curl, or when it fails, .NET downloads as before.
- **A smaller zip.** `build-windows.sh` builds with fat LTO and one codegen unit: 11 MB instead of 31, mostly as MinGW otherwise kept unused Windows bindings in each program.

## ADR-066: The phone's photos and wallpaper in the Knit window

- **The computer asks, the phone app answers** (`kdeconnect.klink.photos.request` and `kdeconnect.klink.photos`, `photos.rs` and `Photos.kt`). SFTP shows the same files, but making small pictures there means copying each original first; Android has them ready.
- **A page is 30 small JPEGs in one payload**, one after the other, with their lengths in the packet: a connection per picture would be slow. The next page starts after the last photo's date and id, so a new photo moves nothing. A large view is at most 2048 pixels; the original goes as an ordinary shared file, only on **Save**.
- **Wallpaper:** Android 13 and later give the real one only to apps with All files access, and silently the default one to others, so without that access the phone sends none. The picture's hash is its key: it travels only when it changed. The user can choose another picture, or none, per computer.
- **On the computer** they are in `photos/<device>` in the config folder, readable only by the user. Small pictures go when the service starts or after a day, the wallpaper when the phone stops sharing it or is unpaired.
- **Readable on any picture:** the wallpaper is mixed 28 to 72 into the window's own colour (14 to 86 in the light theme, which a dark picture turns grey), and faint text over it uses the stronger shade. A test checks 4.5:1 against the brightest and darkest pixels in every theme.
- **A permission besides All files access:** Android refuses the wallpaper to an app without `READ_MEDIA_IMAGES`, even with All files access. The phone asks for it under **Review** on the computer's page.

## ADR-067: The computer's files on the phone

- **The phone asks, the computer answers** (`kdeconnect.klink.files.request` and `kdeconnect.klink.files`, `files.rs` and `ComputerFiles.kt`): the list of a folder, or one file, which then travels as an ordinary shared file to the phone's Downloads. SFTP the other way round would need a server on the computer and a client in the app, for the same screen.
- **Only the home folder, and nothing hidden in it:** no `..`, no absolute path, no name with a leading dot (on Windows also what has the hidden or system attribute), and no link that leads out of it or to something hidden. So `.ssh`, `.config` and `AppData` stay closed. The computer checks this, not the phone. Other drives are not reachable.
- **Read only:** the phone cannot change, delete or upload through this. Sending a file is what Share is for.
- **On by default, a switch per device:** a paired phone can already type and run commands here, so this opens nothing new to it. **⋯ › Can open this computer's files** in the Knit window turns it off for that device, and its phone no longer shows the button.
- A list stops at 2000 names and says so.

## ADR-068: The Knit window: clean rows over the phone's wallpaper

- **One look, picked by the user from a mock-up,** the same on Windows and Linux. It replaces the pills, tiles and large cards of ADR-063 and the photo strip of ADR-066.
- **The device's page has four tabs:** Overview (Send, Use), Photos, Clipboard and Folders. Rows of one height with one button each, in cards that let the wallpaper through; what is used rarely is under **⋯**.
- **The wallpaper is behind the whole window,** not only the list, softened as in ADR-066.
- **Photos** are under their day, by the phone's clock, with All, Camera and Screenshots; the corner box chooses several to save at once.

## ADR-069: A folder of your own for received files

- **One folder per machine, not per device,** in the settings of the window and of the phone app. `downloads-set <folder>|default` does the same in a terminal.
- **It falls back, and says so:** a folder that is gone or cannot be written to (a drive that is not plugged in) is not made again. The file goes to Downloads, a notification names both folders, and the next file tries the chosen one again. On the computer many files at once give one notification a minute.
- **On the phone the folder comes from Android's own picker** (a document tree), which takes no permission and also gives memory cards. The core still writes into the app's folder first; the app moves the file from there.

## ADR-070: Updating inside the app

Replaces "never downloads or installs" of ADR-064. Knit still looks only when asked, and installs only when the button is pressed.

- **Android:** the APK of the latest release goes straight into Android's installer. Knit checks it against the SHA-256 GitHub lists, takes only files from its own releases, and Android accepts only the same signature. It needs `REQUEST_INSTALL_PACKAGES`; Android asks the user once to allow it and before every update. `MY_PACKAGE_REPLACED` starts the service again. Without a checksum or an APK in the release, the button opens the release's page as before.
- **Linux and Windows:** the button runs `install.sh` or `install.ps1` from `main`, the same as the line in the README, pointed at the release that was found. They check the download, replace the programs and restart the service. On Linux the window closes and the new one opens; on Windows the installer has its own window, as it may need the administrator prompt.
- **Only where the installer put Knit:** Nix, a build from source elsewhere, and other processors than x86_64 get the page.
