# Contributing to Knit

Bug reports, testing on your distro or phone, and code are all welcome. For anything larger than a small fix, open an issue first so we can agree on the approach. Issues marked [good first issue](https://github.com/l41n-pr0t0/Knit/labels/good%20first%20issue) are a good place to start.

## Where things live

| Folder | What it is |
|---|---|
| `desktop/klink` | The service and command line, in Rust. The phone app runs this code too. |
| `desktop/klink-win`, `desktop/klink-unlock` | Raw Windows calls, and the add-on for the Windows lock screen, in Rust |
| `desktop/knit` | The computer's window and tray, in Rust |
| `desktop/widget` | The Plasma panel widget, in QML |
| `phone` | The Android app, in Kotlin and Compose; `phone/core` connects it to `desktop/klink` |
| `protocol/klink-protocol` | The packet format |

The app is called Knit; the terminal command is `knit` too. `klink` is its earlier name and stays in ids, the service and its program. The reasons behind larger choices are in [docs/DECISIONS.md](docs/DECISIONS.md).

## Build and test

You need Rust 1.97 or later. The phone app also needs `cargo-ndk` and the `aarch64-linux-android` and `x86_64-linux-android` Rust targets; its script downloads the JDK and the Android SDK if they are missing.

```sh
(cd desktop/klink && cargo test --locked)
(cd protocol/klink-protocol && cargo test)
(cd desktop/knit && cargo test --locked)
phone/build.sh        # runs the phone's unit tests, then builds a debug APK
```

## Translations

The phone app's text is in `phone/src/main/res/values/strings.xml` (English) and one `values-<language>/strings.xml` per language. The first translations were drafted by AI and need native speakers: correct a text in that file, or say what is wrong in the language's review issue. To add a language, copy the English file into a new folder, translate the text between the tags, and add the language to `Languages.kt`.

- Keep `%1$s` and `%1$d`: the app puts names and numbers there.
- Keep button labels short, and use the same words when a help text names a button.
- The phone's unit tests fail when a language misses a text or is not in `Languages.kt`.

## Pull requests

- One change per pull request, with a test for new logic.
- Say what you tested it on: distro, desktop, and phone with its Android version.
- For a change people can see, add a screenshot.
- `main` has no SMS or notification access on purpose: Play Protect blocks GitHub installs of apps that ask for it. Please don't add those permissions.

Contributions are under the project's license, GPL-2.0-only or GPL-3.0-only.

## Reporting a bug

Include the Knit version, distro and desktop, phone and Android version, what you did, and what happened. Report security problems as described in [SECURITY.md](SECURITY.md), not in a public issue.
