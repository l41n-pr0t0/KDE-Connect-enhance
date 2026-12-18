# KDE Connect Enhanced: KDE Connect in Rust

An experiment: how far can [rust-anything](https://github.com/erkamyaman/rust-anything) take
[KDE Connect Android](https://invent.kde.org/network/kdeconnect-android) to Rust?

- `src/main/kotlin/` holds the original Kotlin sources this port is checked against, copied
  unchanged from kdeconnect-android, plus data-only facades under `api/` (see `rust/DECISIONS.md`).
- `rust/` holds the Rust crates, the recordings (`cases.jsonl`) and the port's plan (`rust/MAP.md`).

## Status

| Unit | Recorded cases | Rust matches |
| --- | ---: | ---: |
| NetworkPacket + kotlinx JSON codec | 39,483 | 39,480 (3 lone-surrogate cases differ by design), gate passed |
| Identity, device name filter, pairing verification key | 6,867 | 6,866 (1 lone-surrogate case accepted), gate passed |
| Share: received file names, share packet rules | 1,848 | 1,809 (39 lone-surrogate cases accepted), gate passed |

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
nothing outside them is served. A device can be named by a unique prefix of its id. Events
(`connected`, `pair-request … key=…`, `paired`, `ping`, `clipboard`, `battery`, …) come out on
stdout, one per line.

## Reproduce

```sh
cargo install --git https://github.com/erkamyaman/rust-anything   # 6.2 or later
source scripts/env.sh                                             # kotlinc 2.5 and a JDK 21 on PATH
rust-anything build rust/api-rs && rust-anything diff rust/api-rs
```

Licensed like KDE Connect: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL.
