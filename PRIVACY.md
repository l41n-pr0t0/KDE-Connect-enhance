# Privacy policy

For the Knit phone app and the Knit program for the computer. Last updated: 26 December 2026.

## In short

- Knit has no account, no ads, no analytics and no tracking.
- We run no server for Knit, and nothing you do in it is sent to us.
- Your data goes between your own paired devices.
- Knit uses the internet for three things only: song lyrics, updates, and a relay if you set one up.

"We" is Harshul Kala, who maintains Knit. "Knit" is the app and program from [this repository](https://github.com/l41n-pr0t0/Knit); a copy changed by someone else may behave differently.

## What goes between your devices

Only what a feature needs, only to devices you have paired, and only while its plugin is on. You choose the plugins for each computer in the phone app.

| Feature | What is shared |
|---|---|
| Send files, folder sync | The files and folders you choose, with their names |
| Clipboard | Copied text and pictures, and a shared history of the last 50 copies. What apps mark as sensitive is skipped, unless you turn that setting off |
| Photos and wallpaper | Your photos and videos as small pictures, larger ones when you open them, and the phone's wallpaper |
| Browse files | The phone's storage, for the computer; the computer's home folder without hidden files, for the phone |
| Calls | That a call comes in, is taken or ends, with the number and name |
| Contacts | Your contacts, copied to the computer so it can show names |
| Media and sound | What plays, its cover art, and the sound itself |
| Mirroring, camera, second monitor, drawing | The picture of the screen or camera, the sound, and what you tap, draw or type |
| Remote input, game controller, presentation | Your touches, keys and movements |
| Run command | The names of the commands, and which one you tap |
| Unlock Windows | Your Windows password, sent to that computer each time you unlock it |
| Phone status | Battery, charging, mobile network type and signal strength |

A paired device can use everything you leave on for it, so pair only devices you trust.

### Encryption

Connections between paired devices are encrypted with TLS. The exceptions:

- **Finding each other.** Knit announces the device's name, type and a random ID on the local network, unencrypted. Anyone on that network can see them.
- **Mirroring and the camera over Wi-Fi** use Android's own debugging connection (adb). Knit uses the encrypted kind where the phone offers it. Otherwise it uses the older kind, which is not encrypted: use that only on a network you trust.

## What goes to the internet

As with any connection, each of these sees your IP address.

| Service | When | What is sent |
|---|---|---|
| [LRCLIB](https://lrclib.net) | You open the **Lyrics** or **Sing along** view while something plays | The title and artist |
| [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement) | You press **Check for updates**, or install or update Knit | A request for the newest version or its files. Nothing about you or your devices |
| A relay | Only if you set one up | See below |

**Relay.** For devices on different networks. You run it yourself, or use one from someone you trust; we offer none. It passes on encrypted data it cannot read. It does see your devices' IP addresses, IDs and names, and when and how much they send.

**The computer's installer** can also download programs Knit needs from your system's package sources and from scrcpy's GitHub page. Links you open from Knit open in your browser, under that site's own policy.

## What is stored, and where

**On the phone**, in the app's private storage: settings, paired devices and their addresses, this phone's encryption key, the clipboard history, a copy of your contacts if you allowed them, `relay.json` if you scanned a QR code that includes relay settings (removable in Settings), and temporary copies of what is being sent. Received files go to your Downloads, or the folder you chose.

- **Your Windows password** is kept only if you choose *Fingerprint or face*. It is encrypted with a key held by Android's keystore that needs your fingerprint or face each time, and is left out of backups.
- **Android's backup.** Knit has no backup of its own. If you use Android's, it includes only Knit's settings, such as the theme, each computer's options and saved addresses. It goes to your own Google account, not to us. Version 0.2.0 and earlier did not limit it, so there it can also include the other private data listed above, except the Windows password.

**On the computer**, in `~/.config/klink` (Linux) or `%APPDATA%\klink` (Windows): settings, commands, paired devices and their addresses, this computer's encryption key, the clipboard history, contacts from the phone, and the wallpaper. Small copies of photos are deleted after a day. Cover art is kept in the cache folder. If you pair a phone running an app that shares text messages, such as KDE Connect, those messages are kept there too. The Windows password is never stored.

- **The Linux system log.** On Linux, the Knit service writes technical messages about connections to the system log (`journalctl --user -u klink`). In version 0.2.0 and earlier it also wrote what passed through it: text you copied, links you shared, names and numbers of contacts and calls, and what was playing. Update with the installer to stop that; what is already there stays until the system clears it.

**Folder sync** keeps deleted and replaced files in `.knit-sync/trash` inside the folder for 30 days.

## The phone's permissions

Android asks before the ones that matter, and Knit works without them, minus the feature.

| Permission | Why |
|---|---|
| All files access, photos and videos | Browsing files, folder sync, photos, wallpaper |
| Contacts | Names for calls, and contacts on the computer |
| Phone, call log | Showing calls, and the caller's number; signal strength. Knit does not read your list of past calls |
| Microphone | Android requires it for playing the phone's own sound on the computer. Knit does not record the microphone |
| Screen capture | The same; Android asks each time |
| Nearby devices, local network, Wi-Fi | Finding and reaching your devices |
| Notifications | Pairing requests, received files, and showing that Knit is running |
| Fingerprint or face | Lock, Unlock and kept passwords. Android does the check; Knit never sees your fingerprint or face |
| Install apps | In versions that install their own updates: only when you tap the update, and Android asks you first |
| Camera | Optional, requested only when you tap **Scan QR code**. Camera frames are decoded locally on the phone and never saved or uploaded |

Knit does not use your location, and has no access to your text messages or other apps' notifications.

## Reports you send

**Export logs** in the phone app makes a text file that goes only where you choose to send it. It holds the app's own recent log messages, which can include names of files and devices, so read it before you post it. The same goes for the Linux log above. Anything you write in a [GitHub issue](https://github.com/l41n-pr0t0/Knit/issues) is public.

## Deleting your data

- **One thing:** delete it from the clipboard history (it goes on both sides), or turn off a plugin to stop sharing.
- **A device:** unpair it. That ends its access, and deletes a kept Windows password and the wallpaper. Contacts and clipboard history already copied stay until you delete Knit's data.
- **The phone:** uninstall Knit, or clear its storage in Android's settings. Received files stay.
- **Linux:** run `uninstall.sh` with `--purge`, or delete `~/.config/klink` and `~/.cache/klink`.
- **Windows:** uninstall Knit and delete `%APPDATA%\klink`.

We hold no data about you, so there is nothing for us to show, correct or delete. For LRCLIB, GitHub or a relay, ask whoever runs it.

## Children

Knit is not aimed at children, and collects no data from anyone of any age.

## Changes

Changes to this policy are made in this file. Its [history](https://github.com/l41n-pr0t0/Knit/commits/main/PRIVACY.md) shows every version.

## Contact

Questions: [open an issue](https://github.com/l41n-pr0t0/Knit/issues). For something private, use [a private report](https://github.com/l41n-pr0t0/Knit/security/advisories/new), which only the maintainers can see.
