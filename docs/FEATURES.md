# Knit features in detail

Every feature, what it does, how to use it, its settings and what it needs. For installing Knit, see the [README](../README.md#set-up).

**Where things are on the phone:** tap your computer in Knit to open its page. Each feature is a tile there. The ⚙ at the top holds that computer's plugins: turn features on or off, and open a feature's own settings. Every paired computer keeps its own settings.

**On the computer:** open **Knit** from the app menu or the tray, or type `knit` and a command in a terminal (`knit help` lists every command; in version 0.2.0, `klink ctl help`).

## Contents

- [Send files and folders](#send-files-and-folders)
- [Clipboard](#clipboard)
- [Photos and wallpaper](#photos-and-wallpaper)
- [Folder sync](#folder-sync)
- [Remote input](#remote-input)
- [TV remote](#tv-remote)
- [Presentation remote](#presentation-remote)
- [Drawing board](#drawing-board)
- [Sound](#sound)
- [Media](#media)
- [Screen mirroring and the camera](#screen-mirroring-and-the-camera)
- [Second monitor](#second-monitor)
- [Gamepad](#gamepad)
- [Run command](#run-command)
- [Unlock a Windows computer](#unlock-a-windows-computer)
- [Find my phone and Ring computer](#find-my-phone-and-ring-computer)
- [Calls and contacts](#calls-and-contacts)
- [Files](#files)
- [Received files](#received-files)
- [Updates](#updates)
- [Phone status](#phone-status)
- [The Knit window and the tray](#the-knit-window-and-the-tray)
- [Connections](#connections)
- [Your look](#your-look)
- [Windows](#windows)

---

## Send files and folders

Send files, whole folders, photos and videos, or the clipboard, either way.

**From the phone**
1. Tap **Send files** on the computer's page.
2. Pick **File**, **Folder**, **Media** or **Clipboard**. You can pick several things before you send.
3. Tap the computer under **Nearby**.

You can also share from any app: tap Share and choose **Knit**. A shared link is sent too.

**From the computer:** in the Knit window, under **Send**, pick **Files**, **Folder**, **Photos**, **Clipboard** or **Text or link**. On Windows and X11 you can also drop files and folders on the window. From a terminal: `knit share <device> <file>` (also `share-text` and `share-url`). What you send while the phone is away waits and goes when it comes back.

**Where files go**
- On the computer: your **Downloads** folder.
- On the phone: **Downloads › Knit** (Android 10 and later). A notification says what arrived; tap it to open the file.

**Settings:** *Sound when a file arrives* (on by default). When it's off, files arrive with a quiet notification.

## Clipboard

Copy on one, paste on the other: text, and pictures up to 32 MB.

- **Computer → phone:** automatic. Copy on the computer and paste on the phone.
- **Phone → computer:** tap the **Clipboard** tile on the computer's page and tap what you want: what is on the phone's clipboard now, a picture from the gallery, or anything copied before. It goes on that computer's clipboard, ready to paste. **Clipboard** in Send opens the same list.
- **Pick on the computer too:** **Clipboard** in the Knit window, or **Send** beside an entry, puts an older copy on the phone's clipboard.
- Android shows apps only the newest copy, and only while they are open, so the list can't hold what you copied on the phone while Knit was closed, nor the keyboard's own clipboard history.

**Settings:** *Skip passwords and codes* (on by default): what password managers and apps mark as sensitive is not shared.

**History:** both sides keep the last 50 copies (10 of them pictures) and show the same list: on the phone under **Clipboard**, on the computer in the Knit window. **Copy** puts one back, ✕ deletes it on both, **Clear** empties the list. What is marked as sensitive never gets in.

## Photos and wallpaper

The phone's photos and videos in the Knit window, and its wallpaper softly behind the whole window.

- **Look:** the **Photos** tab of the phone has them by day, newest first; **Camera** and **Screenshots** show only those. Click one to see it large, and use the arrow keys to go on. A new photo shows up by itself.
- **Save:** tick the boxes in the corners and press **Save to this computer**, or press **Save photo** in the large view. The originals go to Downloads. Until then the computer only has small copies, which it deletes after a day.
- **Copy:** with one photo ticked, **Copy** puts it on the computer's clipboard.
- The wallpaper follows the phone's home screen. Of a live wallpaper you get its preview picture; if it only has an icon, as Samsung's do, there is none, and you can choose a picture of your own.

**On the phone:** Knit needs *All files access* for both (Android 11 or later), and for the wallpaper also *Photos and videos*, **Allow all**. **Review** at the end of the computer's page asks for what is missing.

**Settings:** per computer, in the phone's **Plugins › Photos**: the phone's own wallpaper, another picture, or none; turn the plugin off to share neither. On the computer, **Settings › Background** can leave the wallpaper out.

## Folder sync

A folder on the phone and one on the computer that stay the same. It syncs whenever the two are connected, by itself.

1. On the phone: the computer's page › **Send files** › **Folder sync** › **Add folder**. Or in the Knit window: **Synced folders** › **Add folder**.
2. The other side gets a folder with the same name. **Change folder** puts it somewhere else.
3. Each side has its own direction: **Both ways**, **Send only** (changes here go out, nothing comes in) or **Backup, deletes nothing** (new and changed files come in, nothing goes out, and what is deleted on the other side stays here). For a backup of the phone's photos, set the computer to Backup.

- **Nothing is lost:** a file the other side deleted or replaced goes to `.knit-sync/trash` in the folder for 30 days. A file changed on both sides is kept twice, the older one as "name (conflict date device)".
- A folder that is suddenly gone (an SD card taken out) stops syncing; it is not taken for deleted.
- The computer looks for changes every 5 seconds, the phone every minute.
- Removing a folder from sync leaves the files on both sides.

## Remote input

Your phone becomes the computer's touchpad and keyboard.

**Touchpad**
- One finger moves the pointer, a tap clicks.
- Two fingers scroll.
- Hold still, then move, to drag and drop.
- Buttons below the pad: left, middle and right click.

**Keyboard:** tap **Keyboard** and type: every key goes to the computer as you press it, including Enter and Backspace.

**Type and send:** write a whole text first, then tap **Send to computer**. Turn on *Press Enter after sending* to submit it too, handy for chats and search boxes.

**Settings**
- Touchpad *Speed*: Slow, Normal or Fast.
- *Reverse scrolling*.
- *Scroll speed*: Slow, Normal or Fast.
- *Mouse buttons*: show or hide the buttons under the pad.
- *Drag and drop*: hold still to grab.

**Needs:** on Linux, Knit types through the kernel's input device, or `wtype` or X11 as a fallback. On Windows it uses SendInput.

## TV remote

Control a computer that plays films on a TV: a big D-pad with **OK**, plus **Back**, **Home** and **Close**.

**Speak:** tap the microphone, say something, and Knit types it on the computer, for example to search YouTube.

**Where:** the **TV remote** tile on the computer's page. Turn it on or off in the ⚙ plugins list; it needs Remote input on.

## Presentation remote

Change slides and point at the screen.

1. Open your slides on the computer.
2. Tap **Presentation** on the phone.
3. Tap the big area for the **next slide**, the smaller button for the **previous** one, or use the volume keys.
4. Hold the **pointer** button and tilt the phone to aim a laser dot on the screen.

**Also on this screen**
- A **timer**: Start, Pause and Reset.
- **Full screen on the computer** starts the slideshow; **End the slideshow** stops it.
- Turn the phone sideways: Next fills the right half.

**Settings**
- *Volume keys change slides* (on by default).
- *Pointer speed*: Slow, Normal or Fast.

**Needs:** nothing more: Knit draws the laser dot itself.

## Drawing board

Draw on the computer's screen with a finger or a stylus. The computer shows the ink live, over the screen or on a board.

**Toolbar**
- **Pen** and **Eraser**.
- **Colour and size:** nine colours, four sizes (S, M, L, XL), and **From the computer's screen**: tap any colour on the computer's screen to pick it.
- **Shapes:** Free, Line, Box, Circle and Arrow.
- **Text:** type it, tap **Place**, then tap where it goes.
- **Undo** and **Redo**.

**⋮ menu**
- **Save:** the board as a picture in **Pictures › Knit** on the computer.
- **Clear** the page.
- **Show screen:** the computer's screen on the phone, under your finger, so you can draw exactly where you mean.
- **Full screen:** more room for the board on the phone.
- **Background:** *Screen* (ink over whatever is on the computer), *White*, *Black*, or *Snapshot* (a frozen picture of the screen to draw on).
- **Grid:** on or off, on the white or the black board.
- **Pages:** New page, Previous, Next and Delete page.
- **Draw with:** *Finger*, or *Pen*, where only a stylus draws and fingers move the pointer.
- **Ink on this phone:** *Fades*, *Stays* or *Hidden*.

**Gestures:** two fingers zoom.

**Settings:** the same *Draw with* and *Ink on this phone* choices, plus *Fades after* (0.5 s, 1 s or 2 s) and *Fingers in pen mode* (*Move pointer* or *Ignored*).

**Needs:** nothing more on Windows; on Linux, X11 or XWayland.

## Sound

Play sound across devices. Tap **Sound** on the computer's page and choose:

- **Off.**
- **Computer → phone:** the computer's sound plays on the phone, for example to listen with the phone's headphones.
- **Phone → computer:** the phone's sound plays on the computer's speakers. While it streams, the phone's own speaker is muted.
- **Both, in sync:** what the computer or the phone plays is heard on both at once. The phone asks to share its sound each time; without it, only the computer's sound plays on both. The phone's own sound comes slightly late this way, so a video on the phone runs ahead of it. A **Computer delay** slider (0 to 800 ms, 250 by default) holds the computer back until both play in time.

**Needs**
- Linux with PipeWire, or Windows. On Windows the *Computer delay* has no effect: with *Both*, the computer plays slightly ahead of the phone.
- *Phone → computer* needs Android 10 or later, and Android asks you to allow it the first time.

## Media

Control what plays on the computer: Spotify, a browser, VLC, mpv and any player that shows up in your desktop's media controls.

**The Media screen**
- Play, pause, previous and next.
- Shuffle, and repeat: none, track or playlist.
- A position bar to seek.
- A volume slider for the computer.
- Three layouts: **Cover** (the album art), **Lyrics** and **Sing along**. Synced lyrics come from [LRCLIB](https://lrclib.net); tap a line to jump to it.
- With several players open, pick one from the list.

**Settings:** *Volume keys*: the phone's volume keys change the computer's volume while Media is open.

**Privacy:** for lyrics, the phone sends the song's title and artist to LRCLIB.

**Needs:** on Linux, a player with MPRIS. On Windows, a player that shows in Windows' own media controls; choosing the default output is Linux only.

## Screen mirroring and the camera

Show and control the phone in a window on the computer, with [scrcpy](https://github.com/Genymobile/scrcpy).

**On the phone's page**
- **Mirror:** over the USB cable.
- **Mirror (Over Wi-Fi):** the second Mirror tile keeps going without the cable. Knit turns on adb over Wi-Fi while the phone is plugged in, so after that you can unplug.
- **Camera:** the phone's camera in a window on the computer, over the cable or, without one, over Wi-Fi (Android 12 and later).
- **Stop mirroring.**

The same buttons are in the Knit window: **Mirror screen** (by the cable when one is plugged in, else over Wi-Fi) and **Camera**.

Inside the window, the mouse and keyboard control the phone, and the phone's sound plays on the computer (Android 11 and later).

**One-time setup on the phone**
1. Settings › About phone › Software information: tap **Build number** seven times to turn on Developer options.
2. Settings › Developer options: turn on **USB debugging**.
3. Plug the phone in and accept **Allow USB debugging**.

**The camera as a webcam** in video calls (Linux, optional): install `v4l2loopback`, then `sudo v4l2loopback-ctl add -n "Knit Camera" -x 1`. While the camera runs, apps list a camera called "Knit Camera".

**Needs:** scrcpy and adb on the computer (`install.sh` installs them; the Windows installer brings its own).

## Second monitor

The phone as one more screen for the computer: drag windows onto it.

1. On the phone: the computer's page › **Second monitor**.
2. The computer asks once whether Knit may do this: allow it there.
3. One finger is the mouse (tap to click, move to drag), two fingers scroll. **Back** removes the screen.

Place it beside your other screens in the computer's display settings.

**Needs:** Linux on Wayland with a desktop whose portal offers virtual screens (KDE Plasma 6 is tested), and GStreamer with its PipeWire plugin and an H.264 encoder (`install.sh` installs them). Works over the paired connection, no cable.

## Gamepad

The phone becomes a game controller that Steam and other games see as a real gamepad.

**Layout:** a left stick, A, B, X and Y, the shoulder buttons and triggers (LB, RB, LT, RT), and **Select**, **Home** and **Start**. Tap ⚙ on the gamepad to change:
- *Controller layout*: a **D-pad** or a **Right stick** on the right.
- *Size* of the controls.
- *Swap A and B (Nintendo)* and *Swap X and Y*.
- *Vibrate on press*.

**Needs:** on Linux, Knit makes a virtual controller through the kernel's input device. On Windows, the ViGEmBus driver (`winget install ViGEm.ViGEmBus`, then restart Knit). Turn it on in the ⚙ plugins list.

## Run command

Run commands on the computer from the phone.

- **Lock**, **Unlock** and **Ping** are there from the start.
- **Lock** and **Unlock** ask for your fingerprint first.
- Tap **+** to add your own command.
- Drag the handle on the right to reorder. The order is saved on the computer, so it is the same on every phone.
- If you remove Lock, Unlock or Ping, **⋮ › Restore Lock, Unlock, Ping** brings them back.
- The first few commands show as chips on the computer's page; **All** opens the full list.

**Needs:** the Unlock command is for Linux; a Windows computer has its own [Unlock](#unlock-a-windows-computer). On Windows a command runs in `cmd`, as typed in a terminal.

## Unlock a Windows computer

Open the computer's lock screen from the phone. It is off until you turn it on.

1. On the computer, open the Knit window, click the computer's name at the bottom left and click **Turn on** next to **Unlock from phone**. Windows asks for permission, as this adds a sign-in option to the lock screen.
2. On the phone, tap **Unlock** on the computer's page and type your Windows password.
3. Once the computer has opened, choose how to unlock next time: **Type the password** or **Fingerprint or face**. Each computer has its own choice; change it in the ⚙ plugins list, under **Unlock**.

**Your password:**
- The computer does not keep it. With *Type the password*, the phone doesn't either.
- With *Fingerprint or face*, the phone keeps it encrypted, with a key that stays in the phone's secure hardware and needs your fingerprint or face every time. The phone's PIN does not open it. There is no way to show or copy it, and it is left out of backups, screenshots and logs.
- It is deleted when you unpair the computer, choose *Type the password*, or Windows no longer accepts it. After a new fingerprint or face is added to the phone, you type it again.
- After three wrong passwords the computer takes no more from phones for 15 minutes, so that Windows does not lock the account.

**Needs:** the account's password, not the Windows PIN; an account without a password can't be unlocked this way. It opens a locked screen; after a restart, sign in at the computer first. *Fingerprint or face* needs Android 10 and a fingerprint or face that Android counts as strong. It does not work over Bluetooth.

**Not tested yet:** it is tested on the lock screens of Windows Server 2022 and 2025 with a local account. Windows 10 and 11, Microsoft accounts, the switch in the Knit window and the phone's screens on a real phone are not.

**If the lock screen ever misbehaves:** your password and PIN still work there. Safe Mode starts Windows without added sign-in options; there, or signed in as usual, turn it off in Knit or run `klink unlock off`.

## Find my phone and Ring computer

- **Find my phone:** click **Find my phone** in the Knit window. The phone rings even on silent; tap **Found it** to stop.
- **Ring computer:** the tile on the phone's device page rings the computer, for 30 seconds or until **Found it** on the computer. The same screen as on the phone comes up there by itself, also when only the tray runs; the tray menu has **Stop ringing** too.

**Settings**
- *Ringtone*: any ringtone or alarm on the phone.
- *Flash the flashlight* while ringing.

## Calls and contacts

- Incoming calls pop up on the computer with the caller's name.
- Music on the computer pauses while you talk.
- **Contacts** lets the computer show names for numbers. It asks for the contacts permission the first time.

## Files

- **The phone's files on the computer:** browse the phone's storage in your file manager, over SFTP (on Windows as a drive, with `winget install SSHFS-Win.SSHFS-Win`).
- **The computer's files on the phone:** **Computer's files** on the computer's page opens your home folder there. Tap a folder to open it, or a file to copy it to the phone's Downloads. Hidden files and everything outside the home folder stay closed, and the phone cannot change anything. Turn it off per device in the Knit window: **⋯ › Can open this computer's files**.

## Received files

They go to **Downloads** on the computer and **Downloads/Knit** on the phone. To choose another folder, open **Settings › Received files** on either one. If that folder is not available, such as on a drive that is not plugged in, the file goes to Downloads and a notification tells you.

## Updates

**Settings › Check for updates**, on the phone and in the Knit window. If there is a newer version, tap it on the phone, or press **Update** on the computer: Knit downloads it, checks it and opens again. Pairings and settings stay. Android asks once to allow Knit to install apps, and before each update. Knit never looks for updates by itself. With Nix, update as usual.

## Phone status

The phone's battery, charging state and network show on the computer: in the Knit window, the tray and the Plasma widget.

## The Knit window and the tray

**The Knit window** has your devices on the left:

- **Paired** devices with their battery. Click one for its page. **Overview:** send files, a folder, photos, the clipboard or a text; mirror its screen, use its camera, hear its sound, find it, browse its files; recent activity below (click **Recent** to fold it). **Photos**, **Clipboard** and **Folders** have their own tabs, and **⋯** the rest, such as **Unpair**.
- **Available** devices, found nearby by themselves. Click **Pair** and compare the key on both. The arrows at the top look again. **Add device** has links to the Android app and an address field for a device on another network.
- **Settings** at the bottom has this computer's: its name, the folder for received files, the appearance (AMOLED black, Dark, Light or the system's, and any accent colour), the commands paired phones can run, Unlock from phone on Windows, links to the project, and **Check for updates**.

**The tray** (Linux and Windows): one line like "Galaxy S24 · Connected · USB · 80%", plus **Open Knit**, other devices and **Quit**.

**The Plasma widget:** the same status and actions in the panel.

**From a terminal:** `knit devices` lists devices; `knit help` shows every command, for example `mirror`, `mirror-wifi`, `mirror-stop` and `usb`.

## Connections

- **Wi-Fi:** phone and computer find each other on the same network.
- **Hotspot:** they also find each other when the computer is on the phone's hotspot.
- **USB cable:** for mirroring, and to set up Wi-Fi mirroring.
- **Bluetooth:** a fallback when there is no network.
- **Add device by IP:** Settings › Connections, for networks that block discovery. Saved addresses can be removed with a swipe, with Undo.
- **Relay:** when the phone and computer are not on the same network, connect through your own relay server. See [No shared Wi-Fi](../README.md#set-up) in the README.

**Security:** only paired devices connect. Pairing shows the same six-digit key on both sides. A request that reaches the phone while Knit is not open comes as a notification with the key, **Accept** and **Reject**; Accept works only once the phone is unlocked. Everything is encrypted with TLS. No account and no cloud.

## Your look

In the phone's **Settings**:
- **Theme:** System, Light, Dark or Black (true black for OLED screens).
- **App icon:** nine icons, in pink, green, red, blue and purple. Knit restarts to change it.
- **Accent colour:** five presets, or **Any colour** (hue, saturation, brightness or a hex code).
- **Name:** how this phone shows on your computers.
- **Plugins:** the plugins page as a grid or a list.

**Check for updates** is in the phone's Settings and in the Knit window's settings. Knit asks GitHub only when you press it, never by itself. If there is a newer version, it opens the page to get it from.

Each computer also gets its own icon on the phone.

**Groups:** name your own on home, such as "Linux", "Work laptop" or "Office computers".
- **New group** makes one. Hold a device and drag it onto a group to add it, or onto **New group** to start one with it. A device can be in several.
- Tap a group to show only its devices; **All** shows every device, as before.
- In a group, drag a device down to **Remove from group**. The group's ⋮ renames or deletes it; its devices stay paired.
- Without dragging: a device's ⋮ › **Groups**.

## Windows

The Windows version is a preview. It has pairing, clipboard, sending files, the computer's files, notifications, calls, find my phone, Run command, Unlock (tested on Windows Server lock screens only, not yet on a Windows 10 or 11 PC), remote input, the TV remote, presentation with the laser dot, drawing, media (titles, cover art, seeking), volume, sound both ways, mirroring, Bluetooth and the tray icon. Two features need a program of their own: the phone as a gamepad (`winget install ViGEm.ViGEmBus`, then restart Knit) and the phone's files as a drive (`winget install SSHFS-Win.SSHFS-Win`). The second monitor is Linux only. The phone hides what the computer can't do.

Tested on one Windows 11 PC. With a Galaxy S24 Ultra: pairing, typing, drawing, the presentation remote, Ping and Lock, media, Ring computer, sound both ways, mirroring and the camera. Between two copies of Knit on that PC: clipboard, files and folder sync. Not tested there yet: calls, Bluetooth, the gamepad and the phone's files as a drive.
