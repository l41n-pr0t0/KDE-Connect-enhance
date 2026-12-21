# Port map

Goal: a Rust KDE Connect protocol core and CLI client, wire-compatible with the Android app
(see DECISIONS.md, ADR-001 to ADR-018). The Android UI stays in Kotlin.

## Units

| Wave | Unit | Original | State |
| --- | --- | --- | --- |
| 1 | NetworkPacket (`protocol/api-rs`, kotlinx codec in `src/port/kjson/`) | `NetworkPacket.kt`, kotlinx-serialization-json 1.13 | done: gate passed; 39,480/39,483 cases match, 3 accepted (ADR-009) |
| 1 | Identity, device name, pairing key (`protocol/identityapi-rs`) | `DeviceInfo.kt`, `helpers/DeviceHelper.kt`, `PairingHandler.kt` companion | done: gate passed; 6,866/6,867 cases match, 1 accepted (ADR-011) |
| 1 | LAN discovery and links (`desktop/klink/src/lan.rs`) | `backends/lan/LanLinkProvider.kt`, `LanLink.kt` | done: ported by reading (ADR-010), E2E with desktop 23.08 and Rust-to-Rust v8 |
| 1 | TLS and pairing (`tls.rs`, `config.rs`, `pairing.rs`) | `PairingHandler.kt`, `helpers/security/SslHelper.kt`, `DeviceHelper.kt` | done: state machine unit-tested; pairing both ways E2E |
| 1 | Ping, battery, clipboard plugins (`plugins.rs`) | `plugins/ping`, `plugins/battery`, `plugins/clipboard` | done: unit-tested and E2E |
| 1 | CLI client (`core.rs`, `main.rs`) | parts of `Device.kt` | done |
| 2 | Share file names and receive rules (`protocol/shareapi-rs`) | `helpers/FilesHelper.kt`, `plugins/share/SharePlugin.kt` | done: gate passed; 1,809/1,848 cases match, 39 accepted (ADR-012) |
| 2 | Payload transfers (`lan.rs`) | `backends/lan/LanLink.kt` | done: ported by reading, E2E both ways |
| 2 | Share plugin (`share.rs`) | `plugins/share/` jobs | done: files, text and URLs both ways E2E |
| 3 | SFTP packets, password, storage paths (`protocol/sftpapi-rs`) | `plugins/sftp/SftpPlugin.kt`, `SimplePasswordAuthenticator`, `NativeStorageFileSystemFactory` | done: gate passed; 2,469/2,469 cases match |
| 4 | Notifications, telephony, connectivity rules (`protocol/phoneapi-rs`) | `plugins/notifications`, `receivenotifications`, `telephony`, `connectivityreport` | done: gate passed; 5,218/5,218 cases match |
| 4 | Phone plugins in the client (`more.rs`, `phone.rs`) | the same plugins, `findmyphone`, `findremotedevice` | done: desktop E2E (ADR-014) |
| 5 | Remote presentation and drawing, computer side (`input.rs`, `overlay.rs`, `present.rs`) | new (ADR-015); desktop `mousepad`, `presenter`, `digitizer` | done: `e2e/presenter.sh` |
| 5 | Presenter and digitizer, phone side (`present.rs`) | `plugins/presenter`, `plugins/digitizer` | done |
| 5 | Run command and remote input, phone side (`remote.rs`); remote keyboard echo (`present.rs`) | `plugins/runcommand`, `plugins/mousepad`, `plugins/remotekeyboard` | done: ported by reading, `e2e/remote.sh` vs desktop 23.08 (ADR-016) |
| 5 | SMS and contacts, phone side (`messages.rs`) | `plugins/sms`, `plugins/contacts`, `helpers/SMSHelper.kt`, `helpers/ContactsHelper.kt` | done: ported by reading, `e2e/messages.sh` vs desktop 23.08 (ADR-017) |
| 8 | SMS, contacts and calls, desktop side (`deskphone.rs`) | desktop `plugins/sms`, `contacts`, `telephony`, `pausemusic`; `smsapp` | done: ported by reading, unit tests, `e2e/sms-desktop.sh` Rust-to-Rust (ADR-024) |
| 3 | SFTP server (`sftp.rs`) | `plugins/sftp/SimpleSftpServer.kt` (MINA SSHD → russh) | done: desktop sshfs mount E2E; folder jail (ADR-013) |
| 3 | Browse the other device's files (`browse.rs`) | desktop `plugins/sftp/sftpplugin.cpp`, `mounter.cpp` | done: ported by reading, unit tests, `e2e/browse.sh` with a real sshfs mount (ADR-023) |
| 6 | USB mirroring and control (`mirror.rs`) | new (ADR-018); scrcpy over adb | done: unit tests, `e2e/mirror.sh` with stand-in adb and scrcpy; Wi-Fi mirroring, audio and phone settings (ADR-028) |
| 7 | Hotspots, other networks, mDNS, remembered addresses (`lan.rs`, `discovery.rs`) | desktop `LanLinkProvider` broadcasts and `deviceDiscovered`, `MdnsDiscovery.kt` (ADR-019) | done: unit tests, `e2e/connectivity.sh` |
| 7 | Relay (`relay.rs`, `kdeconnect-relay`) | new (ADR-019) | done: unit tests, `e2e/connectivity.sh` |
| 6 | Media control and system volume, both sides (`media.rs`, `mprisbus.rs`, `videourls.rs`) | `plugins/mpris`, `plugins/mprisreceiver`, `plugins/systemvolume`, `helpers/VideoUrlsHelper.kt` | done: ported by reading, unit tests from the originals, `e2e/media.sh` vs desktop 23.08 and Rust-to-Rust (ADR-020) |
| 7 | Bluetooth multiplexer (`mux.rs`) | `backends/bluetooth/ConnectionMultiplexer.kt` | done: ported by reading, unit tests (ADR-021) |
| 7 | Bluetooth links (`bluetooth.rs`) | `backends/bluetooth/BluetoothLinkProvider.kt`, `BluetoothLink.kt` | done: ported by reading, two copies over one stream; no radio test yet (ADR-021) |
| 8 | Run command, computer side (`remote.rs`); offline transfer queue (`queue.rs`, `core.rs`); ringing this computer (`phone.rs`) | desktop `plugins/runcommand`, `plugins/findthisdevice`; the queue is new (ADR-025) | done: unit tests, `e2e/runqueue.sh` |
| 8 | Android app with the Rust packet codec (`android/build-apk.sh`, `android/kdeconnect-rs.patch`) | the app at v1.37.6, `NetworkPacket.kt` | done: APK builds, `NetworkPacketTest` on the Rust codec (ADR-027) |
| 8 | One-command install, user service, control socket (`install.sh`, `uninstall.sh`, `control.rs`) | new (ADR-026) | done: unit test, installer runs in Fedora, Debian, Ubuntu and Arch containers |

## Out of scope

Android UI, the phone's own SMS/MMS provider and address book (a local store and vCard folder stand in, ADR-017), SFTP over SAF (the client serves plain folders), the MPRIS media session notification (the desktop's players are driven with `mpris`).

## How to check a unit

```sh
rust-anything diff protocol/api-rs
rust-anything gate protocol/api-rs
```
