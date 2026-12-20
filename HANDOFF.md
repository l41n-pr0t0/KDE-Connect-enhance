# Rust-connect handoff (2026-12-20)

## Where things live
- Repo: this folder. Desktop app: `rust/kdeconnect-rs` (systemd --user `kdeconnect-rs`, control with `kdeconnect-rs ctl <cmd>`). Decisions: `rust/DECISIONS.md` (next free: **ADR-040**).
- Phone app (Rust-connect, `io.github.l41n_pr0t0.rustconnect`) = KDE Connect Android v1.37.6 + `android/kdeconnect-rs.patch`. Checkout **outside the repo**: `../apk-build/kdeconnect-android` (never add its Kotlin to the repo).
- Session scratchpad (may be wiped): `/tmp/claude-1000/s/042199305354/scratchpad`. It has `prev.patch` (baseline), `ui_media.py` (applies all UI edits on top), `MprisNowPlayingFragment.kt`, `Lyrics.kt`, `LyricsTest.kt`, `RunCommandAuthActivity.kt`, `icons/`, `shots.sh` (screenshot helper). **If it's gone, the committed `android/kdeconnect-rs.patch` is the source of truth**: `git checkout -f v1.37.6 && git apply <repo>/android/kdeconnect-rs.patch`, then edit and regenerate the patch with `git add -N src/main/java src/main/res src/test/java && git diff > <repo>/android/kdeconnect-rs.patch`.
- Build: `bash android/build-apk.sh` produces `../apk-build/rust-connect.apk`. `./gradlew compileDebugKotlin` alone fails, because icons and Rust bindings come from the script.
- Rules: commit as l41n-pr0t0 (no-reply email in git config), no Co-Authored-By/Claude lines, no PRs: `git pull --rebase` then push to main after each working piece.

## Test devices
- Physical: Galaxy S24 Ultra, adb serial `RZCX121GLHD` (being unplugged; test later).
- Emulator: AVD `rc35` (`~/Android/Sdk/emulator/emulator -avd rc35`). Use it to continue now. Pair it with the desktop over LAN (emulator networking may need `adb reverse`/port forwards for 1716).

## Done (latest commits on main)
- Run commands: user order, drag reorder, hold → Delete, default **Lock / Unlock / Ping**. Lock/Unlock need fingerprint/face or the phone's PIN (BiometricPrompt, `"biometric": true` in the command list). Overflow menu "Add default commands" / `ctl command-defaults` restores deleted ones. Icons per command. Desktop `kdeconnect-rs session lock|unlock` uses logind, then hyprlock/swaylock fallbacks. **Verified on the phone + KDE.** (ADR-035)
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
5. ~~Sync play~~ done (ADR-039, issue #4). Not yet verified: Bluetooth headphones on the phone, the clock offset against an outside clock.
6. ~~Switch sound~~ done (ADR-038, issue #5). Not yet verified: phone→PC sound over Wi-Fi without the cable (the cable was plugged back in during the test); PulseAudio-only systems (refused by design).
7. Hyprland compatibility discussion (no code yet).
8. Small things: friendlier player names (e.g. "Mozilla org.mozilla.firefox"); the desktop panel's 3 s `mpris status` poll logs a harmless `error no player ""`.

## User decisions to keep
- Universal Android app, not tuned to one phone. Linux desktops first; Windows/macOS ports later.
- Minimal UI: show only what's usable (USB-only features appear when USB is plugged in; Wi-Fi mirror shows without USB).
- Phones with no biometric use the PIN/pattern. Unlocking hyprlock/swaylock with a signal after the biometric is OK.
- Video view: the phone plays the same video (muted, same second). Lyrics come from LRCLIB.
- Desktop panel layout: the user decides later. No "More" button on the device page.
