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
| Identity, device name filter, pairing verification key | 6,867 | 6,866 (1 lone-surrogate case) |

## Reproduce

```sh
cargo install --git https://github.com/erkamyaman/rust-anything   # 6.2 or later
source scripts/env.sh                                             # kotlinc 2.5 and a JDK 21 on PATH
rust-anything build rust/api-rs && rust-anything diff rust/api-rs
```

Licensed like KDE Connect: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL.
