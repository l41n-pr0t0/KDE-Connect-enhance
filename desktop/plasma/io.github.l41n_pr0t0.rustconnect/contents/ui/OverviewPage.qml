/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Desktop Overview: a real desktop->phone control center.
 * No Lock/Unlock PC chips here (those control the PC from the phone and live under Settings).
 */
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.plasma.components as PC3
import org.kde.kirigami as Kirigami

Rectangle {
    id: page
    required property var app
    property bool isWide: true
    color: app.bg

    readonly property var dev: app.phone
    readonly property bool online: dev !== null && dev.reachable

    component ActionTile: Rectangle {
        id: at
        property string label
        property string sublabel: ""
        property string icon
        property bool active: false
        signal activated()

        Layout.fillWidth: true
        implicitHeight: sublabel !== "" ? 62 : 48
        radius: 14
        color: active
            ? app.tint(app.accent, 0.16)
            : (atTap.pressed ? app.surfacePressed : (atHover.hovered ? app.surfaceHover : app.surfaceRaised))
        border.width: 1
        border.color: active ? app.accent : (atHover.hovered ? app.borderStrong : app.border)
        opacity: enabled ? 1 : 0.42

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            spacing: 10
            Kirigami.Icon {
                implicitWidth: 18; implicitHeight: 18
                source: at.icon
                isMask: true
                color: at.active ? app.accent : app.textPrimary
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 1
                PC3.Label {
                    Layout.fillWidth: true
                    text: at.label
                    color: app.textPrimary
                    font.pixelSize: 13
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                PC3.Label {
                    visible: at.sublabel !== ""
                    Layout.fillWidth: true
                    text: at.sublabel
                    color: app.textMuted
                    font.pixelSize: 11
                    elide: Text.ElideRight
                }
            }
        }
        HoverHandler { id: atHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { id: atTap; onTapped: if (at.enabled) at.activated() }
    }

    component TogglePill: Rectangle {
        id: tp
        property string label
        property string settingKey
        Layout.fillWidth: true
        implicitHeight: 42
        radius: 12
        color: app.surfaceRaised
        border.width: 1
        border.color: app.border

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 8
            spacing: 8
            PC3.Label {
                Layout.fillWidth: true
                text: tp.label
                color: app.textPrimary
                font.pixelSize: 12
                font.weight: Font.Medium
                elide: Text.ElideRight
            }
            Rectangle {
                implicitWidth: 38; implicitHeight: 26; radius: 8
                color: onHover.hovered ? app.tint(app.accent, 0.25) : app.surface
                border.width: 1; border.color: onHover.hovered ? app.accent : app.borderStrong
                PC3.Label {
                    anchors.centerIn: parent
                    text: "On"
                    color: app.textPrimary
                    font.pixelSize: 11
                    font.weight: Font.DemiBold
                }
                HoverHandler { id: onHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: if (page.dev) app.phoneToggle(page.dev.id, tp.settingKey, true) }
            }
            Rectangle {
                implicitWidth: 38; implicitHeight: 26; radius: 8
                color: offHover.hovered ? app.surfaceHover : app.surface
                border.width: 1; border.color: app.borderStrong
                PC3.Label {
                    anchors.centerIn: parent
                    text: "Off"
                    color: app.textSecondary
                    font.pixelSize: 11
                    font.weight: Font.Medium
                }
                HoverHandler { id: offHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: if (page.dev) app.phoneToggle(page.dev.id, tp.settingKey, false) }
            }
        }
    }

    Flickable {
        anchors.fill: parent
        anchors.margins: 22
        contentHeight: col.implicitHeight + 16
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        ColumnLayout {
            id: col
            width: parent.width
            spacing: 16

            // Service down recovery
            Rectangle {
                visible: !app.serviceUp
                Layout.fillWidth: true
                implicitHeight: svcRow.implicitHeight + 28
                radius: 18
                color: app.surface
                border.width: 1; border.color: app.danger
                RowLayout {
                    id: svcRow
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 12
                    PC3.Label {
                        Layout.fillWidth: true
                        text: "The kdeconnect-rs service isn't running."
                        color: app.textPrimary
                        font.pixelSize: 13
                        wrapMode: Text.WordWrap
                    }
                    Rectangle {
                        implicitWidth: 96; implicitHeight: 36; radius: 18
                        color: app.textPrimary
                        PC3.Label {
                            anchors.centerIn: parent
                            text: "Start it"
                            color: "#000000"
                            font.pixelSize: 12
                            font.weight: Font.Bold
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: app.runLocalShell("systemctl --user start kdeconnect-rs", () => app.refresh(true)) }
                    }
                }
            }

            // No paired phone empty state
            Rectangle {
                visible: app.serviceUp && !page.dev
                Layout.fillWidth: true
                implicitHeight: noDevCol.implicitHeight + 40
                radius: 20
                color: app.surface
                border.width: 1; border.color: app.border
                ColumnLayout {
                    id: noDevCol
                    anchors.fill: parent
                    anchors.margins: 20
                    spacing: 10
                    PC3.Label {
                        text: "No phone paired yet"
                        color: app.textPrimary
                        font.pixelSize: 18
                        font.weight: Font.Bold
                    }
                    PC3.Label {
                        Layout.fillWidth: true
                        text: "Open Rust-connect on your phone on the same Wi-Fi, then click Pair under Devices."
                        color: app.textSecondary
                        font.pixelSize: 13
                        wrapMode: Text.WordWrap
                    }
                }
            }

            // ---- Header: selected phone + quick actions (Ping, Ring) ----
            RowLayout {
                visible: page.dev !== null
                Layout.fillWidth: true
                spacing: 14

                Rectangle {
                    implicitWidth: 50; implicitHeight: 50; radius: 15
                    color: app.surface
                    border.width: 1; border.color: app.border
                    Kirigami.Icon {
                        anchors.centerIn: parent
                        width: 24; height: 24
                        source: "smartphone"
                        isMask: true
                        color: page.online ? app.textPrimary : app.textMuted
                    }
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 3
                    PC3.Label {
                        Layout.fillWidth: true
                        text: page.dev ? page.dev.name : ""
                        color: app.textPrimary
                        font.pixelSize: 24
                        font.weight: Font.Bold
                        elide: Text.ElideRight
                    }
                    RowLayout {
                        spacing: 6
                        Rectangle {
                            implicitWidth: 7; implicitHeight: 7; radius: 3.5
                            color: page.online ? app.accent : app.textMuted
                        }
                        PC3.Label {
                            Layout.fillWidth: true
                            text: app.statusText(page.dev)
                            color: app.textSecondary
                            font.pixelSize: 13
                            elide: Text.ElideRight
                        }
                    }
                }

                Rectangle {
                    enabled: page.online
                    opacity: enabled ? 1 : 0.4
                    implicitWidth: 80; implicitHeight: 38; radius: 19
                    color: pingHover.hovered ? app.surfaceHover : app.surface
                    border.width: 1; border.color: app.borderStrong
                    RowLayout {
                        anchors.centerIn: parent
                        spacing: 6
                        Kirigami.Icon {
                            implicitWidth: 15; implicitHeight: 15
                            source: "dialog-messages"
                            isMask: true
                            color: app.textPrimary
                        }
                        PC3.Label {
                            text: "Ping"
                            color: app.textPrimary
                            font.pixelSize: 12
                            font.weight: Font.DemiBold
                        }
                    }
                    HoverHandler { id: pingHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.online && page.dev) app.ctl("ping " + page.dev.id, null, "Ping sent to " + page.dev.name) }
                }

                Rectangle {
                    enabled: page.online
                    opacity: enabled ? 1 : 0.4
                    implicitWidth: 102; implicitHeight: 38; radius: 19
                    color: ringHover.hovered ? app.tint(app.accent, 0.22) : app.surface
                    border.width: 1; border.color: ringHover.hovered ? app.accent : app.borderStrong
                    RowLayout {
                        anchors.centerIn: parent
                        spacing: 6
                        Kirigami.Icon {
                            implicitWidth: 15; implicitHeight: 15
                            source: "preferences-desktop-notification-bell"
                            isMask: true
                            color: app.accent
                        }
                        PC3.Label {
                            text: "Ring phone"
                            color: app.textPrimary
                            font.pixelSize: 12
                            font.weight: Font.DemiBold
                        }
                    }
                    HoverHandler { id: ringHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.online && page.dev) app.ringPhone(page.dev.id) }
                }
            }

            // ---- Primary action row: Send files (white CTA) + Browse files + Send clipboard ----
            GridLayout {
                visible: page.dev !== null
                Layout.fillWidth: true
                columns: page.isWide ? 3 : 1
                columnSpacing: 10
                rowSpacing: 10
                enabled: page.online
                opacity: enabled ? 1 : 0.45

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 50
                    radius: 16
                    color: sfTap.pressed ? "#E4E4E7" : (sfHover.hovered ? "#F4F4F5" : app.textPrimary)
                    RowLayout {
                        anchors.centerIn: parent
                        spacing: 8
                        Kirigami.Icon {
                            implicitWidth: 18; implicitHeight: 18
                            source: "document-send"
                            isMask: true
                            color: "#000000"
                        }
                        PC3.Label {
                            text: "Send files"
                            color: "#000000"
                            font.pixelSize: 14
                            font.weight: Font.Bold
                        }
                    }
                    HoverHandler { id: sfHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { id: sfTap; onTapped: if (page.online) app.goTo("send") }
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 50
                    radius: 16
                    color: bfHover.hovered ? app.surfaceHover : app.surface
                    border.width: 1; border.color: bfHover.hovered ? app.borderStrong : app.border
                    RowLayout {
                        anchors.centerIn: parent
                        spacing: 8
                        Kirigami.Icon {
                            implicitWidth: 18; implicitHeight: 18
                            source: "folder-open"
                            isMask: true
                            color: app.textPrimary
                        }
                        PC3.Label {
                            text: "Browse files"
                            color: app.textPrimary
                            font.pixelSize: 14
                            font.weight: Font.DemiBold
                        }
                    }
                    HoverHandler { id: bfHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.online && page.dev) app.browsePhoneFiles(page.dev.id) }
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 50
                    radius: 16
                    color: cbHover.hovered ? app.surfaceHover : app.surface
                    border.width: 1; border.color: cbHover.hovered ? app.borderStrong : app.border
                    RowLayout {
                        anchors.centerIn: parent
                        spacing: 8
                        Kirigami.Icon {
                            implicitWidth: 18; implicitHeight: 18
                            source: "edit-paste"
                            isMask: true
                            color: app.textPrimary
                        }
                        PC3.Label {
                            text: "Send clipboard"
                            color: app.textPrimary
                            font.pixelSize: 14
                            font.weight: Font.DemiBold
                        }
                    }
                    HoverHandler { id: cbHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.online) app.sendClipboard() }
                }
            }

            // ---- Two-column desktop cards: Screen & Mirror | Now Playing ----
            GridLayout {
                visible: page.dev !== null
                Layout.fillWidth: true
                columns: page.isWide ? 2 : 1
                columnSpacing: 14
                rowSpacing: 14

                // Screen & Mirror card
                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    implicitHeight: mirrorCol.implicitHeight + 30
                    radius: 20
                    color: app.surface
                    border.width: 1; border.color: app.border

                    ColumnLayout {
                        id: mirrorCol
                        anchors.fill: parent
                        anchors.margins: 15
                        spacing: 10

                        PC3.Label {
                            text: "SCREEN & AUDIO"
                            color: app.textMuted
                            font.family: app.monoFamily
                            font.pixelSize: 10
                            font.letterSpacing: 1.4
                        }

                        GridLayout {
                            Layout.fillWidth: true
                            columns: 2
                            columnSpacing: 8
                            rowSpacing: 8
                            enabled: page.online

                            ActionTile {
                                visible: false // hidden until the phone has its own viewer (issue #13)
                                active: app.displayStatus !== null && app.displayStatus.active
                                label: app.displayStatus && app.displayStatus.connected ? "Extended" : "Second monitor"
                                sublabel: app.displayStatus && app.displayStatus.active ? "Open display setup" : "Extend desktop"
                                icon: "video-display"
                                onActivated: app.goTo("display")
                            }
                            ActionTile {
                                visible: !app.mirroring
                                label: "Wi-Fi mirror"
                                sublabel: "Wireless screen"
                                icon: "network-wireless"
                                onActivated: if (page.dev) app.ctl("mirror-wifi " + page.dev.id, null, "Starting Wi-Fi mirror…")
                            }
                            ActionTile {
                                visible: app.mirroring
                                active: true
                                label: "Stop mirror"
                                sublabel: "Mirror active"
                                icon: "media-playback-stop"
                                onActivated: if (page.dev) app.ctl("mirror-stop " + page.dev.id, null, "Mirror stopped")
                            }
                            ActionTile {
                                label: app.soundOnPhone ? "Sound: Phone" : "PC sound to phone"
                                sublabel: app.soundOnPhone ? "Tap to return" : "Stream PipeWire"
                                icon: "audio-speakers-symbolic"
                                active: app.soundOnPhone
                                onActivated: if (page.dev) app.toggleSoundPhone(page.dev.id)
                            }
                            ActionTile {
                                visible: app.usb && !app.mirroring
                                label: "USB mirror"
                                sublabel: "Wired scrcpy"
                                icon: "video-display"
                                onActivated: if (page.dev) app.ctl("mirror " + page.dev.id, null, "Starting USB mirror…")
                            }
                            ActionTile {
                                visible: app.usb && !app.mirroring
                                label: "Phone camera"
                                sublabel: "Back camera feed"
                                icon: "camera-photo"
                                onActivated: if (page.dev) app.ctl("mirror " + page.dev.id + " --video-source=camera --camera-facing=back --no-audio", null, "Opening camera…")
                            }
                            ActionTile {
                                visible: app.usb && !app.mirroring
                                label: "Phone audio"
                                sublabel: "Listen on PC"
                                icon: "audio-input-microphone"
                                onActivated: if (page.dev) app.ctl("mirror-audio " + page.dev.id, null, "Playing phone audio…")
                            }
                        }
                    }
                }

                // Inline Now Playing card
                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    implicitHeight: npCol.implicitHeight + 30
                    radius: 20
                    color: app.surface
                    border.width: 1
                    border.color: app.media && app.media.playing ? app.tint(app.accent, 0.45) : app.border

                    ColumnLayout {
                        id: npCol
                        anchors.fill: parent
                        anchors.margins: 15
                        spacing: 10

                        RowLayout {
                            Layout.fillWidth: true
                            PC3.Label {
                                text: "PHONE MEDIA"
                                color: app.textMuted
                                font.family: app.monoFamily
                                font.pixelSize: 10
                                font.letterSpacing: 1.4
                            }
                            Item { Layout.fillWidth: true }
                            PC3.Label {
                                text: "Full player"
                                color: app.accent
                                font.pixelSize: 11
                                font.weight: Font.DemiBold
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.goTo("media") }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12
                            Rectangle {
                                implicitWidth: 46; implicitHeight: 46; radius: 14
                                color: app.surfaceRaised
                                border.width: 1; border.color: app.border
                                Kirigami.Icon {
                                    anchors.centerIn: parent
                                    width: 22; height: 22
                                    source: "audio-x-generic-symbolic"
                                    isMask: true
                                    color: app.media && app.media.playing ? app.accent : app.textMuted
                                }
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                PC3.Label {
                                    Layout.fillWidth: true
                                    text: app.media ? (app.media.title || app.media.player) : "Nothing playing on phone"
                                    color: app.media ? app.textPrimary : app.textSecondary
                                    font.pixelSize: 14
                                    font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                }
                                PC3.Label {
                                    Layout.fillWidth: true
                                    text: app.media && app.media.artist !== "" ? app.media.artist : (app.media ? app.media.player : "Start media on your phone")
                                    color: app.textMuted
                                    font.pixelSize: 12
                                    elide: Text.ElideRight
                                }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            enabled: app.media !== null && page.online
                            opacity: enabled ? 1 : 0.35

                            Rectangle {
                                implicitWidth: 34; implicitHeight: 34; radius: 17
                                color: app.surfaceRaised
                                border.width: 1; border.color: app.border
                                Kirigami.Icon {
                                    anchors.centerIn: parent
                                    width: 16; height: 16
                                    source: "media-skip-backward"
                                    isMask: true
                                    color: app.textPrimary
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("previous") }
                            }
                            Rectangle {
                                implicitWidth: 40; implicitHeight: 40
                                radius: app.media && app.media.playing ? 20 : 12
                                color: app.textPrimary
                                Kirigami.Icon {
                                    anchors.centerIn: parent
                                    width: 18; height: 18
                                    source: app.media && app.media.playing ? "media-playback-pause" : "media-playback-start"
                                    isMask: true
                                    color: "#000000"
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("play-pause") }
                            }
                            Rectangle {
                                implicitWidth: 34; implicitHeight: 34; radius: 17
                                color: app.surfaceRaised
                                border.width: 1; border.color: app.border
                                Kirigami.Icon {
                                    anchors.centerIn: parent
                                    width: 16; height: 16
                                    source: "media-skip-forward"
                                    isMask: true
                                    color: app.textPrimary
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("next") }
                            }

                            Kirigami.Icon {
                                Layout.leftMargin: 6
                                implicitWidth: 16; implicitHeight: 16
                                source: "audio-volume-medium"
                                isMask: true
                                color: app.textSecondary
                            }
                            QQC2.Slider {
                                id: npVol
                                Layout.fillWidth: true
                                visible: app.media === null || app.media.volume >= 0
                                from: 0; to: 100; stepSize: 1
                                value: app.media ? app.media.volume : 0
                                onMoved: npVolSend.restart()
                                Timer {
                                    id: npVolSend; interval: 220
                                    onTriggered: app.mediaCtl("volume " + Math.round(npVol.value))
                                }
                                background: Rectangle {
                                    x: npVol.leftPadding
                                    y: npVol.topPadding + npVol.availableHeight / 2 - height / 2
                                    width: npVol.availableWidth
                                    height: 4; radius: 2
                                    color: app.borderStrong
                                    Rectangle {
                                        width: npVol.visualPosition * parent.width
                                        height: parent.height; radius: 2
                                        color: app.accent
                                    }
                                }
                                handle: Rectangle {
                                    x: npVol.leftPadding + npVol.visualPosition * (npVol.availableWidth - width)
                                    y: npVol.topPadding + npVol.availableHeight / 2 - height / 2
                                    width: 12; height: 12; radius: 6
                                    color: app.textPrimary
                                }
                            }
                        }
                    }
                }
            }

            // ---- Phone Quick Toggles (desktop -> phone via adb phone-set) ----
            Rectangle {
                visible: page.dev !== null
                Layout.fillWidth: true
                implicitHeight: togCol.implicitHeight + 30
                radius: 20
                color: app.surface
                border.width: 1; border.color: app.border

                ColumnLayout {
                    id: togCol
                    anchors.fill: parent
                    anchors.margins: 15
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        PC3.Label {
                            text: "PHONE TOGGLES"
                            color: app.textMuted
                            font.family: app.monoFamily
                            font.pixelSize: 10
                            font.letterSpacing: 1.4
                        }
                        Item { Layout.fillWidth: true }
                        PC3.Label {
                            visible: !app.usb
                            text: "Uses USB or Wi-Fi adb"
                            color: app.textMuted
                            font.pixelSize: 11
                        }
                    }

                    GridLayout {
                        Layout.fillWidth: true
                        columns: page.isWide ? 3 : 1
                        columnSpacing: 8
                        rowSpacing: 8
                        enabled: page.online

                        TogglePill { label: "Do Not Disturb"; settingKey: "dnd" }
                        TogglePill { label: "Wi-Fi"; settingKey: "wifi" }
                        TogglePill { label: "Bluetooth"; settingKey: "bluetooth" }
                        TogglePill { label: "Mobile data"; settingKey: "data" }
                        TogglePill { label: "Location"; settingKey: "location" }
                    }
                }
            }

            // Bottom subtle status bar (queue / PC ring stop / unmount)
            RowLayout {
                visible: app.queueItems.length > 0 || page.dev !== null
                Layout.fillWidth: true
                spacing: 12
                PC3.Label {
                    visible: app.queueItems.length > 0
                    text: app.queueItems.length + " queued for reconnect"
                    color: app.accent
                    font.pixelSize: 12
                    font.weight: Font.Medium
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: app.goTo("send") }
                }
                Item { Layout.fillWidth: true }
                PC3.Label {
                    visible: page.dev !== null
                    text: "Stop PC ring"
                    color: app.textMuted
                    font.pixelSize: 12
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: app.ctl("found", null, "Stopped PC ring") }
                }
                PC3.Label {
                    visible: page.dev !== null
                    text: "Unmount files"
                    color: app.textMuted
                    font.pixelSize: 12
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.dev) app.ctl("unmount " + page.dev.id, null, "Unmounted") }
                }
            }
        }
    }
}
