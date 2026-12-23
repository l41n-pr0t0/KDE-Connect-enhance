# Next version (v0.2.1 or v0.3.0)

Plan for the next release. Start here in a new session.

## Drawing

1. **Drawing on Windows.** The board (`desktop/klink/src/overlay.rs`) draws on Linux only; Windows hides the feature (`features.rs`). Add a Windows backend: a topmost, click-through, transparent full-screen window (layered window, `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST`) that shows the board's pixmap. Then announce the drawing packets on Windows and update the test in `features.rs` (`a_windows_computer_misses_what_needs_linux`), the README Windows box and `docs/FEATURES.md`. The presentation laser dot uses the same overlay, so it comes with it.
2. **Backgrounds: White and Black, with a Grid toggle.** Today the ⋮ menu has Screen, White, Black, Grid, Snapshot. Change it to Screen, White, Black, Snapshot, plus a **Grid** on/off switch that draws the grid over White or Black (and is greyed out for Screen and Snapshot). Phone: `DrawBoard.kt` (the background choice and the packet it sends). Computer: `overlay.rs` (what the board paints under the ink). Keep the old `grid` value working, read as White with the grid on, for older phones.

## Carried over

- **AUR package:** `packaging/aur/` (PKGBUILD, klink.install, klink.service) was left uncommitted by an earlier session. Check it builds (`makepkg` in an Arch container), then commit. Publishing to the AUR needs the maintainer's AUR account.
- **#16** tests on every push and pull request; **#15** received files on Android 8 and 9; **#17** volume shows on the phone at once (all labelled good first issue).
- **Windows zip:** the release workflow builds `knit-x86_64-windows.zip` from now on; the next tag is the first release with it, which makes `install.ps1` in the README work.

## Getting found

- **AlternativeTo:** submitted (or being submitted) as an alternative to KDE Connect. Check its status under My submissions.
- **Awesome lists (to do, from the maintainer's account):** open a pull request adding Knit to:
  - [Awesome-Linux-Software](https://github.com/luong-komorebi/Awesome-Linux-Software) (phone and device tools),
  - [android-foss](https://github.com/offa/android-foss) (once the APK is on F-Droid, which that list prefers),
  - [awesome-rust](https://github.com/rust-unofficial/awesome-rust) (Applications).
  Read each list's CONTRIBUTING first: most want one line, alphabetical order and no marketing words.
- **Reddit and Hacker News posts:** drafts are ready; post after the next release.

## Later

- **A website on GitHub Pages:** one page with the demo GIF, a big download button and a Knit vs KDE Connect comparison page, so search engines and AI search find a proper site and not only a README.
- macOS (free to build on GitHub's macOS runners), F-Droid and Flathub, Windows media titles and volume, Windows sound.
