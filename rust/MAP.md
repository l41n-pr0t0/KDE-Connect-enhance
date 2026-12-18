# Port map

Goal: a Rust KDE Connect protocol core and CLI client, wire-compatible with the Android app
(see DECISIONS.md, ADR-001 to ADR-007). The Android UI stays in Kotlin.

## Units

| Wave | Unit | Original | State |
| --- | --- | --- | --- |
| 1 | NetworkPacket (`rust/api-rs`, kotlinx codec in `src/port/kjson/`) | `NetworkPacket.kt`, kotlinx-serialization-json 1.13 | done: gate passed; 39,480/39,483 cases match, 3 accepted (ADR-009) |
| 1 | Identity, device name, pairing key (`rust/identityapi-rs`) | `DeviceInfo.kt`, `helpers/DeviceHelper.kt`, `PairingHandler.kt` companion | 6,866/6,867 cases match; gate waits on accepting 1 lone-surrogate case |
| 1 | LAN discovery | `backends/lan/LanLinkProvider.kt` | open |
| 1 | TLS pairing | `PairingHandler.kt`, `helpers/security/SslHelper.kt` | open |
| 1 | Ping, battery, clipboard plugins | `plugins/ping`, `plugins/battery`, `plugins/clipboard` | open |
| 1 | CLI client | new | open |

## Out of scope

Android UI, notifications, SMS/MMS, telephony, SFTP over SAF, MPRIS media session, Bluetooth backend.

## How to check a unit

```sh
source scripts/env.sh
rust-anything diff rust/api-rs
rust-anything gate rust/api-rs
```
