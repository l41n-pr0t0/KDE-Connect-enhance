# Port map

Goal: a Rust KDE Connect protocol core and CLI client, wire-compatible with the Android app
(see DECISIONS.md, ADR-001 to ADR-010). The Android UI stays in Kotlin.

## Units

| Wave | Unit | Original | State |
| --- | --- | --- | --- |
| 1 | NetworkPacket (`rust/api-rs`, kotlinx codec in `src/port/kjson/`) | `NetworkPacket.kt`, kotlinx-serialization-json 1.13 | done: gate passed; 39,480/39,483 cases match, 3 accepted (ADR-009) |
| 1 | Identity, device name, pairing key (`rust/identityapi-rs`) | `DeviceInfo.kt`, `helpers/DeviceHelper.kt`, `PairingHandler.kt` companion | 6,866/6,867 cases match; gate waits on accepting 1 lone-surrogate case |
| 1 | LAN discovery and links (`rust/kdeconnect-rs/src/lan.rs`) | `backends/lan/LanLinkProvider.kt`, `LanLink.kt` | done: ported by reading (ADR-010), E2E with desktop 23.08 and Rust-to-Rust v8 |
| 1 | TLS and pairing (`tls.rs`, `config.rs`, `pairing.rs`) | `PairingHandler.kt`, `helpers/security/SslHelper.kt`, `DeviceHelper.kt` | done: state machine unit-tested; pairing both ways E2E |
| 1 | Ping, battery, clipboard plugins (`plugins.rs`) | `plugins/ping`, `plugins/battery`, `plugins/clipboard` | done: unit-tested and E2E |
| 1 | CLI client (`core.rs`, `main.rs`) | parts of `Device.kt` | done |

## Out of scope

Android UI, notifications, SMS/MMS, telephony, SFTP over SAF, MPRIS media session, Bluetooth backend.

## How to check a unit

```sh
source scripts/env.sh
rust-anything diff rust/api-rs
rust-anything gate rust/api-rs
```
