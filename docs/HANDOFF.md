# KLINK handoff (2026-12-20)

## Where things live
- Repo: this folder. Desktop app: `desktop/klink` (systemd --user `klink`, control with `klink ctl <cmd>`). Decisions: `docs/DECISIONS.md` (next free: **ADR-060**).
- Phone app (KLINK, `io.github.l41n_pr0t0.klink`) = `phone/`, our own Kotlin on the shared Rust core (ADR-044). Build: `phone/build.sh` (APK in `phone/build/outputs/apk/debug/`). App icons: `phone/branding/make-icons.py`. The old KDE-based app (`android/`) was deleted in phase 6.
- Rules: commit as l41n-pr0t0 (no-reply email in git config), no Co-Authored-By/Claude lines, no PRs: `git pull --rebase` then push to main after each working piece.

## Test devices
- Physical: Galaxy S24 Ultra (being unplugged; test later).
- Emulator: AVD `rc35` (`~/Android/Sdk/emulator/emulator -avd rc35`). Use it to continue now. Pair it with the desktop over LAN (emulator networking may need `adb reverse`/port forwards for 1716).

## Done (latest commits on main)
- Run commands: user order, drag reorder, hold → Delete, default **Lock / Unlock / Ping**. Lock/Unlock need fingerprint/face or the phone's PIN (BiometricPrompt, `"biometric": true` in the command list). Overflow menu "Add default commands" / `ctl command-defaults` restores deleted ones. Icons per command. Desktop `klink session lock|unlock` uses logind, then hyprlock/swaylock fallbacks. **Verified on the phone + KDE.** (ADR-035)
- Media screen (Sung-style): Cover / Lyrics (LRCLIB) / Sing along. Auto-hiding controls. Song changes detected. Width capped at 640 dp, landscape cover beside the title (ADR-034 addenda). Tablet portrait and landscape verified; **real phone landscape not verified** (Samsung would not rotate over adb). Check it on the emulator: `adb emu rotate` or the emulator's rotate button.

- App icon: PR #12 (NavyaTs22) brought the faceted K; **K · Barbie Pink is now the default** (was Lavender). `make-icons.py` centres and shrinks the K into the round mask's safe zone (radius 33 of 108) and asserts it; the themed (monochrome) icon has no black tile. Installed on the S24.

- Mirror over Wi-Fi uses Android 11+ Wireless debugging: on the first plug-in the desktop grants the app WRITE_SECURE_SETTINGS and switches it on; later the phone switches it on itself (also after a reboot) and the desktop finds the port by mDNS (`adb mdns services`). Android 10 and older keep `tcpip 5555`. Verified on the S24 (connected on a random TLS port, no pairing). The reboot-without-cable path is not verified yet.
- UI redesign (ADR-037, mock-up https://claude.ai/artifact/EH77TBvPJjGGJ8gLgr5DQ9): every screen but Multimedia is built: device page, Drawing tablet, Presentation, Remote input, Type and send, TV remote, Run command, Send files (with folders) and Find my phone, each checked on the emulator in portrait and landscape except the TV remote (shown only for TV devices; the desktop can't pretend to be one). Emulator file transfers need `adb forward tcp:1739 tcp:1739` (and 1740-1742) besides 1716: payloads use their own port. Multimedia stays as is. Screenshots in `docs/screenshots` (taken on the rc35 emulator, not the phone).

## Remaining, in order (one section at a time, user's request)
Tracked as GitHub issues #1–#11 (labels android / desktop / media). Close them as each lands.
1. Responsiveness: device list landscape fixed and verified on the emulator (the footer scrolls with the list under 480 dp of height). **Still to check in phone landscape:** device page, media screen (side-by-side cover branch), Run Command. They need a paired, reachable desktop; the emulator `rc35` shows both desktops as "Not reachable", so pairing it over the emulator network is the first step (or check on the S24 with auto-rotate on).
2. Media screen: hide the toolbar heading "Multimedia control / Rust Desktop" together with the tabs when the controls auto-hide. `MprisActivity.showTabs(show)` exists; extend it to hide the AppBar.
3. Visualizer layout: the desktop captures PipeWire output levels, only while the media screen is open, and sends them; the phone gets a "Visualizer" layout.
4. Video mode: the phone plays the same video/link muted at the same second, plus hand-off (pause on the PC, continue on the phone).
5. Sync play: removed 2026-12-21 (ADR-039).
6. ~~Switch sound~~ done (ADR-038, issue #5). Not yet verified: phone→PC sound over Wi-Fi without the cable (the cable was plugged back in during the test); PulseAudio-only systems (refused by design).
7. Hyprland compatibility discussion (no code yet).
8. Small things: friendlier player names (e.g. "Mozilla org.mozilla.firefox"); the desktop panel's 3 s `mpris status` poll logs a harmless `error no player ""`.

## Feature backlog (user, 2026-12-23: not now, test existing features first)

1. Continuous folder sync, like Syncthing.
2. Image clipboard: copy and paste images between devices.
3. Clipboard history, synced across devices.
4. Second monitor: the phone or tablet as an extended desktop display.
5. Change plugin settings for a device while it is offline.
6. QR code pairing: the desktop shows a QR code, so phones connect without typing an IP (university and changing Wi-Fi).
7. Complete drawing board (user, 2026-12-23). Default stays the black canvas that works like a touchpad; a mode projects the computer's screen onto the phone so you see exactly where you draw. Essentials: pen (finger or stylus), brush size, colour palette, eraser, undo/redo, clear, save/export, pressure, zoom, pan, full screen. Extras: colour picker from the PC screen, shapes (line, circle, rectangle, arrow), text, backgrounds (white, transparent, grid, custom), several pages per session, screenshot mode (capture the PC screen and annotate it). Needs one mock-up for approval first.
8. Per-feature settings pages from the Settings mock-up (Plugin-*.dc.html): the Plugins grid's gears. On/off per device is done (features.rs).

## User decisions to keep
- Universal Android app, not tuned to one phone. Linux desktops first; Windows builds (ADR-048: only Windows-capable features are offered; build with `cargo build --target x86_64-pc-windows-gnu`, raw Windows calls live in `desktop/klink-win`, the only crate with unsafe code besides the lock screen add-on `desktop/klink-unlock` (ADR-054, ADR-060); tests under Wine with `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine`); macOS later.
- Minimal UI: show only what's usable (USB-only features appear when USB is plugged in; Wi-Fi mirror shows without USB).
- Phones with no biometric use the PIN/pattern. Unlocking hyprlock/swaylock with a signal after the biometric is OK.
- Video view: the phone plays the same video (muted, same second). Lyrics come from LRCLIB.
- Desktop panel layout: the user decides later. No "More" button on the device page.

## New phone app (`phone/`, ADR-044)
- Phase 3 done and tested on the emulator: touchpad with live keyboard, Type and send, presenter with gyroscope laser, drawing pad, game controller, TV remote, Run command (locked commands ask for the phone's fingerprint or PIN; long-press locks one). `KLINK_LOG_PACKETS=1` makes the core log every packet it receives, for testing.
- Phase 5 done and tested on the user's phone (Android 17): Media (players, controls, seek, the computer's volume, LRCLIB lyrics that follow the song), the computer's sound on the phone (core plugin `klinkphone.rs`, Android-only, streams PCM into the named pipe `cache/sound.pcm`), USB actions (Mirror, Camera, Wi-Fi mirror, Sound on computer, Stop) shown from the computer's `usb-state`. Not tested: turning Wireless debugging back on (needs WRITE_SECURE_SETTINGS granted to `io.github.l41n_pr0t0.klink`, the id the new app takes in phase 6).
- Phase 6 part 1 done 2026-12-21: the app is now `io.github.l41n_pr0t0.klink`, `android/` deleted, installed and paired on the user's phone. Wireless debugging turned back on by the phone itself: verified (Wi-Fi mirror tap, setting read 1 before the computer's USB path ran). After re-pairing, the computer's USB phone stayed linked to the old pairing: `klink ctl usb-link <serial> <new id>` fixed it; the old pairing `f71c…` is still listed on the computer.
- Phase 6 part 2 done 2026-12-21 (ADR-045): `protocol/` is one crate of our own, `klink-protocol`; the five KDE ports and rust-anything's files are deleted. `cd protocol/klink-protocol && cargo test` replays the recorded cases. Found while testing: the phone app crashed whenever the computer asked for SMS without READ_SMS granted (fixed in `PhoneData.query`); that crash was the "disconnect right after pairing". Still true: `desktop/klink` modules describe themselves as ports of KDE Connect Android's plugins (e.g. "Port of `SharePlugin`"); whether they need rewriting too is the user's call.
- Phase 7 part 1 done 2026-12-23 (ADR-046): the phone app has the approved look. Checked on the user's phone (connected over USB: `adb forward tcp:1790 tcp:1716` and `klink ctl connect 127.0.0.1:1790`, as the phone's Wi-Fi was off): home, Big key pairing (re-paired, key matched), device page, Send, Remote input, Type and send, Presentation, Drawing tablet, TV remote, Run command, Find my phone (rang and stopped), Settings with Light theme and Blue accent, icon switch both ways, rename both ways, Add by IP, About, start-up animation. Not sent from the new Send screen: files (same `Send` code as before).
- Phase 7 part 2 done 2026-12-23 (ADR-047): the phone's + opens the panel on its add-command form; no status dots on the panel. Run command fully tested on the S24 (Ping, Lock with fingerprint, custom add, run, remove, delete from the phone).
- Bugs found in phase 5 testing, both fixed 2026-12-23: (1) phone and computer not finding each other after a restart was the SMS-permission crash (fixed in phase 6); the phone now reconnects in about 5 s, the computer in about 20 s; (2) the phone's core no longer offers Run commands (`RunCommandHost` is left out on Android). Not yet tried on the phone: browsing its files (`klink ctl browse`), as its Wi-Fi was off.
- Phase 4 done and tested on the emulator: SMS (conversations, threads, live new messages, sending from the computer), contacts (exported as vCards to `files/contacts`), calls with the contact's name, the computer's mute request, network signal. Shortcuts: SMS only, no MMS; a message to several people goes as separate SMS.
- Phases 1 and 2 done and tested on the emulator (devices, pairing, ping; battery, clipboard both ways, files and folders both ways, text and links both ways, notifications to the computer, Find my phone both ways). Not tried yet: notification actions and replies from the computer.
- Emulator testing: the emulator reaches the computer as 127.0.0.1, so let the computer connect (`adb forward tcp:1790 tcp:1716`, `klink ctl connect 127.0.0.1:1790`); file payloads need `adb reverse tcp:1739..1745` (computer to phone) or `adb forward` of the same ports (phone to computer). The emulator connecting to 10.0.2.2 is dropped by the per-address rate limit (the computer's own reply connection also comes from 127.0.0.1).
- Phases 3-5 were started in parallel and paused by the user; each phase owns its own files (`Control*.kt`, `PhoneData*.kt`, `MediaScreen*.kt` and named Rust files; hooks are in KlinkService and the device screen).
  - Phase 5 not started. Already in the core: `mpris ...`, `volume ...`. Needed: phone-side plugins for `kdeconnect.klink.usb` (receive state, send requests) and `kdeconnect.klink.sound` (receive), registered only on Android; lyrics from LRCLIB in Kotlin; set XDG_CACHE_HOME to the app cache for album art.
- Desktop to tidy: the run-commands list still has old entries (Lock/Unlock run `~/.local/bin/kdeconnect-rs`, Ping says Rust-connect); `klink ctl` panics on a closed stdout (broken pipe).
