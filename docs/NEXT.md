# Next version (v0.2.1 or v0.3.0)

Plan for the next release. Start here in a new session.

## Drawing

1. **Finish the test on a Windows PC.** Done on Windows 11 (ADR-055, ADR-056), with a phone: pairing, typing, drawing with Show screen, the presentation remote with its laser, Ping, Lock, media, Ring computer, sound both ways, mirroring by cable and Wi-Fi, the camera; between two copies on the PC only: clipboard, files, folder sync, volume. Still to try: those with a phone, calls, Bluetooth, ViGEmBus, SSHFS-Win, `install.ps1`. Checked on the PC with a test device: the ring with its pop-up in the corner. New in ADR-056 and not tried on a real phone yet: Both with the phone's own sound.

## To try on real hardware

**Unlock from phone (ADR-060)** passes on Windows Server 2022 and 2025 lock screens in CI, with a local account. On a Windows 10 or 11 PC: the lock screen picture that covers the sign-in page, a Microsoft account, the PIN still being offered, and the whole way from the phone with a fingerprint. Make a restore point or keep a second administrator first.

Folder sync, clipboard pictures and history, the second monitor and the camera over Wi-Fi are on `main`, tested on the Android emulator only. Before the release, on a real phone: the camera and mirror over Wi-Fi, the "Knit Camera" webcam, the second monitor's delay, and the second monitor on GNOME. Also run `install.sh` on Debian and Arch and build the Nix flake, as all three now bring GStreamer.

**Photos and wallpaper (ADR-066)** and **the computer's files (ADR-067)** pass on the emulator: list, filters, saving, a new photo arriving, the wallpaper; folders and a copied file. On a real phone: the speed of a long list, a video, a live wallpaper, a picture of the user's own, a changed wallpaper, and that **Review** asks for *Photos and videos*.

## Carried over

- **AUR package:** `packaging/aur/` (PKGBUILD, klink.install, klink.service) was left uncommitted by an earlier session. Check it builds (`makepkg` in an Arch container), then commit. Publishing to the AUR needs the maintainer's AUR account.
- **#16** tests on every push and pull request; **#15** received files on Android 8 and 9; **#17** volume shows on the phone at once (all labelled good first issue).
- **Windows zip:** the release workflow builds `knit-x86_64-windows.zip` from now on; the next tag is the first release with it, so change `$Release` in `install.ps1` back to `releases/latest/download` with it. Until then `install.ps1` fetches the pre-release `windows-preview`, published by hand with the windows-preview workflow ("Run workflow").

## Getting found

- **A website first (GitHub Pages).** AlternativeTo does not accept a GitHub repo as the app's website, so build a small site before submitting: one page with the demo GIF, what Knit does, a big download button (APK and the Linux install line), and a Knit vs KDE Connect comparison. Serve it from `docs/` or a `gh-pages` branch at `l41n-pr0t0.github.io/Knit`, and put that address in the repo's website field and the README. Search engines and AI search also rank a site above a README.
- **AlternativeTo:** after the website is live. The field-by-field text (name, short and full description without links, tags, features, platforms Linux and Android only, alternative to KDE Connect, GSConnect, AirDroid) is in `~/Pictures/Knit-alternativeto/alternativeto.txt` on the maintainer's PC, with the icon and screenshots.
- **Awesome lists (to do, from the maintainer's account):** open a pull request adding Knit to:
  - [Awesome-Linux-Software](https://github.com/luong-komorebi/Awesome-Linux-Software) (phone and device tools),
  - [android-foss](https://github.com/offa/android-foss) (once the APK is on F-Droid, which that list prefers),
  - [awesome-rust](https://github.com/rust-unofficial/awesome-rust) (Applications).
  Read each list's CONTRIBUTING first: most want one line, alphabetical order and no marketing words.
- **Reddit and Hacker News posts:** drafts are ready; post after the next release.

## Later

- **Ideas from Phone Link** (the user's, not now): making and taking calls on the computer (the sound would have to go over Bluetooth hands-free, as Android gives apps no call sound); messages, which wait for Play Protect.
- macOS (free to build on GitHub's macOS runners), F-Droid and Flathub. A second display on Windows needs a signed virtual display driver.
