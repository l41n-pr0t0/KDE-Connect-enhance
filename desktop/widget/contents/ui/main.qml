/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Knit desktop app (Plasma 6 widget or standalone `plasmawindowed --statusnotifier`).
 * True-black AMOLED only, Barbie Pink default accent, live-only accent rule.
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

    // ---- Design tokens (approved Phase 7 mock-up; Black only) ----
    readonly property var accentPalette: [
        { id: "pink",     label: "Barbie Pink", color: "#E0218A", light: "#FF66B3", dark: "#A30F5D" },
        { id: "moss",     label: "Moss",        color: "#4E9A5C", light: "#7FCB8A", dark: "#2F5A38" },
        { id: "rose",     label: "Rose",        color: "#C2526B", light: "#F0899F", dark: "#6E2A3A" },
        { id: "blue",     label: "Blue",        color: "#4A86C0", light: "#7DB8E8", dark: "#274A6E" },
        { id: "lavender", label: "Lavender",    color: "#8E78D9", light: "#C4B5F5", dark: "#4E3F86" }
    ]

    function hexShade(hex, factor) {
        const clean = String(hex).replace(/^#/, "")
        if (!/^[0-9a-fA-F]{6}$/.test(clean)) return factor >= 1 ? "#FF66B3" : "#A30F5D"
        const r = Math.max(0, Math.min(255, Math.round(parseInt(clean.slice(0, 2), 16) * factor)))
        const g = Math.max(0, Math.min(255, Math.round(parseInt(clean.slice(2, 4), 16) * factor)))
        const b = Math.max(0, Math.min(255, Math.round(parseInt(clean.slice(4, 6), 16) * factor)))
        return "#" + [r, g, b].map(v => v.toString(16).padStart(2, "0")).join("")
    }

    function currentAccentObj() {
        const custom = String(Plasmoid.configuration.customAccent || "").trim()
        if (/^#[0-9a-fA-F]{6}$/.test(custom)) {
            return {
                id: "custom",
                label: custom.toUpperCase(),
                color: custom,
                light: hexShade(custom, 1.25),
                dark: hexShade(custom, 0.65)
            }
        }
        const name = Plasmoid.configuration.accentName || "pink"
        return accentPalette.find(a => a.id === name) || accentPalette[0]
    }

    readonly property color bg: "#000000"
    readonly property color sidebarBg: "#060607"
    readonly property color surface: "#0D0D0F"
    readonly property color surfaceRaised: "#141417"
    readonly property color surfaceHover: "#1B1B20"
    readonly property color surfacePressed: "#232329"
    readonly property color border: "#1F1F24"
    readonly property color borderStrong: "#313139"
    readonly property color textPrimary: "#FFFFFF"
    readonly property color textSecondary: "#A3A3AE"
    readonly property color textMuted: "#767680"
    readonly property color danger: "#F06464"
    readonly property color dangerBg: "#261214"
    readonly property color accent: currentAccentObj().color
    readonly property color accentLight: currentAccentObj().light
    readonly property color accentDark: currentAccentObj().dark
    readonly property string monoFamily: "monospace"
    readonly property url mark: Qt.resolvedUrl("../icons/mark.svg")

    function tint(c, a) { return Qt.rgba(c.r, c.g, c.b, a) }
    function q(s) { return "'" + String(s).replace(/'/g, "'\\''") + "'" }
    function setAccent(id) {
        Plasmoid.configuration.customAccent = ""
        Plasmoid.configuration.accentName = id
    }
    function setCustomAccent(hex) {
        const clean = String(hex).trim()
        if (/^#[0-9a-fA-F]{6}$/.test(clean)) {
            Plasmoid.configuration.customAccent = clean.toUpperCase()
            return true
        }
        return false
    }

    // ---- Navigation (single opaque Loader -> zero overlap) ----
    property string activeView: "overview"
    property bool ringingOverlay: false
    property var pairing: null   // { id, key, name, incoming }
    property bool wantCommandAdd: false   // Settings opens its add-command form once
    property bool pcRinging: false      // this computer rings (the phone looked for it)
    property var mountedIds: []         // devices whose files are mounted here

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
            case "about":    return Qt.resolvedUrl("AboutPage.qml")
            default:         return Qt.resolvedUrl("OverviewPage.qml")
        }
    }

    // ---- Service & device state ----
    property bool serviceUp: true
    property string computerName: ""
    property var pairedDevices: []   // [{ id, name, reachable, battery, charging, usb, adb, mirroring }]
    property var nearbyDevices: []   // [{ id, name, reachable }]
    property string selectedId: ""
    property var phone: {
        const byId = pairedDevices.find(d => d.id === selectedId)
        if (byId) return byId
        return pairedDevices.find(d => d.reachable) || pairedDevices[0] || null
    }
    property bool usb: phone ? phone.usb : false
    property bool adb: phone ? phone.adb : false
    property bool mirroring: phone ? phone.mirroring : false
    property var mprisPlayers: []
    property string activePlayer: ""
    property var media: null         // { player, playing, title, artist, album, pos, length, volume, loop, shuffle }
    property var commands: []
    property var queueItems: []
    property bool soundOnPhone: false
    property var displayStatus: null
    property var gamepads: []

    property var conversations: []
    property var threadMessages: []
    property int activeThreadId: -1
    property string activeThreadTitle: ""
    property var contacts: []
    property bool smsOffline: false

    property string notice: ""
    property bool noticeIsError: false
    property bool refreshInFlight: false
    property int refreshTick: 0

    Plasmoid.icon: "klink"
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    toolTipMainText: phone ? phone.name : "Knit"
    toolTipSubText: statusText(phone)

    function statusText(dev) {
        if (!serviceUp) return "Service stopped"
        if (!dev) return "No paired phone"
        if (!dev.reachable) return "Offline"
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

    // ---- Shell bridge to klink ctl ----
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
            ? "klink ctl devices; klink ctl usb; klink ctl ringing; klink ctl mounted; klink ctl display-status; klink ctl gamepad-list; klink ctl command-list; klink ctl queue"
            : "klink ctl devices; klink ctl usb; klink ctl ringing; klink ctl mounted"
        exec.run(cmd, out => {
            refreshInFlight = false
            parseState(out, full)
        })
    }

    function handlePairingLines(out, fallbackName) {
        for (const l of out.split("\n")) {
            let m = l.match(/^pair-request (\S+) key=(\S+) name=("(?:[^"\\]|\\.)*")/)
            if (m) {
                let nm = m[1]
                try { nm = JSON.parse(m[3]) } catch (e) {}
                pairing = { id: m[1], key: m[2], name: nm, incoming: true }
                return
            }
            m = l.match(/^pair-requested (\S+) key=(\S+)/)
            if (m) {
                const known = nearbyDevices.find(d => d.id === m[1]) || pairedDevices.find(d => d.id === m[1])
                pairing = { id: m[1], key: m[2], name: fallbackName || (known ? known.name : m[1]), incoming: false }
                return
            }
            if (/^(paired|unpaired|pair-failed|pair-rejected) /.test(l)) {
                pairing = null
            }
        }
    }

    function startPairing(dev) {
        if (!dev) return
        ctl("pair " + dev.id, out => handlePairingLines(out, dev.name))
    }

    function acceptPairing(id) {
        pairing = null
        ctl("accept " + id, out => handlePairingLines(out, ""))
    }

    function rejectPairing(id) {
        pairing = null
        ctl("reject " + id, out => handlePairingLines(out, ""))
    }

    function parseState(out, includedFull) {
        const lines = out.split("\n")
        const meLine = lines.find(l => l.startsWith("me "))
        serviceUp = !!meLine
        pcRinging = lines.includes("ringing yes")
        const mountedLine = lines.find(l => l.startsWith("mounted"))
        mountedIds = mountedLine ? mountedLine.split(" ").slice(1) : []
        // The phone's + on Run command: open the command settings.
        if (lines.some(l => l.startsWith("command-setup-requested "))) { wantCommandAdd = true; goTo("settings") }
        if (meLine) {
            const mm = meLine.match(/^me \S+ name=("(?:[^"\\]|\\.)*")/)
            if (mm) {
                try { computerName = JSON.parse(mm[1]) } catch (e) {}
            }
        }

        const usbMap = {}
        const adbMap = {}
        const mirrMap = {}
        for (const l of lines) {
            const um = l.match(/^usb (\S+) (\S+) (\S+) device=(\S+)/)
            if (!um) continue
            const devId = um[4]
            if (um[2] === "device") {
                adbMap[devId] = true
                if (!um[1].includes(":")) usbMap[devId] = true
            }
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
                paired.push({
                    id, name, reachable, battery, charging,
                    usb: !!usbMap[id],
                    adb: !!adbMap[id],
                    mirroring: !!mirrMap[id]
                })
            } else if (reachable) {
                nearby.push({ id, name, reachable })
            }
        }
        pairedDevices = paired
        nearbyDevices = nearby
        handlePairingLines(out, "")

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
            exec.run("klink ctl mpris " + p.id + " players", parsePlayers)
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
            exec.run("klink ctl mpris " + phone.id + " status" + suffix, parseMedia)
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
            exec.run("klink ctl mpris " + phone.id + " status " + q(name), parseMedia)
        }
    }

    function mediaCtl(verbAndArg) {
        if (!phone || !phone.reachable) return
        const suffix = activePlayer !== "" ? (" " + q(activePlayer)) : ""
        ctl("mpris " + phone.id + " " + verbAndArg + suffix)
    }

    // "pair-failed <id> <code> "<detail>"" and "send|file-failed <id> <code> "<file>" "<detail>"" show their quoted parts.
    function errorText(line) {
        const parts = /^(pair|send|file)-failed /.test(line) && line.match(/"(?:[^"\\]|\\.)*"/g)
        if (parts) return parts.map(p => JSON.parse(p)).join(": ")
        return line.replace(/^error /, "").replace(/^\S+-failed \S+ /, "")
    }

    function ctl(args, after, successMsg) {
        exec.run("klink ctl " + args, out => {
            const err = out.split("\n").find(l => l.startsWith("error ") || /^\S+-failed /.test(l))
            if (err) {
                showNotice(errorText(err), true)
            } else if (successMsg) {
                showNotice(successMsg, false)
            }
            if (after) after(out, err || "")
            soon.restart()
        })
    }

    function renameComputer(name) {
        const next = String(name || "").trim()
        if (next === "") return
        ctl("rename " + q(next), (out, err) => {
            if (!err) computerName = next
        }, "Renamed")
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
            ctl("clip " + q(text), null, "Clipboard sent")
        })
    }

    function browsePhoneFiles(devId) {
        ctl("browse " + devId, out => {
            const m = out.match(/^browse-(?:mounted|folder) \S+ (?:"(?:[^"\\]|\\.)*" )?("(?:[^"\\]|\\.)*")/m)
            if (m) exec.run("xdg-open " + q(JSON.parse(m[1])), null)
        })
    }

    function ringPhone(devId) {
        ringingOverlay = true
        ctl("find " + devId)
    }

    function phoneToggle(devId, setting, on) {
        ctl("phone-set " + devId + " " + setting + " " + (on ? "on" : "off"))
    }

    function toggleSoundPhone(devId) {
        if (soundOnPhone) {
            ctl("sound-stop", (out, err) => { if (!err) soundOnPhone = false })
        } else {
            ctl("sound-phone " + devId, (out, err) => { if (!err) soundOnPhone = true })
        }
    }

    // ---- Extended Second Monitor (hidden until issue #13) ----
    function parseDisplayStatus(out) {
        const line = out.split("\n").find(l => l.startsWith("display-status "))
        if (!line) return
        try { displayStatus = JSON.parse(line.slice("display-status ".length)) } catch (e) {}
    }

    function refreshDisplayStatus() {
        exec.run("klink ctl display-status", out => parseDisplayStatus(out))
    }

    function startSecondMonitor(w, h, scale, pos, rot, quality) {
        const devArg = phone ? (" device=" + phone.id) : ""
        ctl("display-start " + w + "x" + h + "@" + scale + " pos=" + pos + " rot=" + rot + " quality=" + quality + devArg,
            out => parseDisplayStatus(out))
    }

    function stopSecondMonitor() {
        ctl("display-stop", out => parseDisplayStatus(out))
    }

    // ---- Virtual Gamepads ----
    function parseGamepads(out) {
        const line = out.split("\n").find(l => l.startsWith("gamepad-list "))
        if (!line) return
        try {
            const list = JSON.parse(line.slice("gamepad-list ".length))
            if (Array.isArray(list)) gamepads = list
        } catch (e) {}
    }

    function refreshGamepads() {
        exec.run("klink ctl gamepad-list", out => parseGamepads(out))
    }

    function disconnectGamepad(deviceId) {
        ctl("gamepad-disconnect " + deviceId, out => parseGamepads(out))
    }

    // ---- SMS & Contacts ----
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
        exec.run("klink ctl sms-conversations " + devId, out => {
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
        exec.run("klink ctl sms-thread " + devId + " " + threadId, out => {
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
        })
    }

    function sendSms(devId, recipient, text, done) {
        ctl("sms-send " + devId + " " + q(recipient) + " '|' " + q(text), (out, err) => {
            if (!err) {
                if (done) done()
                loadConversations(devId)
            }
        })
    }

    function loadContacts(devId, query) {
        const arg = query && query.trim() !== "" ? (" " + q(query.trim())) : ""
        exec.run("klink ctl contacts " + devId + arg, out => {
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
        Layout.preferredWidth: 920
        Layout.preferredHeight: 620
        Layout.minimumWidth: 360
        Layout.minimumHeight: 460
        focus: true

        readonly property bool wide: width >= 660

        Keys.onEscapePressed: {
            if (root.pairing) root.rejectPairing(root.pairing.id)
            else if (root.ringingOverlay) root.ringingOverlay = false
            else if (root.activeView === "about") root.goTo("settings")
            else if (root.activeView !== "overview" && !wide) root.goTo("overview")
        }

        component NavItem: Rectangle {
            id: ni
            property string viewId
            property string label
            property string icon
            property string count: ""
            readonly property bool selected: root.activeView === viewId
                || (viewId === "settings" && root.activeView === "about")

            Layout.fillWidth: true
            implicitHeight: 36
            radius: 11
            color: selected
                ? root.tint(root.accent, 0.15)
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
                    color: ni.selected ? root.accentLight : root.textSecondary
                }
                PC3.Label {
                    Layout.fillWidth: true
                    text: ni.label
                    color: ni.selected ? root.textPrimary : root.textSecondary
                    font.pixelSize: 13
                    font.weight: ni.selected ? Font.DemiBold : Font.Medium
                    elide: Text.ElideRight
                }
                PC3.Label {
                    visible: ni.count !== ""
                    text: ni.count
                    color: root.accentLight
                    font.family: root.monoFamily
                    font.pixelSize: 10
                }
            }
            HoverHandler { id: niHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: root.goTo(ni.viewId) }
        }

        RowLayout {
            anchors.fill: parent
            spacing: 0

            // ---- Left rail (wide mode) ----
            Rectangle {
                visible: shell.wide && root.pairing === null && !root.ringingOverlay
                Layout.preferredWidth: 218
                Layout.fillHeight: true
                color: root.sidebarBg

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

                    RowLayout {
                        Layout.fillWidth: true
                        Layout.bottomMargin: 4
                        Layout.leftMargin: 2
                        spacing: 9
                        KLogo {
                            implicitWidth: 22; implicitHeight: 22
                            dark: root.accentDark
                            mid: root.accent
                            light: root.accentLight
                        }
                        PC3.Label {
                            Layout.fillWidth: true
                            text: "Knit"
                            color: root.textPrimary
                            font.pixelSize: 14
                            font.weight: Font.Bold
                            font.letterSpacing: 1.2
                        }
                        Rectangle {
                            implicitWidth: 30; implicitHeight: 30; radius: 15
                            color: rHover.hovered ? root.surfaceHover : "transparent"
                            Kirigami.Icon {
                                anchors.centerIn: parent
                                width: 15; height: 15
                                source: "view-refresh"
                                isMask: true
                                color: root.textSecondary
                            }
                            HoverHandler { id: rHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: root.ctl("refresh") }
                        }
                    }

                    PC3.Label {
                        text: "DEVICES"
                        color: root.textMuted
                        font.family: root.monoFamily
                        font.pixelSize: 10
                        font.letterSpacing: 1.4
                        Layout.leftMargin: 8
                    }

                    ColumnLayout {
                        id: devicesMenu
                        property bool expanded: false
                        readonly property bool hasOthers: root.pairedDevices.length > 1 || root.nearbyDevices.length > 0
                        Layout.fillWidth: true
                        spacing: 4

                        PC3.Label {
                            visible: root.phone === null && root.nearbyDevices.length === 0
                            Layout.leftMargin: 8
                            text: "No paired phone"
                            color: root.textMuted
                            font.pixelSize: 12
                        }

                        // Active paired device (always shown; toggles dropdown when others exist)
                        Rectangle {
                            visible: root.phone !== null
                            Layout.fillWidth: true
                            implicitHeight: 46
                            radius: 14
                            color: adHover.hovered ? root.surfaceHover : root.surface
                            border.width: 1
                            border.color: devicesMenu.expanded ? root.tint(root.accent, 0.55) : root.borderStrong

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                anchors.rightMargin: 10
                                spacing: 10
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 1
                                    PC3.Label {
                                        Layout.fillWidth: true
                                        text: root.phone ? root.phone.name : ""
                                        color: root.phone && root.phone.reachable ? root.textPrimary : root.textMuted
                                        font.pixelSize: 13
                                        font.weight: Font.DemiBold
                                        elide: Text.ElideRight
                                    }
                                    PC3.Label {
                                        Layout.fillWidth: true
                                        text: {
                                            const d = root.phone
                                            if (!d || !d.reachable) return "Offline"
                                            let s = d.battery >= 0 ? (d.battery + "%") : "Connected"
                                            if (d.usb) s += " · USB"
                                            return s
                                        }
                                        color: root.textMuted
                                        font.family: root.monoFamily
                                        font.pixelSize: 10
                                        elide: Text.ElideRight
                                    }
                                }
                                Kirigami.Icon {
                                    visible: devicesMenu.hasOthers
                                    implicitWidth: 14; implicitHeight: 14
                                    source: "go-down-symbolic"
                                    isMask: true
                                    color: root.textMuted
                                    rotation: devicesMenu.expanded ? 180 : 0
                                    Behavior on rotation { NumberAnimation { duration: 140; easing.type: Easing.OutCubic } }
                                }
                            }
                            HoverHandler { id: adHover; cursorShape: devicesMenu.hasOthers ? Qt.PointingHandCursor : Qt.ArrowCursor }
                            TapHandler {
                                onTapped: {
                                    if (devicesMenu.hasOthers) devicesMenu.expanded = !devicesMenu.expanded
                                }
                            }
                        }

                        // Collapsible list of other paired + nearby devices (scrollable cap prevents rail overflow)
                        Flickable {
                            visible: (devicesMenu.expanded && devicesMenu.hasOthers) || (root.phone === null && root.nearbyDevices.length > 0)
                            Layout.fillWidth: true
                            Layout.preferredHeight: Math.min(otherDevsCol.implicitHeight, 184)
                            contentHeight: otherDevsCol.implicitHeight
                            clip: true
                            boundsBehavior: Flickable.StopAtBounds

                            ColumnLayout {
                                id: otherDevsCol
                                width: parent.width
                                spacing: 4

                                Repeater {
                                    model: root.pairedDevices.filter(d => !root.phone || d.id !== root.phone.id)
                                    delegate: Rectangle {
                                        required property var modelData
                                        Layout.fillWidth: true
                                        implicitHeight: 42
                                        radius: 12
                                        color: odHover.hovered ? root.surfaceHover : "transparent"

                                        RowLayout {
                                            anchors.fill: parent
                                            anchors.leftMargin: 10
                                            anchors.rightMargin: 10
                                            spacing: 10
                                            ColumnLayout {
                                                Layout.fillWidth: true
                                                spacing: 1
                                                PC3.Label {
                                                    Layout.fillWidth: true
                                                    text: modelData.name
                                                    color: modelData.reachable ? root.textPrimary : root.textMuted
                                                    font.pixelSize: 12
                                                    font.weight: Font.Medium
                                                    elide: Text.ElideRight
                                                }
                                                PC3.Label {
                                                    Layout.fillWidth: true
                                                    text: {
                                                        if (!modelData.reachable) return "Offline"
                                                        let s = modelData.battery >= 0 ? (modelData.battery + "%") : "Connected"
                                                        if (modelData.usb) s += " · USB"
                                                        return s
                                                    }
                                                    color: root.textMuted
                                                    font.family: root.monoFamily
                                                    font.pixelSize: 10
                                                    elide: Text.ElideRight
                                                }
                                            }
                                        }
                                        HoverHandler { id: odHover; cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            onTapped: {
                                                devicesMenu.expanded = false
                                                root.selectDevice(modelData.id)
                                            }
                                        }
                                    }
                                }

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
                                                TapHandler {
                                                    onTapped: {
                                                        devicesMenu.expanded = false
                                                        root.startPairing(modelData)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        Layout.topMargin: 2; Layout.bottomMargin: 2
                        implicitHeight: 1
                        color: root.border
                    }

                    PC3.Label {
                        text: "PHONE"
                        color: root.textMuted
                        font.family: root.monoFamily
                        font.pixelSize: 10
                        font.letterSpacing: 1.4
                        Layout.leftMargin: 8
                    }

                    NavItem { viewId: "overview"; label: "Overview"; icon: "view-grid-symbolic" }
                    NavItem { visible: false; viewId: "display"; label: "Second monitor"; icon: "video-display" }
                    NavItem { viewId: "send"; label: "Send"; icon: "document-send" }
                    NavItem { viewId: "messages"; label: "Messages"; icon: "mail-message" }
                    NavItem { viewId: "media"; label: "Media & Sound"; icon: "audio-x-generic-symbolic" }
                    NavItem { viewId: "remote"; label: "Remote input"; icon: "input-mouse" }
                    NavItem {
                        viewId: "gamepads"
                        label: "Gamepads"
                        icon: "input-gaming"
                        count: root.gamepads.length > 0 ? String(root.gamepads.length) : ""
                    }

                    Item { Layout.fillHeight: true }

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 1
                        color: root.border
                    }

                    NavItem { viewId: "settings"; label: "Settings"; icon: "configure" }

                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: 10
                        spacing: 8
                        Rectangle {
                            implicitWidth: 7; implicitHeight: 7; radius: 3.5
                            color: root.serviceUp ? root.accent : root.danger
                        }
                        PC3.Label {
                            Layout.fillWidth: true
                            text: root.serviceUp ? "Running" : "Service stopped"
                            color: root.textMuted
                            font.pixelSize: 11
                        }
                    }
                }
            }

            // ---- Right pane ----
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // Compact top bar (panel popup mode)
                Rectangle {
                    visible: !shell.wide && root.pairing === null && !root.ringingOverlay
                    Layout.fillWidth: true
                    implicitHeight: 50
                    color: root.sidebarBg

                    Rectangle {
                        anchors.left: parent.left; anchors.right: parent.right; anchors.bottom: parent.bottom
                        height: 1; color: root.border
                    }

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10; anchors.rightMargin: 10
                        spacing: 3

                        component MiniTab: Rectangle {
                            property string viewId
                            property string icon
                            property string tip
                            readonly property bool active: root.activeView === viewId
                                || (viewId === "settings" && root.activeView === "about")
                            implicitWidth: 34; implicitHeight: 34; radius: 10
                            color: active ? root.tint(root.accent, 0.15) : "transparent"
                            Kirigami.Icon {
                                anchors.centerIn: parent
                                width: 17; height: 17
                                source: icon
                                isMask: true
                                color: active ? root.accentLight : root.textSecondary
                            }
                            PC3.ToolTip.text: tip
                            PC3.ToolTip.visible: mtHover.hovered
                            HoverHandler { id: mtHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: root.goTo(viewId) }
                        }

                        MiniTab { viewId: "devices"; icon: "smartphone"; tip: "Devices" }
                        MiniTab { viewId: "overview"; icon: "view-grid-symbolic"; tip: "Overview" }
                        MiniTab { visible: false; viewId: "display"; icon: "video-display"; tip: "Second monitor" }
                        MiniTab { viewId: "send"; icon: "document-send"; tip: "Send" }
                        MiniTab { viewId: "messages"; icon: "mail-message"; tip: "Messages" }
                        MiniTab { viewId: "media"; icon: "audio-x-generic-symbolic"; tip: "Media & Sound" }
                        MiniTab { viewId: "remote"; icon: "input-mouse"; tip: "Remote input" }
                        MiniTab { viewId: "gamepads"; icon: "input-gaming"; tip: "Gamepads" }
                        Item { Layout.fillWidth: true }
                        MiniTab { viewId: "settings"; icon: "configure"; tip: "Settings" }
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    color: root.bg
                    clip: true

                    Loader {
                        id: viewLoader
                        anchors.fill: parent
                        visible: root.pairing === null && !root.ringingOverlay
                        readonly property string currentView: root.activeView
                        onCurrentViewChanged: reload()
                        Component.onCompleted: reload()
                        function reload() { setSource(root.pageSource(root.activeView), { app: root }) }
                        onLoaded: {
                            if (item && "isWide" in item) item.isWide = Qt.binding(() => shell.wide)
                        }
                    }

                    // Full-screen pairing view (6-digit key + round buttons)
                    PairingPage {
                        anchors.fill: parent
                        visible: root.pairing !== null
                        app: root
                    }

                    // Ringing overlay
                    Rectangle {
                        visible: root.ringingOverlay && root.pairing === null
                        anchors.fill: parent
                        color: root.bg

                        ColumnLayout {
                            anchors.centerIn: parent
                            width: Math.min(parent.width - 64, 340)
                            spacing: 24

                            Item {
                                Layout.alignment: Qt.AlignHCenter
                                implicitWidth: 104; implicitHeight: 104
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 104; height: 104; radius: 52
                                    color: "transparent"
                                    border.width: 2; border.color: root.accent
                                    SequentialAnimation on scale {
                                        running: root.ringingOverlay
                                        loops: Animation.Infinite
                                        NumberAnimation { from: 1.0; to: 1.62; duration: 1400; easing.type: Easing.OutCubic }
                                    }
                                    SequentialAnimation on opacity {
                                        running: root.ringingOverlay
                                        loops: Animation.Infinite
                                        NumberAnimation { from: 0.9; to: 0.0; duration: 1400; easing.type: Easing.OutCubic }
                                    }
                                }
                                Rectangle {
                                    anchors.fill: parent; radius: 52
                                    color: root.surface
                                    border.width: 1; border.color: root.borderStrong
                                    Kirigami.Icon {
                                        anchors.centerIn: parent
                                        width: 38; height: 38
                                        source: "preferences-desktop-notification-bell"
                                        isMask: true
                                        color: root.accentLight
                                    }
                                }
                            }

                            PC3.Label {
                                Layout.fillWidth: true
                                horizontalAlignment: Text.AlignHCenter
                                text: root.phone ? ("Ringing " + root.phone.name) : "Ringing phone"
                                color: root.textPrimary
                                font.pixelSize: 20
                                font.weight: Font.Bold
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 12
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 46; radius: 23
                                    color: root.surface
                                    border.width: 1; border.color: root.tint(root.accent, 0.55)
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: "Ring again"
                                        color: root.accentLight
                                        font.pixelSize: 13; font.weight: Font.DemiBold
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: if (root.phone) root.ctl("find " + root.phone.id) }
                                }
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 46; radius: 23
                                    color: "#FFFFFF"
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: "Done"
                                        color: "#000000"
                                        font.pixelSize: 14; font.weight: Font.Bold
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: root.ringingOverlay = false }
                                }
                            }
                        }
                    }

                    // Bottom toast
                    Rectangle {
                        visible: root.notice !== ""
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 16
                        width: Math.min(parent.width - 40, toastText.implicitWidth + 32)
                        height: toastText.implicitHeight + 16
                        radius: height / 2
                        color: root.noticeIsError ? root.dangerBg : root.surfaceRaised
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
