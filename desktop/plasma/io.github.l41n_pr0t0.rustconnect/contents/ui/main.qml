/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Rust-connect desktop app (Plasma 6 widget or standalone `plasmawindowed --statusnotifier`).
 * Shares the phone app's true-black AMOLED visual system (ADR-034..ADR-039) while being built
 * as a desktop-first app controlling the phone: mirroring, files, clipboard, phone toggles,
 * SMS & contacts, media/sound routing, sync play, and remote input.
 */
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.components as PC3
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami

PlasmoidItem {
    id: root

    // ---- Design tokens (true-black AMOLED + Barbie Pink default, matching phone icon shades) ----
    readonly property var accentPalette: [
        { id: "pink",     label: "Barbie Pink", color: "#E0218A", light: "#FF66B3", dark: "#A30F5D" },
        { id: "moss",     label: "Moss",        color: "#4E9A5C", light: "#7FCB8A", dark: "#2F5A38" },
        { id: "rose",     label: "Rose",        color: "#C2526B", light: "#F0899F", dark: "#6E2A3A" },
        { id: "blue",     label: "Blue",        color: "#4A86C0", light: "#7DB8E8", dark: "#274A6E" },
        { id: "lavender", label: "Lavender",    color: "#8E78D9", light: "#C4B5F5", dark: "#4E3F86" }
    ]

    function currentAccentObj() {
        const name = Plasmoid.configuration.accentName || "pink"
        return accentPalette.find(a => a.id === name) || accentPalette[0]
    }

    readonly property color bg: "#000000"
    readonly property color sidebarBg: "#050506"
    readonly property color surface: "#0C0C0E"
    readonly property color surfaceRaised: "#141418"
    readonly property color surfaceHover: "#1A1A1F"
    readonly property color surfacePressed: "#232329"
    readonly property color border: "#26262C"
    readonly property color borderStrong: "#3B3B44"
    readonly property color textPrimary: "#FFFFFF"
    readonly property color textSecondary: "#A1A1AA"
    readonly property color textMuted: "#71717A"
    readonly property color danger: "#F87171"
    readonly property color accent: currentAccentObj().color
    readonly property color accentLight: currentAccentObj().light
    readonly property color accentDark: currentAccentObj().dark
    readonly property string monoFamily: "monospace"
    readonly property url mark: Qt.resolvedUrl("../icons/mark.svg")

    function tint(c, a) { return Qt.rgba(c.r, c.g, c.b, a) }
    function q(s) { return "'" + String(s).replace(/'/g, "'\\''") + "'" }
    function setAccent(id) { Plasmoid.configuration.accentName = id }

    // ---- Navigation (single opaque Loader -> zero overlapping pages ever) ----
    // Views: "overview" | "devices" | "send" | "messages" | "media" | "remote" | "settings"
    property string activeView: "overview"
    property bool ringingOverlay: false

    function goTo(view) {
        ringingOverlay = false
        activeView = view
        if (view === "messages" && phone) {
            loadConversations(phone.id)
            loadContacts(phone.id, "")
        } else if (view === "display") {
            refreshDisplayStatus()
        } else if (view === "gamepads") {
            refreshGamepads()
        }
    }

    function selectDevice(devId) {
        selectedId = devId
        conversations = []
        threadMessages = []
        activeThreadId = -1
        contacts = []
        if (activeView === "devices") activeView = "overview"
        refresh(true)
    }

    function pageSource(view) {
        switch (view) {
            case "devices":  return Qt.resolvedUrl("DevicesPage.qml")
            case "send":     return Qt.resolvedUrl("SendPage.qml")
            case "display":  return Qt.resolvedUrl("SecondMonitorPage.qml")
            case "gamepads": return Qt.resolvedUrl("GamepadsPage.qml")
            case "messages": return Qt.resolvedUrl("MessagesPage.qml")
            case "media":    return Qt.resolvedUrl("MediaPage.qml")
            case "remote":   return Qt.resolvedUrl("RemoteInputPage.qml")
            case "settings": return Qt.resolvedUrl("SettingsPage.qml")
            default:         return Qt.resolvedUrl("OverviewPage.qml")
        }
    }

    // ---- Service & device state ----
    property bool serviceUp: true
    property var pairedDevices: []   // [{ id, name, reachable, battery, charging, usb, mirroring }]
    property var nearbyDevices: []   // [{ id, name, reachable }]
    property string selectedId: ""
    property var phone: {
        const byId = pairedDevices.find(d => d.id === selectedId)
        if (byId) return byId
        return pairedDevices.find(d => d.reachable) || pairedDevices[0] || null
    }
    property bool usb: phone ? phone.usb : false
    property bool mirroring: phone ? phone.mirroring : false
    property var mprisPlayers: []
    property string activePlayer: ""
    property var media: null         // { player, playing, title, artist, album, pos, length, volume, loop, shuffle }
    property var commands: []        // PC commands offered TO the phone (managed in Settings)
    property var queueItems: []
    property bool soundOnPhone: false
    property bool syncPlaying: false
    property var displayStatus: null // { active, connected, available, output, host, port, user, password, url, ... }
    property var gamepads: []        // [{ device, name, slot, node, lx, ly, rx, ry, lt, rt, dx, dy, buttons }]

    // SMS & Contacts cache
    property var conversations: []   // [{ thread, date, sent, addresses, body }]
    property var threadMessages: []  // [{ id, date, sent, addresses, body }]
    property int activeThreadId: -1
    property string activeThreadTitle: ""
    property var contacts: []        // [{ name, number }]
    property bool smsOffline: false

    property string notice: ""
    property bool noticeIsError: false
    property bool refreshInFlight: false
    property int refreshTick: 0

    Plasmoid.icon: "rust-connect"
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    toolTipMainText: phone ? phone.name : "Rust-connect"
    toolTipSubText: statusText(phone)

    function statusText(dev) {
        if (!serviceUp) return "Service isn't running"
        if (!dev) return "No paired phone"
        if (!dev.reachable) return "Not reachable"
        let s = "Connected"
        if (dev.battery >= 0) s += " · " + dev.battery + "%" + (dev.charging ? " charging" : "")
        if (dev.usb) s += " · USB"
        return s
    }

    function showNotice(msg, isError) {
        notice = msg || ""
        noticeIsError = !!isError
        if (notice !== "") noticeTimer.restart()
    }

    Timer {
        id: noticeTimer
        interval: 4000
        onTriggered: { root.notice = ""; root.noticeIsError = false }
    }

    // ---- Shell bridge to kdeconnect-rs ctl ----
    P5Support.DataSource {
        id: exec
        engine: "executable"
        property var callbacks: ({})
        onNewData: (source, data) => {
            const cb = callbacks[source]
            delete callbacks[source]
            disconnectSource(source)
            if (cb) cb(data["stdout"] || "", data["stderr"] || "", data["exit code"])
        }
        function run(cmd, cb) {
            callbacks[cmd] = cb
            connectSource(cmd)
        }
    }

    function refresh(forceFull) {
        if (refreshInFlight && !forceFull) return
        refreshInFlight = true
        const full = !!forceFull || (refreshTick % 4 === 0)
        refreshTick += 1
        const cmd = full
            ? "kdeconnect-rs ctl devices; kdeconnect-rs ctl usb; kdeconnect-rs ctl display-status; kdeconnect-rs ctl gamepad-list; kdeconnect-rs ctl command-list; kdeconnect-rs ctl queue"
            : "kdeconnect-rs ctl devices; kdeconnect-rs ctl usb"
        exec.run(cmd, out => {
            refreshInFlight = false
            parseState(out, full)
        })
    }

    function parseState(out, includedFull) {
        const lines = out.split("\n")
        serviceUp = lines.some(l => l.startsWith("me "))
        const usbMap = {}
        const mirrMap = {}
        for (const l of lines) {
            const um = l.match(/^usb (\S+) (\S+) (\S+) device=(\S+)/)
            if (!um) continue
            const devId = um[4]
            if (um[2] === "device" && !um[1].includes(":")) usbMap[devId] = true
            if (um[3] === "Mirroring") mirrMap[devId] = true
        }

        const paired = []
        const nearby = []
        for (const l of lines) {
            const m = l.match(/^device (\S+) (\S+) (reachable|unreachable) v\d+ name=("(?:[^"\\]|\\.)*")(?: battery=(-?\d+) charging=(true|false))?/)
            if (!m) continue
            const id = m[1]
            const state = m[2]
            const reachable = m[3] === "reachable"
            let name = id
            try { name = JSON.parse(m[4]) } catch (e) {}
            const battery = m[5] !== undefined ? parseInt(m[5]) : -1
            const charging = m[6] === "true"
            if (state === "Paired") {
                paired.push({ id, name, reachable, battery, charging, usb: !!usbMap[id], mirroring: !!mirrMap[id] })
            } else if (reachable) {
                nearby.push({ id, name, reachable })
            }
        }
        pairedDevices = paired
        nearbyDevices = nearby

        if (includedFull) {
            for (const l of lines) {
                if (l.startsWith("command-list ")) {
                    try {
                        const parsed = JSON.parse(l.slice("command-list ".length))
                        if (Array.isArray(parsed)) commands = parsed
                    } catch (e) {}
                    break
                }
            }
            const qList = []
            for (const l of lines) {
                if (l.startsWith("queue ")) qList.push(l.slice("queue ".length))
            }
            queueItems = qList
            parseDisplayStatus(out)
            parseGamepads(out)
        }

        const p = paired.find(d => d.id === selectedId) || paired.find(d => d.reachable) || paired[0] || null
        if (p && p.reachable) {
            exec.run("kdeconnect-rs ctl mpris " + p.id + " players", parsePlayers)
        } else {
            mprisPlayers = []
            activePlayer = ""
            media = null
        }
    }

    function parsePlayers(out) {
        const m = out.match(/^mpris-players (\S+) (\[.*\])$/m)
        if (!m) {
            mprisPlayers = []
            activePlayer = ""
            media = null
            return
        }
        let list = []
        try { list = JSON.parse(m[2]) } catch (e) {}
        mprisPlayers = list
        if (list.length > 0 && phone && phone.reachable) {
            const target = list.includes(activePlayer) ? activePlayer : ""
            if (activePlayer !== target) activePlayer = target
            const suffix = target !== "" ? (" " + q(target)) : ""
            exec.run("kdeconnect-rs ctl mpris " + phone.id + " status" + suffix, parseMedia)
        } else {
            activePlayer = ""
            media = null
        }
    }

    function parseMedia(out) {
        const m = out.match(/^mpris \S+ ("(?:[^"\\]|\\.)*") playing=(true|false) title=("(?:[^"\\]|\\.)*") artist=("(?:[^"\\]|\\.)*") album=("(?:[^"\\]|\\.)*") pos=(-?\d+) length=(-?\d+) volume=(-?\d+) loop=("(?:[^"\\]|\\.)*") shuffle=(true|false)/m)
        if (!m) {
            const m2 = out.match(/^mpris \S+ ("(?:[^"\\]|\\.)*") playing=(true|false) title=("(?:[^"\\]|\\.)*") artist=("(?:[^"\\]|\\.)*").* volume=(-?\d+)/m)
            media = m2 ? {
                player: JSON.parse(m2[1]), playing: m2[2] === "true",
                title: JSON.parse(m2[3]), artist: JSON.parse(m2[4]),
                album: "", pos: 0, length: 0,
                volume: parseInt(m2[5]), loop: "None", shuffle: false
            } : null
            return
        }
        media = {
            player: JSON.parse(m[1]),
            playing: m[2] === "true",
            title: JSON.parse(m[3]),
            artist: JSON.parse(m[4]),
            album: JSON.parse(m[5]),
            pos: parseInt(m[6]),
            length: parseInt(m[7]),
            volume: parseInt(m[8]),
            loop: JSON.parse(m[9]),
            shuffle: m[10] === "true"
        }
    }

    function selectPlayer(name) {
        activePlayer = name
        if (phone && phone.reachable) {
            exec.run("kdeconnect-rs ctl mpris " + phone.id + " status " + q(name), parseMedia)
        }
    }

    function mediaCtl(verbAndArg) {
        if (!phone || !phone.reachable) return
        const suffix = activePlayer !== "" ? (" " + q(activePlayer)) : ""
        ctl("mpris " + phone.id + " " + verbAndArg + suffix)
    }

    function ctl(args, after, successMsg) {
        exec.run("kdeconnect-rs ctl " + args, out => {
            const err = out.split("\n").find(l => l.startsWith("error ") || /^\S+-failed /.test(l))
            if (err) {
                showNotice(err.replace(/^error /, "").replace(/^\S+-failed \S+ /, ""), true)
            } else if (successMsg) {
                showNotice(successMsg, false)
            }
            if (after) after(out, err || "")
            soon.restart()
        })
    }

    function runLocalShell(cmd, cb) {
        exec.run(cmd, cb || null)
    }

    // ---- Desktop -> Phone helpers ----
    function sendClipboard() {
        exec.run("wl-paste -n 2>/dev/null || xclip -o -selection clipboard 2>/dev/null", text => {
            if (!text || text.trim() === "") {
                showNotice("Clipboard is empty", true)
                return
            }
            ctl("clip " + q(text), null, "Clipboard sent to phone")
        })
    }

    function browsePhoneFiles(devId) {
        ctl("browse " + devId, out => {
            const m = out.match(/^browse-(?:mounted|folder) \S+ (?:"(?:[^"\\]|\\.)*" )?("(?:[^"\\]|\\.)*")/m)
            if (m) exec.run("xdg-open " + q(JSON.parse(m[1])), null)
        }, "Opening phone files")
    }

    function ringPhone(devId) {
        ringingOverlay = true
        ctl("find " + devId)
    }

    function phoneToggle(devId, setting, on) {
        ctl("phone-set " + devId + " " + setting + " " + (on ? "on" : "off"), null,
            setting.toUpperCase() + (on ? " turned on" : " turned off"))
    }

    function toggleSoundPhone(devId) {
        if (soundOnPhone) {
            ctl("sound-stop", (out, err) => { if (!err) soundOnPhone = false }, "Sound back on computer")
        } else {
            ctl("sound-phone " + devId, (out, err) => { if (!err) soundOnPhone = true }, "Playing computer sound on phone")
        }
    }

    // ---- Extended Second Monitor (krdpserver + kscreen-doctor, ADR-040) ----
    function parseDisplayStatus(out) {
        const line = out.split("\n").find(l => l.startsWith("display-status "))
        if (!line) return
        try {
            displayStatus = JSON.parse(line.slice("display-status ".length))
        } catch (e) {}
    }

    function refreshDisplayStatus() {
        exec.run("kdeconnect-rs ctl display-status", out => parseDisplayStatus(out))
    }

    function startSecondMonitor(w, h, scale, pos, rot, quality) {
        const devArg = phone ? (" device=" + phone.id) : ""
        ctl("display-start " + w + "x" + h + "@" + scale + " pos=" + pos + " rot=" + rot + " quality=" + quality + devArg,
            out => parseDisplayStatus(out),
            "Second monitor ready — connect from your tablet/phone")
    }

    function stopSecondMonitor() {
        ctl("display-stop", out => parseDisplayStatus(out), "Second monitor stopped")
    }

    // ---- Virtual Gamepads (uinput, ADR-041) ----
    function parseGamepads(out) {
        const line = out.split("\n").find(l => l.startsWith("gamepad-list "))
        if (!line) return
        try {
            const list = JSON.parse(line.slice("gamepad-list ".length))
            if (Array.isArray(list)) gamepads = list
        } catch (e) {}
    }

    function refreshGamepads() {
        exec.run("kdeconnect-rs ctl gamepad-list", out => parseGamepads(out))
    }

    function disconnectGamepad(deviceId) {
        ctl("gamepad-disconnect " + deviceId, out => parseGamepads(out), "Gamepad disconnected")
    }

    // ---- SMS & Contacts helpers ----
    function parseMsgLine(line, prefix) {
        const re = new RegExp("^" + prefix + " \\S+ thread=(-?\\d+) id=(-?\\d+) date=(-?\\d+) (sent|received) (\\[.*?\\]) (\"(?:[^\"\\\\]|\\\\.)*\")")
        const m = line.match(re)
        if (!m) return null
        let addrs = []
        let body = ""
        try { addrs = JSON.parse(m[5]) } catch (e) {}
        try { body = JSON.parse(m[6]) } catch (e) {}
        return {
            thread: parseInt(m[1]),
            id: parseInt(m[2]),
            date: parseInt(m[3]),
            sent: m[4] === "sent",
            addresses: addrs,
            body: body
        }
    }

    function loadConversations(devId) {
        exec.run("kdeconnect-rs ctl sms-conversations " + devId, out => {
            const lines = out.split("\n")
            smsOffline = lines.some(l => l.startsWith("sms-cached-only "))
            const list = []
            for (const l of lines) {
                const msg = parseMsgLine(l, "sms-conversation")
                if (msg) list.push(msg)
            }
            list.sort((a, b) => b.date - a.date)
            conversations = list
        })
    }

    function loadThread(devId, threadId, title) {
        activeThreadId = threadId
        activeThreadTitle = title || ("Thread " + threadId)
        exec.run("kdeconnect-rs ctl sms-thread " + devId + " " + threadId, out => {
            const list = []
            for (const l of out.split("\n")) {
                const msg = parseMsgLine(l, "sms-msg")
                if (msg) list.push(msg)
            }
            list.sort((a, b) => a.date - b.date)
            threadMessages = list
        })
    }

    function replySms(devId, threadId, text, done) {
        ctl("sms-reply " + devId + " " + threadId + " " + q(text), (out, err) => {
            if (!err) {
                if (done) done()
                loadThread(devId, threadId, activeThreadTitle)
            }
        }, "Reply sent")
    }

    function sendSms(devId, recipient, text, done) {
        ctl("sms-send " + devId + " " + q(recipient) + " '|' " + q(text), (out, err) => {
            if (!err) {
                if (done) done()
                loadConversations(devId)
            }
        }, "Message sent")
    }

    function loadContacts(devId, query) {
        const arg = query && query.trim() !== "" ? (" " + q(query.trim())) : ""
        exec.run("kdeconnect-rs ctl contacts " + devId + arg, out => {
            const list = []
            for (const l of out.split("\n")) {
                const m = l.match(/^contact \S+ ("(?:[^"\\]|\\.)*") ("(?:[^"\\]|\\.)*")$/)
                if (!m) continue
                try { list.push({ name: JSON.parse(m[1]), number: JSON.parse(m[2]) }) } catch (e) {}
            }
            contacts = list
        })
    }

    Timer {
        interval: root.expanded ? 4000 : 15000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: root.refresh(false)
    }
    Timer { id: soon; interval: 900; onTriggered: root.refresh(true) }

    // ---- Panel / tray icon ----
    compactRepresentation: MouseArea {
        onClicked: root.expanded = !root.expanded
        Kirigami.Icon {
            anchors.fill: parent
            source: root.mark
            isMask: true
            color: root.phone && root.phone.reachable ? root.accent : Kirigami.Theme.disabledTextColor
        }
    }

    // ---- Main opaque true-black desktop window ----
    fullRepresentation: Rectangle {
        id: shell
        color: root.bg
        Layout.preferredWidth: 880
        Layout.preferredHeight: 580
        Layout.minimumWidth: 340
        Layout.minimumHeight: 440
        focus: true

        readonly property bool wide: width >= 660

        Keys.onEscapePressed: {
            if (root.ringingOverlay) root.ringingOverlay = false
            else if (root.activeView !== "overview" && !wide) root.goTo("overview")
        }

        // Reusable sidebar nav item
        component NavItem: Rectangle {
            id: ni
            property string viewId
            property string label
            property string icon
            readonly property bool selected: root.activeView === viewId

            Layout.fillWidth: true
            implicitHeight: 36
            radius: 10
            color: selected
                ? root.tint(root.accent, 0.16)
                : (niHover.hovered ? root.surfaceHover : "transparent")

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                spacing: 10
                Kirigami.Icon {
                    implicitWidth: 16; implicitHeight: 16
                    source: ni.icon
                    isMask: true
                    color: ni.selected ? root.accent : root.textSecondary
                }
                PC3.Label {
                    Layout.fillWidth: true
                    text: ni.label
                    color: ni.selected ? root.textPrimary : root.textSecondary
                    font.pixelSize: 13
                    font.weight: ni.selected ? Font.DemiBold : Font.Normal
                    elide: Text.ElideRight
                }
            }
            HoverHandler { id: niHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: root.goTo(ni.viewId) }
        }

        RowLayout {
            anchors.fill: parent
            spacing: 0

            // ---- Left sidebar (desktop wide mode) ----
            Rectangle {
                visible: shell.wide
                Layout.preferredWidth: 222
                Layout.fillHeight: true
                color: root.sidebarBg

                // Right hairline divider
                Rectangle {
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    width: 1
                    color: root.border
                }

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 12
                    spacing: 10

                    // Brand header
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.bottomMargin: 4
                        spacing: 9
                        Kirigami.Icon {
                            implicitWidth: 22; implicitHeight: 22
                            source: root.mark
                            isMask: true
                            color: root.accent
                        }
                        PC3.Label {
                            Layout.fillWidth: true
                            text: "Rust-connect"
                            color: root.textPrimary
                            font.pixelSize: 15
                            font.weight: Font.Bold
                        }
                        Rectangle {
                            implicitWidth: 28; implicitHeight: 28; radius: 14
                            color: rHover.hovered ? root.surfaceHover : "transparent"
                            Kirigami.Icon {
                                anchors.centerIn: parent
                                width: 14; height: 14
                                source: "view-refresh"
                                isMask: true
                                color: root.textSecondary
                            }
                            HoverHandler { id: rHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: root.ctl("refresh", null, "Scanning…") }
                        }
                    }

                    // DEVICES section
                    PC3.Label {
                        text: "DEVICES"
                        color: root.textMuted
                        font.family: root.monoFamily
                        font.pixelSize: 10
                        font.letterSpacing: 1.4
                        Layout.leftMargin: 6
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 4

                        Repeater {
                            model: root.pairedDevices
                            delegate: Rectangle {
                                required property var modelData
                                readonly property bool current: root.phone && root.phone.id === modelData.id
                                Layout.fillWidth: true
                                implicitHeight: 46
                                radius: 12
                                color: current ? root.surfaceRaised : (sdHover.hovered ? root.surfaceHover : "transparent")
                                border.width: current ? 1 : 0
                                border.color: root.borderStrong

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    anchors.rightMargin: 10
                                    spacing: 9
                                    Rectangle {
                                        implicitWidth: 7; implicitHeight: 7; radius: 3.5
                                        color: modelData.reachable ? root.accent : root.textMuted
                                    }
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: 1
                                        PC3.Label {
                                            Layout.fillWidth: true
                                            text: modelData.name
                                            color: modelData.reachable ? root.textPrimary : root.textMuted
                                            font.pixelSize: 12
                                            font.weight: current ? Font.DemiBold : Font.Medium
                                            elide: Text.ElideRight
                                        }
                                        PC3.Label {
                                            Layout.fillWidth: true
                                            text: {
                                                if (!modelData.reachable) return "Offline"
                                                let s = modelData.battery >= 0 ? (modelData.battery + "%") : "Online"
                                                if (modelData.charging) s += " ⚡"
                                                if (modelData.usb) s += " · USB"
                                                return s
                                            }
                                            color: root.textMuted
                                            font.pixelSize: 10
                                            elide: Text.ElideRight
                                        }
                                    }
                                }
                                HoverHandler { id: sdHover; cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: root.selectDevice(modelData.id) }
                            }
                        }

                        // Nearby unpaired devices
                        Repeater {
                            model: root.nearbyDevices
                            delegate: Rectangle {
                                required property var modelData
                                Layout.fillWidth: true
                                implicitHeight: 40
                                radius: 12
                                color: root.surface
                                border.width: 1; border.color: root.border
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    anchors.rightMargin: 6
                                    spacing: 6
                                    PC3.Label {
                                        Layout.fillWidth: true
                                        text: modelData.name
                                        color: root.textSecondary
                                        font.pixelSize: 12
                                        elide: Text.ElideRight
                                    }
                                    Rectangle {
                                        implicitWidth: 44; implicitHeight: 24; radius: 12
                                        color: root.textPrimary
                                        PC3.Label {
                                            anchors.centerIn: parent
                                            text: "Pair"
                                            color: "#000000"
                                            font.pixelSize: 11
                                            font.weight: Font.Bold
                                        }
                                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                                        TapHandler { onTapped: root.ctl("pair " + modelData.id, null, "Pairing sent") }
                                    }
                                }
                            }
                        }
                    }

                    // Hairline divider
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.topMargin: 2
                        Layout.bottomMargin: 2
                        implicitHeight: 1
                        color: root.border
                    }

                    // PHONE navigation
                    PC3.Label {
                        text: "PHONE"
                        color: root.textMuted
                        font.family: root.monoFamily
                        font.pixelSize: 10
                        font.letterSpacing: 1.4
                        Layout.leftMargin: 6
                    }

                    NavItem { viewId: "overview"; label: "Overview"; icon: "smartphone" }
                    NavItem { visible: false // second monitor hidden until the phone has its own viewer (issue #13)
                        viewId: "display"; label: "Second monitor"; icon: "video-display" }
                    NavItem { viewId: "send"; label: "Send files"; icon: "document-send" }
                    NavItem { viewId: "messages"; label: "Messages"; icon: "mail-message" }
                    NavItem { viewId: "media"; label: "Media & Sound"; icon: "audio-x-generic-symbolic" }
                    NavItem { viewId: "remote"; label: "Remote input"; icon: "input-mouse" }
                    NavItem { viewId: "gamepads"; label: root.gamepads.length > 0 ? ("Gamepads (" + root.gamepads.length + ")") : "Gamepads"; icon: "input-gaming" }

                    Item { Layout.fillHeight: true }

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 1
                        color: root.border
                    }

                    NavItem { viewId: "settings"; label: "Settings"; icon: "configure" }

                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: 8
                        spacing: 7
                        Rectangle {
                            implicitWidth: 6; implicitHeight: 6; radius: 3
                            color: root.serviceUp ? root.accent : root.danger
                        }
                        PC3.Label {
                            Layout.fillWidth: true
                            text: root.serviceUp ? "Service active" : "Service stopped"
                            color: root.textMuted
                            font.pixelSize: 11
                        }
                    }
                }
            }

            // ---- Right main content area ----
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // Compact top navigation bar (only shown when narrow, e.g. panel popup)
                Rectangle {
                    visible: !shell.wide
                    Layout.fillWidth: true
                    implicitHeight: 46
                    color: root.sidebarBg

                    Rectangle {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        height: 1
                        color: root.border
                    }

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        spacing: 4

                        component MiniTab: Rectangle {
                            property string viewId
                            property string icon
                            property string tip
                            readonly property bool active: root.activeView === viewId
                            implicitWidth: 34; implicitHeight: 34; radius: 10
                            color: active ? root.tint(root.accent, 0.18) : "transparent"
                            Kirigami.Icon {
                                anchors.centerIn: parent
                                width: 17; height: 17
                                source: icon
                                isMask: true
                                color: active ? root.accent : root.textSecondary
                            }
                            PC3.ToolTip.text: tip
                            PC3.ToolTip.visible: mtHover.hovered
                            HoverHandler { id: mtHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: root.goTo(viewId) }
                        }

                        MiniTab { viewId: "devices"; icon: "smartphone"; tip: "Devices" }
                        MiniTab { viewId: "overview"; icon: "view-grid-symbolic"; tip: "Overview" }
                        MiniTab { visible: false // second monitor hidden until the phone has its own viewer (issue #13)
                            viewId: "display"; icon: "video-display"; tip: "Second monitor" }
                        MiniTab { viewId: "send"; icon: "document-send"; tip: "Send" }
                        MiniTab { viewId: "messages"; icon: "mail-message"; tip: "Messages" }
                        MiniTab { viewId: "media"; icon: "audio-x-generic-symbolic"; tip: "Media & Sound" }
                        MiniTab { viewId: "remote"; icon: "input-mouse"; tip: "Remote input" }
                        MiniTab { viewId: "gamepads"; icon: "input-gaming"; tip: "Gamepads" }
                        Item { Layout.fillWidth: true }
                        MiniTab { viewId: "settings"; icon: "configure"; tip: "Settings" }
                    }
                }

                // Opaque single-page host (NEVER overlaps two views)
                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    color: root.bg
                    clip: true

                    Loader {
                        id: viewLoader
                        anchors.fill: parent
                        readonly property string currentView: root.activeView
                        onCurrentViewChanged: reload()
                        Component.onCompleted: reload()
                        function reload() {
                            setSource(root.pageSource(root.activeView), { app: root })
                        }
                        onLoaded: {
                            if (item && "isWide" in item) {
                                item.isWide = Qt.binding(() => shell.wide)
                            }
                        }
                    }

                    // Self-contained Ring Phone overlay (replaces separate page)
                    Rectangle {
                        visible: root.ringingOverlay
                        anchors.fill: parent
                        color: root.tint("#000000", 0.92)

                        ColumnLayout {
                            anchors.centerIn: parent
                            width: Math.min(parent.width - 64, 340)
                            spacing: 20

                            Item {
                                Layout.alignment: Qt.AlignHCenter
                                implicitWidth: 140; implicitHeight: 140
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 136; height: 136; radius: 68
                                    color: "transparent"
                                    border.width: 2; border.color: root.accent
                                    opacity: 0.6
                                    SequentialAnimation on scale {
                                        running: root.ringingOverlay
                                        loops: Animation.Infinite
                                        NumberAnimation { from: 0.88; to: 1.16; duration: 850; easing.type: Easing.OutCubic }
                                        NumberAnimation { from: 1.16; to: 0.88; duration: 850; easing.type: Easing.InCubic }
                                    }
                                }
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 96; height: 96; radius: 48
                                    color: root.surface
                                    border.width: 1; border.color: root.borderStrong
                                    Kirigami.Icon {
                                        anchors.centerIn: parent
                                        width: 40; height: 40
                                        source: "preferences-desktop-notification-bell"
                                        isMask: true
                                        color: root.accent
                                    }
                                }
                            }

                            PC3.Label {
                                Layout.fillWidth: true
                                horizontalAlignment: Text.AlignHCenter
                                text: root.phone ? ("Ringing " + root.phone.name) : "Ringing phone"
                                color: root.textPrimary
                                font.pixelSize: 18
                                font.weight: Font.Bold
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 10
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 44; radius: 22
                                    color: root.surface
                                    border.width: 1; border.color: root.borderStrong
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: "Ring again"
                                        color: root.accent
                                        font.pixelSize: 13
                                        font.weight: Font.DemiBold
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: if (root.phone) root.ctl("find " + root.phone.id) }
                                }
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 44; radius: 22
                                    color: root.textPrimary
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: "Done"
                                        color: "#000000"
                                        font.pixelSize: 13
                                        font.weight: Font.Bold
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: root.ringingOverlay = false }
                                }
                            }
                        }
                    }

                    // Bottom toast pill
                    Rectangle {
                        visible: root.notice !== ""
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 16
                        width: Math.min(parent.width - 40, toastText.implicitWidth + 32)
                        height: toastText.implicitHeight + 16
                        radius: height / 2
                        color: root.noticeIsError ? "#2A1215" : "#18181B"
                        border.width: 1
                        border.color: root.noticeIsError ? root.danger : root.borderStrong

                        PC3.Label {
                            id: toastText
                            anchors.centerIn: parent
                            width: Math.min(implicitWidth, parent.width - 28)
                            text: root.notice
                            color: root.noticeIsError ? root.danger : root.textPrimary
                            wrapMode: Text.WordWrap
                            horizontalAlignment: Text.AlignHCenter
                            font.pixelSize: 12
                            font.weight: Font.Medium
                        }
                    }
                }
            }
        }
    }
}
