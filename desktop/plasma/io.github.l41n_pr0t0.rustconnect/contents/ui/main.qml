/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Rust-connect's desktop panel (ADR-033): the phone at a glance, as quick-settings tiles. It
 * drives the running kdeconnect-rs service through `kdeconnect-rs ctl`, as a panel widget or,
 * with `plasmawindowed --statusnotifier`, as its own window with a tray icon.
 */
import QtQuick
import QtQuick.Layouts
import QtQuick.Dialogs
import org.kde.plasma.plasmoid
import org.kde.plasma.components as PC3
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami

PlasmoidItem {
    id: root

    // Lavender, the app icon's mid shade: the one accent.
    readonly property color accent: "#8E78D9"
    readonly property url mark: Qt.resolvedUrl("../icons/mark.svg")

    property bool serviceUp: true
    property var phone: null    // { id, name, reachable, battery, charging }
    property bool usb: false
    property bool mirroring: false
    property var media: null    // { player, playing, title, artist, volume }
    property string notice: ""

    Plasmoid.icon: "rust-connect"
    toolTipMainText: phone ? phone.name : "Rust-connect"
    toolTipSubText: statusText()

    function tint(c, a) { return Qt.rgba(c.r, c.g, c.b, a) }
    function q(s) { return "'" + String(s).replace(/'/g, "'\\''") + "'" }

    function statusText() {
        if (!serviceUp) return "Rust-connect isn't running"
        if (!phone) return "No paired phone"
        if (!phone.reachable) return "Not reachable"
        let s = "Connected"
        if (phone.battery >= 0) s += " · " + phone.battery + "%" + (phone.charging ? " charging" : "")
        if (usb) s += " · USB"
        return s
    }

    // ---- talking to the service ----------------------------------------------------------

    P5Support.DataSource {
        id: exec
        engine: "executable"
        property var callbacks: ({})
        onNewData: (source, data) => {
            const cb = callbacks[source]
            delete callbacks[source]
            disconnectSource(source)
            if (cb) cb(data["stdout"] || "")
        }
        function run(cmd, cb) {
            callbacks[cmd] = cb
            connectSource(cmd)
        }
    }

    function refresh() {
        exec.run("kdeconnect-rs ctl devices; kdeconnect-rs ctl usb", parseState)
    }

    function parseState(out) {
        const lines = out.split("\n")
        serviceUp = lines.some(l => l.startsWith("me "))
        const devs = []
        for (const l of lines) {
            const m = l.match(/^device (\S+) (\S+) (reachable|unreachable) v\d+ name=("(?:[^"\\]|\\.)*")(?: battery=(-?\d+) charging=(true|false))?/)
            if (m && m[2] === "Paired")
                devs.push({ id: m[1], reachable: m[3] === "reachable", name: JSON.parse(m[4]),
                            battery: m[5] !== undefined ? parseInt(m[5]) : -1, charging: m[6] === "true" })
        }
        // shortcut: shows the first reachable paired device; add a picker when people pair several phones.
        const p = devs.find(d => d.reachable) || devs[0] || null
        phone = p
        let u = false, mirr = false
        if (p) for (const l of lines) {
            const m = l.match(/^usb (\S+) (\S+) (\S+) device=(\S+)/)
            if (!m || m[4] !== p.id) continue
            if (m[2] === "device" && !m[1].includes(":")) u = true  // ip:port serials are Wi-Fi
            if (m[3] === "Mirroring") mirr = true
        }
        usb = u
        mirroring = mirr
        if (p && p.reachable) exec.run("kdeconnect-rs ctl mpris " + p.id + " status", parseMedia)
        else media = null
    }

    function parseMedia(out) {
        const m = out.match(/^mpris \S+ ("(?:[^"\\]|\\.)*") playing=(true|false) title=("(?:[^"\\]|\\.)*") artist=("(?:[^"\\]|\\.)*").* volume=(\d+)/m)
        media = m ? { player: JSON.parse(m[1]), playing: m[2] === "true", title: JSON.parse(m[3]),
                      artist: JSON.parse(m[4]), volume: parseInt(m[5]) } : null
    }

    // Runs one command for the phone; shows its error, if any, and refreshes soon after.
    function ctl(args, after) {
        exec.run("kdeconnect-rs ctl " + args, out => {
            const err = out.split("\n").find(l => l.startsWith("error ") || /^\S+-failed /.test(l))
            notice = err ? err.replace(/^error /, "") : ""
            if (after) after(out)
            soon.restart()
        })
    }

    Timer {
        interval: root.expanded ? 3000 : 15000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: root.refresh()
    }
    Timer { id: soon; interval: 1200; onTriggered: root.refresh() }

    FileDialog {
        id: files
        title: "Send to " + (root.phone ? root.phone.name : "phone")
        fileMode: FileDialog.OpenFiles
        onAccepted: {
            for (const url of selectedFiles)
                root.ctl("share " + root.phone.id + " " + root.q(decodeURIComponent(url.toString().replace(/^file:\/\//, ""))))
        }
    }

    // ---- the panel icon -------------------------------------------------------------------

    compactRepresentation: MouseArea {
        onClicked: root.expanded = !root.expanded
        Kirigami.Icon {
            anchors.fill: parent
            source: root.mark
            isMask: true
            color: root.phone && root.phone.reachable ? Kirigami.Theme.textColor : Kirigami.Theme.disabledTextColor
        }
    }

    // ---- the popup / window ---------------------------------------------------------------

    component Card: Rectangle {
        radius: Kirigami.Units.gridUnit * 0.75
        color: root.tint(Kirigami.Theme.textColor, 0.05)
        border.width: 1
        border.color: root.tint(Kirigami.Theme.textColor, 0.09)
    }

    component Tile: Card {
        id: tile
        property string label
        property string icon
        property bool active: false
        signal activated()
        Layout.fillWidth: true
        Layout.preferredHeight: Kirigami.Units.gridUnit * 5
        color: hover.hovered ? root.tint(Kirigami.Theme.textColor, 0.10) : root.tint(Kirigami.Theme.textColor, 0.05)
        opacity: enabled ? 1 : 0.4
        scale: tap.pressed ? 0.97 : 1
        Behavior on scale { NumberAnimation { duration: Kirigami.Units.shortDuration } }
        Accessible.role: Accessible.Button
        Accessible.name: label
        Accessible.onPressAction: activated()

        ColumnLayout {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.smallSpacing * 2
            spacing: Kirigami.Units.smallSpacing
            Rectangle {
                Layout.alignment: Qt.AlignHCenter
                implicitWidth: Kirigami.Units.gridUnit * 2.2
                implicitHeight: implicitWidth
                radius: width / 2
                color: tile.active ? root.accent : root.tint(Kirigami.Theme.textColor, 0.10)
                Kirigami.Icon {
                    anchors.centerIn: parent
                    implicitWidth: Kirigami.Units.iconSizes.smallMedium
                    implicitHeight: implicitWidth
                    source: tile.icon
                    isMask: true
                    color: tile.active ? "white" : Kirigami.Theme.textColor
                }
            }
            PC3.Label {
                Layout.fillWidth: true
                text: tile.label
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                font.weight: Font.DemiBold
                font.pointSize: Kirigami.Theme.smallFont.pointSize
            }
        }
        HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
        TapHandler { id: tap; onTapped: tile.activated() }
    }

    fullRepresentation: ColumnLayout {
        Layout.preferredWidth: Kirigami.Units.gridUnit * 24
        Layout.minimumWidth: Kirigami.Units.gridUnit * 20
        spacing: Kirigami.Units.largeSpacing

        // The phone
        Card {
            Layout.fillWidth: true
            Layout.preferredHeight: Kirigami.Units.gridUnit * 3.5
            RowLayout {
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing
                spacing: Kirigami.Units.largeSpacing
                Rectangle {
                    implicitWidth: Kirigami.Units.gridUnit * 2.2
                    implicitHeight: implicitWidth
                    radius: width / 2
                    color: root.phone && root.phone.reachable ? root.accent : root.tint(Kirigami.Theme.textColor, 0.10)
                    Kirigami.Icon {
                        anchors.centerIn: parent
                        implicitWidth: Kirigami.Units.iconSizes.smallMedium
                        implicitHeight: implicitWidth
                        source: root.mark
                        isMask: true
                        color: root.phone && root.phone.reachable ? "white" : Kirigami.Theme.textColor
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0
                    PC3.Label {
                        Layout.fillWidth: true
                        text: root.phone ? root.phone.name : "Rust-connect"
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    PC3.Label {
                        Layout.fillWidth: true
                        text: root.statusText()
                        opacity: 0.7
                        font.pointSize: Kirigami.Theme.smallFont.pointSize
                        elide: Text.ElideRight
                    }
                }
                PC3.ToolButton {
                    icon.name: "view-refresh"
                    display: PC3.AbstractButton.IconOnly
                    text: "Look for devices"
                    PC3.ToolTip.text: text
                    PC3.ToolTip.visible: hovered
                    onClicked: root.ctl("refresh")
                }
            }
        }

        // Not running, or nothing paired: say what to do.
        Card {
            visible: !root.serviceUp || !root.phone
            Layout.fillWidth: true
            Layout.preferredHeight: help.implicitHeight + Kirigami.Units.largeSpacing * 2
            ColumnLayout {
                id: help
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing
                PC3.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.WordWrap
                    text: !root.serviceUp
                        ? "The Rust-connect service isn't running on this computer."
                        : "No phone is paired yet. Open Rust-connect on your phone, tap this computer under Nearby, then Pair."
                }
                PC3.Button {
                    visible: !root.serviceUp
                    text: "Start it"
                    icon.name: "media-playback-start"
                    onClicked: exec.run("systemctl --user start kdeconnect-rs", () => soon.restart())
                }
            }
        }

        // Actions
        GridLayout {
            visible: root.phone !== null
            enabled: root.phone !== null && root.phone.reachable
            Layout.fillWidth: true
            columns: 4
            columnSpacing: Kirigami.Units.smallSpacing * 2
            rowSpacing: Kirigami.Units.smallSpacing * 2

            Tile { label: "Ping"; icon: "dialog-messages"; onActivated: root.ctl("ping " + root.phone.id) }
            Tile { label: "Find phone"; icon: "preferences-desktop-notification-bell"; onActivated: root.ctl("find " + root.phone.id) }
            Tile {
                label: "Clipboard"
                icon: "edit-paste"
                onActivated: root.ctl("clip \"$(wl-paste -n 2>/dev/null || xclip -o -selection clipboard 2>/dev/null)\"")
            }
            Tile { label: "Send file"; icon: "document-send"; onActivated: files.open() }
            Tile {
                label: "Files"
                icon: "folder-open"
                onActivated: root.ctl("browse " + root.phone.id, out => {
                    const m = out.match(/^browse-(?:mounted|folder) \S+ (?:"(?:[^"\\]|\\.)*" )?("(?:[^"\\]|\\.)*")/m)
                    if (m) exec.run("xdg-open " + root.q(JSON.parse(m[1])), null)
                })
            }
            // Only while the phone is plugged in here, or mirrored.
            Tile { visible: root.usb && !root.mirroring; label: "Mirror"; icon: "video-display"; onActivated: root.ctl("mirror " + root.phone.id) }
            Tile {
                visible: root.usb && !root.mirroring
                label: "Camera"
                icon: "camera-photo"
                onActivated: root.ctl("mirror " + root.phone.id + " --video-source=camera --camera-facing=back --no-audio")
            }
            Tile { visible: root.usb && !root.mirroring; label: "Sound"; icon: "audio-speakers-symbolic"; onActivated: root.ctl("mirror-audio " + root.phone.id) }
            Tile { visible: root.usb && !root.mirroring; label: "Wi-Fi mirror"; icon: "network-wireless"; onActivated: root.ctl("mirror-wifi " + root.phone.id) }
            Tile { visible: root.mirroring; active: true; label: "Stop"; icon: "media-playback-stop"; onActivated: root.ctl("mirror-stop " + root.phone.id) }
        }

        // The phone's media
        Card {
            visible: root.phone !== null && root.phone.reachable
            Layout.fillWidth: true
            Layout.preferredHeight: mediaCol.implicitHeight + Kirigami.Units.largeSpacing * 2
            ColumnLayout {
                id: mediaCol
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing
                RowLayout {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.largeSpacing
                    Kirigami.Icon {
                        implicitWidth: Kirigami.Units.iconSizes.medium
                        implicitHeight: implicitWidth
                        source: "audio-x-generic-symbolic"
                        isMask: true
                        color: Kirigami.Theme.textColor
                        opacity: root.media ? 1 : 0.4
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        PC3.Label {
                            Layout.fillWidth: true
                            text: root.media ? (root.media.title || root.media.player) : "Nothing playing on the phone"
                            font.weight: Font.DemiBold
                            elide: Text.ElideRight
                            opacity: root.media ? 1 : 0.6
                        }
                        PC3.Label {
                            Layout.fillWidth: true
                            visible: root.media !== null && root.media.artist !== ""
                            text: root.media ? root.media.artist : ""
                            opacity: 0.7
                            font.pointSize: Kirigami.Theme.smallFont.pointSize
                            elide: Text.ElideRight
                        }
                    }
                    PC3.ToolButton {
                        enabled: root.media !== null
                        icon.name: "media-skip-backward"
                        display: PC3.AbstractButton.IconOnly
                        text: "Previous"
                        onClicked: root.ctl("mpris " + root.phone.id + " previous")
                    }
                    PC3.ToolButton {
                        enabled: root.media !== null
                        icon.name: root.media && root.media.playing ? "media-playback-pause" : "media-playback-start"
                        display: PC3.AbstractButton.IconOnly
                        text: root.media && root.media.playing ? "Pause" : "Play"
                        onClicked: root.ctl("mpris " + root.phone.id + " play-pause")
                    }
                    PC3.ToolButton {
                        enabled: root.media !== null
                        icon.name: "media-skip-forward"
                        display: PC3.AbstractButton.IconOnly
                        text: "Next"
                        onClicked: root.ctl("mpris " + root.phone.id + " next")
                    }
                }
                RowLayout {
                    visible: root.media !== null
                    Layout.fillWidth: true
                    Kirigami.Icon {
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                        source: "audio-volume-medium"
                    }
                    PC3.Slider {
                        id: volume
                        Layout.fillWidth: true
                        from: 0
                        to: 100
                        stepSize: 1
                        value: root.media ? root.media.volume : 0
                        onMoved: volumeSend.restart()
                        Timer { id: volumeSend; interval: 250; onTriggered: root.ctl("mpris " + root.phone.id + " volume " + Math.round(volume.value)) }
                    }
                }
            }
        }

        // Keeps the cards together at the top when the window is taller.
        Item { Layout.fillHeight: true }

        PC3.Label {
            visible: root.notice !== ""
            Layout.fillWidth: true
            text: root.notice
            color: Kirigami.Theme.negativeTextColor
            wrapMode: Text.WordWrap
            font.pointSize: Kirigami.Theme.smallFont.pointSize
        }
    }
}
