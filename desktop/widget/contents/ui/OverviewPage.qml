/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Desktop Overview matching approved Phase 7 mock-up.
 * USB-only tiles appear only while USB is plugged in; Phone Controls appear only while adb is attached.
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
        property string icon
        property bool active: false
        property bool big: false
        signal activated()

        Layout.fillWidth: true
        implicitHeight: big ? 76 : 44
        radius: 16
        color: active
            ? app.tint(app.accent, 0.15)
            : (atTap.pressed ? app.surfacePressed : (atHover.hovered ? app.surfaceHover : app.surface))
        border.width: 1
        border.color: active ? app.tint(app.accent, 0.55) : (atHover.hovered ? app.borderStrong : app.border)
        opacity: enabled ? 1 : 0.36

        ColumnLayout {
            visible: at.big
            anchors.fill: parent
            anchors.leftMargin: 14; anchors.rightMargin: 14
            anchors.topMargin: 13; anchors.bottomMargin: 13
            Kirigami.Icon {
                implicitWidth: 18; implicitHeight: 18
                source: at.icon
                isMask: true
                color: at.active ? app.accentLight : app.textPrimary
            }
            Item { Layout.fillHeight: true }
            PC3.Label {
                Layout.fillWidth: true
                text: at.label
                color: app.textPrimary
                font.pixelSize: 13
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
        }

        RowLayout {
            visible: !at.big
            anchors.fill: parent
            anchors.leftMargin: 13; anchors.rightMargin: 13
            spacing: 10
            Kirigami.Icon {
                implicitWidth: 17; implicitHeight: 17
                source: at.icon
                isMask: true
                color: at.active ? app.accentLight : app.textPrimary
            }
            PC3.Label {
                Layout.fillWidth: true
                text: at.label
                color: app.textPrimary
                font.pixelSize: 13
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
        }

        HoverHandler { id: atHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { id: atTap; onTapped: if (at.enabled) at.activated() }
    }

    component ToggleRow: Rectangle {
        id: tr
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
            anchors.leftMargin: 12; anchors.rightMargin: 9
            spacing: 6
            PC3.Label {
                Layout.fillWidth: true
                text: tr.label
                color: app.textPrimary
                font.pixelSize: 12
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
            Rectangle {
                implicitWidth: 36; implicitHeight: 26; radius: 8
                color: onHover.hovered ? app.surfaceHover : app.surface
                border.width: 1; border.color: onHover.hovered ? app.tint(app.accent, 0.55) : app.borderStrong
                PC3.Label { anchors.centerIn: parent; text: "On"; color: app.textSecondary; font.pixelSize: 11; font.weight: Font.DemiBold }
                HoverHandler { id: onHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: if (page.dev) app.phoneToggle(page.dev.id, tr.settingKey, true) }
            }
            Rectangle {
                implicitWidth: 36; implicitHeight: 26; radius: 8
                color: offHover.hovered ? app.surfaceHover : app.surface
                border.width: 1; border.color: offHover.hovered ? app.tint(app.accent, 0.55) : app.borderStrong
                PC3.Label { anchors.centerIn: parent; text: "Off"; color: app.textSecondary; font.pixelSize: 11; font.weight: Font.DemiBold }
                HoverHandler { id: offHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: if (page.dev) app.phoneToggle(page.dev.id, tr.settingKey, false) }
            }
        }
    }

    // Service stopped state
    ColumnLayout {
        visible: !app.serviceUp
        anchors.centerIn: parent
        spacing: 16
        KLogo {
            Layout.alignment: Qt.AlignHCenter
            implicitWidth: 52; implicitHeight: 52
            dark: app.accentDark; mid: app.accent; light: app.accentLight
        }
        PC3.Label {
            Layout.alignment: Qt.AlignHCenter
            text: "Service stopped"
            color: app.textPrimary
            font.pixelSize: 18; font.weight: Font.Bold
        }
        Rectangle {
            Layout.alignment: Qt.AlignHCenter
            implicitWidth: 138; implicitHeight: 44; radius: 22
            color: "#FFFFFF"
            PC3.Label { anchors.centerIn: parent; text: "Start service"; color: "#000000"; font.pixelSize: 14; font.weight: Font.Bold }
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: app.runLocalShell("systemctl --user start klink", () => app.refresh(true)) }
        }
    }

    // No paired phone state
    ColumnLayout {
        visible: app.serviceUp && !page.dev
        anchors.centerIn: parent
        spacing: 16
        KLogo {
            Layout.alignment: Qt.AlignHCenter
            implicitWidth: 52; implicitHeight: 52
            dark: app.accentDark; mid: app.accent; light: app.accentLight
        }
        PC3.Label {
            Layout.alignment: Qt.AlignHCenter
            text: "No paired phone"
            color: app.textPrimary
            font.pixelSize: 18; font.weight: Font.Bold
        }
        Rectangle {
            Layout.alignment: Qt.AlignHCenter
            implicitWidth: 138; implicitHeight: 40; radius: 20
            color: app.surface
            border.width: 1; border.color: app.borderStrong
            PC3.Label { anchors.centerIn: parent; text: "Open Devices"; color: app.textPrimary; font.pixelSize: 13; font.weight: Font.DemiBold }
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: app.goTo("devices") }
        }
    }

    Flickable {
        visible: app.serviceUp && page.dev !== null
        anchors.fill: parent
        anchors.margins: page.isWide ? 24 : 16
        contentHeight: col.implicitHeight + 12
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        ColumnLayout {
            id: col
            width: parent.width
            spacing: 14

            // Hero row
            RowLayout {
                Layout.fillWidth: true
                spacing: 14

                Rectangle {
                    implicitWidth: 52; implicitHeight: 52; radius: 16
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
                        font.pixelSize: page.isWide ? 24 : 20
                        font.weight: Font.Bold
                        elide: Text.ElideRight
                    }
                    RowLayout {
                        spacing: 7
                        Rectangle {
                            implicitWidth: 7; implicitHeight: 7; radius: 3.5
                            color: page.online ? app.accent : app.borderStrong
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
                    visible: page.isWide
                    enabled: page.online
                    opacity: enabled ? 1 : 0.36
                    implicitWidth: 82; implicitHeight: 38; radius: 19
                    color: pingHover.hovered ? app.surfaceHover : app.surface
                    border.width: 1; border.color: app.borderStrong
                    RowLayout {
                        anchors.centerIn: parent; spacing: 6
                        Kirigami.Icon { implicitWidth: 15; implicitHeight: 15; source: "dialog-messages"; isMask: true; color: app.textPrimary }
                        PC3.Label { text: "Ping"; color: app.textPrimary; font.pixelSize: 13; font.weight: Font.DemiBold }
                    }
                    HoverHandler { id: pingHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.online && page.dev) app.ctl("ping " + page.dev.id, null, "Ping sent") }
                }

                Rectangle {
                    visible: page.isWide
                    enabled: page.online
                    opacity: enabled ? 1 : 0.36
                    implicitWidth: 84; implicitHeight: 38; radius: 19
                    color: ringHover.hovered ? app.tint(app.accent, 0.16) : app.surface
                    border.width: 1; border.color: app.tint(app.accent, 0.55)
                    RowLayout {
                        anchors.centerIn: parent; spacing: 6
                        Kirigami.Icon { implicitWidth: 15; implicitHeight: 15; source: "preferences-desktop-notification-bell"; isMask: true; color: app.accentLight }
                        PC3.Label { text: "Ring"; color: app.accentLight; font.pixelSize: 13; font.weight: Font.DemiBold }
                    }
                    HoverHandler { id: ringHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.online && page.dev) app.ringPhone(page.dev.id) }
                }
            }

            // Compact Ping/Ring row
            RowLayout {
                visible: !page.isWide
                Layout.fillWidth: true
                spacing: 8
                enabled: page.online
                opacity: enabled ? 1 : 0.36

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 38; radius: 19
                    color: app.surface; border.width: 1; border.color: app.borderStrong
                    RowLayout {
                        anchors.centerIn: parent; spacing: 6
                        Kirigami.Icon { implicitWidth: 15; implicitHeight: 15; source: "dialog-messages"; isMask: true; color: app.textPrimary }
                        PC3.Label { text: "Ping"; color: app.textPrimary; font.pixelSize: 13; font.weight: Font.DemiBold }
                    }
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.online && page.dev) app.ctl("ping " + page.dev.id, null, "Ping sent") }
                }
                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 38; radius: 19
                    color: app.surface; border.width: 1; border.color: app.tint(app.accent, 0.55)
                    RowLayout {
                        anchors.centerIn: parent; spacing: 6
                        Kirigami.Icon { implicitWidth: 15; implicitHeight: 15; source: "preferences-desktop-notification-bell"; isMask: true; color: app.accentLight }
                        PC3.Label { text: "Ring"; color: app.accentLight; font.pixelSize: 13; font.weight: Font.DemiBold }
                    }
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.online && page.dev) app.ringPhone(page.dev.id) }
                }
            }

            // Primary action strip
            GridLayout {
                Layout.fillWidth: true
                columns: page.isWide ? 3 : 2
                columnSpacing: 10
                rowSpacing: 10
                enabled: page.online
                opacity: enabled ? 1 : 0.4

                Rectangle {
                    Layout.fillWidth: true
                    Layout.columnSpan: page.isWide ? 1 : 2
                    Layout.preferredWidth: page.isWide ? 13 : -1
                    implicitHeight: 46; radius: 23
                    color: sfTap.pressed ? "#E0E0E5" : (sfHover.hovered ? "#EAEAEF" : "#FFFFFF")
                    RowLayout {
                        anchors.centerIn: parent; spacing: 8
                        Kirigami.Icon { implicitWidth: 17; implicitHeight: 17; source: "document-send"; isMask: true; color: "#000000" }
                        PC3.Label { text: "Send files"; color: "#000000"; font.pixelSize: 14; font.weight: Font.Bold }
                    }
                    HoverHandler { id: sfHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { id: sfTap; onTapped: if (page.online) app.goTo("send") }
                }

                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredWidth: page.isWide ? 10 : -1
                    implicitHeight: 46; radius: 23
                    color: bfHover.hovered ? app.surfaceHover : app.surface
                    border.width: 1; border.color: bfHover.hovered ? app.borderStrong : app.border
                    RowLayout {
                        anchors.centerIn: parent; spacing: 8
                        Kirigami.Icon { implicitWidth: 17; implicitHeight: 17; source: "folder-open"; isMask: true; color: app.textPrimary }
                        PC3.Label { text: "Browse files"; color: app.textPrimary; font.pixelSize: 13; font.weight: Font.DemiBold }
                    }
                    HoverHandler { id: bfHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.online && page.dev) app.browsePhoneFiles(page.dev.id) }
                }

                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredWidth: page.isWide ? 10 : -1
                    implicitHeight: 46; radius: 23
                    color: cbHover.hovered ? app.surfaceHover : app.surface
                    border.width: 1; border.color: cbHover.hovered ? app.borderStrong : app.border
                    RowLayout {
                        anchors.centerIn: parent; spacing: 8
                        Kirigami.Icon { implicitWidth: 17; implicitHeight: 17; source: "edit-paste"; isMask: true; color: app.textPrimary }
                        PC3.Label { text: "Clipboard"; color: app.textPrimary; font.pixelSize: 13; font.weight: Font.DemiBold }
                    }
                    HoverHandler { id: cbHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.online) app.sendClipboard() }
                }
            }

            // Screen & Audio | Media
            GridLayout {
                Layout.fillWidth: true
                columns: page.isWide ? 2 : 1
                columnSpacing: 12
                rowSpacing: 12

                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    implicitHeight: saCol.implicitHeight + 28
                    radius: 20
                    color: app.surface
                    border.width: 1; border.color: app.border

                    ColumnLayout {
                        id: saCol
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 10

                        PC3.Label {
                            text: "SCREEN & AUDIO"
                            color: app.textMuted
                            font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                        }

                        GridLayout {
                            Layout.fillWidth: true
                            columns: 2
                            columnSpacing: 8
                            rowSpacing: 8
                            enabled: page.online

                            ActionTile {
                                big: true
                                visible: !app.mirroring
                                label: "Wi-Fi mirror"
                                icon: "network-wireless"
                                onActivated: if (page.dev) app.ctl("mirror-wifi " + page.dev.id)
                            }
                            ActionTile {
                                big: true
                                visible: app.mirroring
                                active: true
                                label: "Stop mirror"
                                icon: "media-playback-stop"
                                onActivated: if (page.dev) app.ctl("mirror-stop " + page.dev.id)
                            }
                            ActionTile {
                                big: true
                                active: app.soundOnPhone
                                label: app.soundOnPhone ? "Sound on phone" : "Sound to phone"
                                icon: "audio-speakers-symbolic"
                                onActivated: if (page.dev) app.toggleSoundPhone(page.dev.id)
                            }
                            ActionTile {
                                visible: app.usb && !app.mirroring
                                label: "USB mirror"
                                icon: "video-display"
                                onActivated: if (page.dev) app.ctl("mirror " + page.dev.id)
                            }
                            ActionTile {
                                visible: app.usb && !app.mirroring
                                label: "Camera"
                                icon: "camera-photo"
                                onActivated: if (page.dev) app.ctl("mirror " + page.dev.id + " --video-source=camera --camera-facing=back --no-audio")
                            }
                            ActionTile {
                                visible: app.usb && !app.mirroring
                                Layout.columnSpan: 2
                                label: "Phone audio"
                                icon: "audio-input-microphone"
                                onActivated: if (page.dev) app.ctl("mirror-audio " + page.dev.id)
                            }
                        }
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    implicitHeight: npCol.implicitHeight + 28
                    radius: 20
                    color: app.surface
                    border.width: 1
                    border.color: app.media && app.media.playing ? app.tint(app.accent, 0.45) : app.border

                    ColumnLayout {
                        id: npCol
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 12

                        RowLayout {
                            Layout.fillWidth: true
                            PC3.Label {
                                text: "MEDIA"
                                color: app.textMuted
                                font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                            }
                            Item { Layout.fillWidth: true }
                            PC3.Label {
                                text: "Open"
                                color: app.accentLight
                                font.pixelSize: 12; font.weight: Font.DemiBold
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.goTo("media") }
                            }
                        }

                        Item { Layout.fillHeight: true }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 13
                            Rectangle {
                                implicitWidth: 54; implicitHeight: 54; radius: 14
                                border.width: 1; border.color: app.borderStrong
                                gradient: Gradient {
                                    orientation: Gradient.Horizontal
                                    GradientStop { position: 0.0; color: app.media && app.media.playing ? app.accentDark : app.surfaceRaised }
                                    GradientStop { position: 1.0; color: "#111114" }
                                }
                                Kirigami.Icon {
                                    anchors.centerIn: parent
                                    width: 24; height: 24
                                    source: "audio-x-generic-symbolic"
                                    isMask: true
                                    color: app.media && app.media.playing ? app.textPrimary : app.textMuted
                                }
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                PC3.Label {
                                    Layout.fillWidth: true
                                    text: app.media ? (app.media.title || app.media.player) : "Nothing playing"
                                    color: app.media ? app.textPrimary : app.textSecondary
                                    font.pixelSize: 15; font.weight: Font.Bold
                                    elide: Text.ElideRight
                                }
                                PC3.Label {
                                    visible: app.media !== null
                                    Layout.fillWidth: true
                                    text: {
                                        if (!app.media) return ""
                                        return [app.media.artist, app.media.player].filter(s => s && s !== "").join(" · ")
                                    }
                                    color: app.textSecondary
                                    font.pixelSize: 12
                                    elide: Text.ElideRight
                                }
                            }
                        }

                        Item { Layout.fillHeight: true }

                        WaveSeekBar {
                            visible: app.media !== null && app.media.length > 0
                            Layout.fillWidth: true
                            from: 0
                            to: app.media && app.media.length > 0 ? app.media.length : 1
                            value: app.media ? Math.min(app.media.pos, to) : 0
                            playing: app.media !== null && app.media.playing
                            accent: app.accentLight
                            trackColor: app.borderStrong
                            onSeeked: v => app.mediaCtl("position " + Math.round(v))
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 10
                            enabled: app.media !== null && page.online
                            opacity: enabled ? 1 : 0.35

                            Rectangle {
                                implicitWidth: 36; implicitHeight: 36; radius: 18
                                color: app.surfaceRaised; border.width: 1; border.color: app.border
                                Kirigami.Icon { anchors.centerIn: parent; width: 16; height: 16; source: "media-skip-backward"; isMask: true; color: app.textPrimary }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("previous") }
                            }
                            Rectangle {
                                implicitWidth: 44; implicitHeight: 44
                                radius: app.media && app.media.playing ? 22 : 14
                                Behavior on radius { NumberAnimation { duration: 150; easing.type: Easing.OutCubic } }
                                color: "#FFFFFF"
                                Kirigami.Icon {
                                    anchors.centerIn: parent; width: 19; height: 19
                                    source: app.media && app.media.playing ? "media-playback-pause" : "media-playback-start"
                                    isMask: true; color: "#000000"
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("play-pause") }
                            }
                            Rectangle {
                                implicitWidth: 36; implicitHeight: 36; radius: 18
                                color: app.surfaceRaised; border.width: 1; border.color: app.border
                                Kirigami.Icon { anchors.centerIn: parent; width: 16; height: 16; source: "media-skip-forward"; isMask: true; color: app.textPrimary }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("next") }
                            }
                            QQC2.Slider {
                                id: npVol
                                Layout.fillWidth: true
                                Layout.leftMargin: 6
                                visible: app.media === null || app.media.volume >= 0
                                from: 0; to: 100; stepSize: 1
                                value: app.media ? app.media.volume : 0
                                onMoved: npVolSend.restart()
                                Timer { id: npVolSend; interval: 220; onTriggered: app.mediaCtl("volume " + Math.round(npVol.value)) }
                                background: Rectangle {
                                    x: npVol.leftPadding; y: npVol.topPadding + npVol.availableHeight / 2 - height / 2
                                    width: npVol.availableWidth; height: 4; radius: 2; color: app.borderStrong
                                    Rectangle { width: npVol.visualPosition * parent.width; height: parent.height; radius: 2; color: "#FFFFFF" }
                                }
                                handle: Rectangle {
                                    x: npVol.leftPadding + npVol.visualPosition * (npVol.availableWidth - width)
                                    y: npVol.topPadding + npVol.availableHeight / 2 - height / 2
                                    width: 13; height: 13; radius: 6.5; color: "#FFFFFF"
                                }
                            }
                        }
                    }
                }
            }

            // Phone Controls: shown only while adb (USB or Wi-Fi) is attached
            Rectangle {
                visible: app.adb && page.online
                Layout.fillWidth: true
                implicitHeight: togCol.implicitHeight + 28
                radius: 20
                color: app.surface
                border.width: 1; border.color: app.border

                ColumnLayout {
                    id: togCol
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 9

                    PC3.Label {
                        text: "PHONE CONTROLS"
                        color: app.textMuted
                        font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                    }

                    GridLayout {
                        Layout.fillWidth: true
                        columns: page.isWide ? 3 : 1
                        columnSpacing: 8
                        rowSpacing: 8

                        ToggleRow { label: "Do Not Disturb"; settingKey: "dnd" }
                        ToggleRow { label: "Wi-Fi"; settingKey: "wifi" }
                        ToggleRow { label: "Bluetooth"; settingKey: "bluetooth" }
                        ToggleRow { label: "Mobile data"; settingKey: "data" }
                        ToggleRow { label: "Location"; settingKey: "location" }
                    }
                }
            }

            // Quiet footer actions
            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 4; Layout.rightMargin: 4
                spacing: 12
                PC3.Label {
                    text: "Stop PC ring"
                    color: app.textMuted
                    font.pixelSize: 12
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: app.ctl("found") }
                }
                Item { Layout.fillWidth: true }
                PC3.Label {
                    visible: app.queueItems.length > 0
                    text: app.queueItems.length + " queued"
                    color: app.accentLight
                    font.family: app.monoFamily
                    font.pixelSize: 11
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: app.goTo("send") }
                }
                PC3.Label {
                    text: "Unmount files"
                    color: app.textMuted
                    font.pixelSize: 12
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: if (page.dev) app.ctl("unmount " + page.dev.id) }
                }
            }
        }
    }
}
