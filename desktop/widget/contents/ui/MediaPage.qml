/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Media & Sound matching approved Phase 7 mock-up (no lyrics on desktop for now).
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
    readonly property var m: app.media

    function fmtTime(ms) {
        if (!ms || ms < 0) return "0:00"
        const s = Math.floor(ms / 1000)
        return Math.floor(s / 60) + ":" + ((s % 60) < 10 ? "0" : "") + (s % 60)
    }

    function nextLoopMode(cur) {
        if (cur === "None") return "Playlist"
        if (cur === "Playlist") return "Track"
        return "None"
    }

    Flickable {
        anchors.fill: parent
        anchors.margins: page.isWide ? 24 : 16
        contentHeight: rootCol.implicitHeight + 16
        clip: true

        ColumnLayout {
            id: rootCol
            width: parent.width
            spacing: 14

            RowLayout {
                Layout.fillWidth: true
                spacing: 12
                PC3.Label {
                    Layout.fillWidth: true
                    text: "Media & Sound"
                    color: app.textPrimary
                    font.pixelSize: page.isWide ? 26 : 22
                    font.weight: Font.Bold
                }

                Rectangle {
                    visible: app.mprisPlayers.length > 1
                    implicitHeight: 34
                    implicitWidth: plRow.implicitWidth + 6
                    radius: 17
                    color: app.surface
                    border.width: 1; border.color: app.border
                    RowLayout {
                        id: plRow
                        anchors.centerIn: parent
                        spacing: 2
                        Repeater {
                            model: app.mprisPlayers
                            delegate: Rectangle {
                                required property string modelData
                                readonly property bool active: page.m && page.m.player === modelData
                                implicitHeight: 28
                                implicitWidth: plLbl.implicitWidth + 20
                                radius: 14
                                color: active ? app.surfaceRaised : "transparent"
                                PC3.Label {
                                    id: plLbl
                                    anchors.centerIn: parent
                                    text: modelData
                                    color: active ? app.textPrimary : app.textMuted
                                    font.pixelSize: 12; font.weight: Font.DemiBold
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.selectPlayer(modelData) }
                            }
                        }
                    }
                }
            }

            GridLayout {
                Layout.fillWidth: true
                columns: page.isWide ? 2 : 1
                columnSpacing: 14
                rowSpacing: 14

                // Player card
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredWidth: page.isWide ? 115 : -1
                    implicitHeight: playerCol.implicitHeight + 40
                    radius: 20
                    color: app.surface
                    border.width: 1
                    border.color: page.m && page.m.playing ? app.tint(app.accent, 0.45) : app.border

                    ColumnLayout {
                        id: playerCol
                        anchors.fill: parent
                        anchors.margins: 20
                        spacing: 14

                        Rectangle {
                            Layout.alignment: Qt.AlignHCenter
                            implicitWidth: page.isWide ? 176 : 136
                            implicitHeight: page.isWide ? 176 : 136
                            radius: 28
                            border.width: 1; border.color: "#1FFFFFFF"
                            gradient: Gradient {
                                orientation: Gradient.Vertical
                                GradientStop { position: 0.0; color: page.m && page.m.playing ? app.accentLight : app.surfaceRaised }
                                GradientStop { position: 0.52; color: page.m && page.m.playing ? app.accentDark : app.surfaceRaised }
                                GradientStop { position: 1.0; color: "#0B0B0D" }
                            }
                            Kirigami.Icon {
                                anchors.centerIn: parent
                                width: 48; height: 48
                                source: "audio-x-generic-symbolic"
                                isMask: true
                                color: page.m && page.m.playing ? "#FFFFFF" : app.textMuted
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            PC3.Label {
                                Layout.fillWidth: true
                                horizontalAlignment: Text.AlignHCenter
                                text: page.m ? (page.m.title || page.m.player) : "Nothing playing"
                                color: app.textPrimary
                                font.pixelSize: 18; font.weight: Font.Bold
                                elide: Text.ElideRight
                            }
                            PC3.Label {
                                visible: page.m !== null
                                Layout.fillWidth: true
                                horizontalAlignment: Text.AlignHCenter
                                text: page.m ? [page.m.artist, page.m.album].filter(s => s && s !== "").join(" · ") || page.m.player : ""
                                color: app.textSecondary
                                font.pixelSize: 13
                                elide: Text.ElideRight
                            }
                        }

                        ColumnLayout {
                            visible: page.m !== null && page.m.length > 0
                            Layout.fillWidth: true
                            spacing: 4
                            WaveSeekBar {
                                Layout.fillWidth: true
                                from: 0
                                to: page.m && page.m.length > 0 ? page.m.length : 1
                                value: page.m ? Math.min(page.m.pos, to) : 0
                                playing: page.m !== null && page.m.playing
                                accent: app.accentLight
                                trackColor: app.borderStrong
                                onSeeked: v => app.mediaCtl("position " + Math.round(v))
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                PC3.Label { text: page.fmtTime(page.m ? page.m.pos : 0); color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 10 }
                                Item { Layout.fillWidth: true }
                                PC3.Label { text: page.fmtTime(page.m ? page.m.length : 0); color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 10 }
                            }
                        }

                        // Transport: shuffle / prev / play-pause / next / repeat
                        RowLayout {
                            Layout.alignment: Qt.AlignHCenter
                            spacing: 14
                            enabled: page.m !== null && page.dev !== null && page.dev.reachable
                            opacity: enabled ? 1 : 0.35

                            Rectangle {
                                implicitWidth: 38; implicitHeight: 38; radius: 19
                                color: "transparent"
                                Kirigami.Icon {
                                    anchors.centerIn: parent; width: 17; height: 17
                                    source: "media-playlist-shuffle"; isMask: true
                                    color: page.m && page.m.shuffle ? app.accentLight : app.textMuted
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: if (page.m) app.mediaCtl("shuffle " + (page.m.shuffle ? "off" : "on")) }
                            }

                            Rectangle {
                                implicitWidth: 40; implicitHeight: 40; radius: 20
                                color: app.surfaceRaised; border.width: 1; border.color: app.border
                                Kirigami.Icon { anchors.centerIn: parent; width: 18; height: 18; source: "media-skip-backward"; isMask: true; color: app.textPrimary }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("previous") }
                            }

                            Rectangle {
                                implicitWidth: 58; implicitHeight: 58
                                radius: page.m && page.m.playing ? 29 : 18
                                Behavior on radius { NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
                                color: "#FFFFFF"
                                Kirigami.Icon {
                                    anchors.centerIn: parent; width: 24; height: 24
                                    source: page.m && page.m.playing ? "media-playback-pause" : "media-playback-start"
                                    isMask: true; color: "#000000"
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("play-pause") }
                            }

                            Rectangle {
                                implicitWidth: 40; implicitHeight: 40; radius: 20
                                color: app.surfaceRaised; border.width: 1; border.color: app.border
                                Kirigami.Icon { anchors.centerIn: parent; width: 18; height: 18; source: "media-skip-forward"; isMask: true; color: app.textPrimary }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("next") }
                            }

                            Rectangle {
                                implicitWidth: 38; implicitHeight: 38; radius: 19
                                color: "transparent"
                                Kirigami.Icon {
                                    anchors.centerIn: parent; width: 17; height: 17
                                    source: page.m && page.m.loop === "Track" ? "media-playlist-repeat-song" : "media-playlist-repeat"
                                    isMask: true
                                    color: page.m && page.m.loop !== "None" ? app.accentLight : app.textMuted
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: if (page.m) app.mediaCtl("loop " + page.nextLoopMode(page.m.loop)) }
                            }
                        }

                        RowLayout {
                            visible: page.m !== null && page.m.volume >= 0
                            Layout.fillWidth: true
                            spacing: 10
                            Kirigami.Icon { implicitWidth: 16; implicitHeight: 16; source: "audio-volume-medium"; isMask: true; color: app.textSecondary }
                            QQC2.Slider {
                                id: volSlider
                                Layout.fillWidth: true
                                from: 0; to: 100; stepSize: 1
                                value: page.m ? page.m.volume : 0
                                onMoved: volDebounce.restart()
                                Timer { id: volDebounce; interval: 220; onTriggered: app.mediaCtl("volume " + Math.round(volSlider.value)) }
                                background: Rectangle {
                                    x: volSlider.leftPadding; y: volSlider.topPadding + volSlider.availableHeight / 2 - height / 2
                                    width: volSlider.availableWidth; height: 4; radius: 2; color: app.borderStrong
                                    Rectangle { width: volSlider.visualPosition * parent.width; height: parent.height; radius: 2; color: "#FFFFFF" }
                                }
                                handle: Rectangle {
                                    x: volSlider.leftPadding + volSlider.visualPosition * (volSlider.availableWidth - width)
                                    y: volSlider.topPadding + volSlider.availableHeight / 2 - height / 2
                                    width: 13; height: 13; radius: 6.5; color: "#FFFFFF"
                                }
                            }
                            PC3.Label {
                                Layout.preferredWidth: 34
                                horizontalAlignment: Text.AlignRight
                                text: (page.m ? page.m.volume : 0) + "%"
                                color: app.textMuted
                                font.family: app.monoFamily; font.pixelSize: 11
                            }
                        }
                    }
                }

                // Sound routing column
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.preferredWidth: page.isWide ? 85 : -1
                    Layout.alignment: Qt.AlignTop
                    spacing: 12

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: routeCol.implicitHeight + 32
                        radius: 20
                        color: app.surface
                        border.width: 1; border.color: app.border

                        ColumnLayout {
                            id: routeCol
                            anchors.fill: parent
                            anchors.margins: 16
                            spacing: 12

                            PC3.Label {
                                text: "COMPUTER SOUND OUTPUT"
                                color: app.textMuted
                                font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 10
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 46; radius: 16
                                    color: !app.soundOnPhone ? app.tint(app.accent, 0.15) : app.surface
                                    border.width: 1; border.color: !app.soundOnPhone ? app.tint(app.accent, 0.55) : app.border
                                    PC3.Label { anchors.centerIn: parent; text: "This computer"; color: app.textPrimary; font.pixelSize: 13; font.weight: Font.DemiBold }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: if (app.soundOnPhone) app.toggleSoundPhone(page.dev ? page.dev.id : "") }
                                }
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 46; radius: 16
                                    color: app.soundOnPhone ? app.tint(app.accent, 0.15) : app.surface
                                    border.width: 1; border.color: app.soundOnPhone ? app.tint(app.accent, 0.55) : app.border
                                    PC3.Label { anchors.centerIn: parent; text: "Phone"; color: app.textPrimary; font.pixelSize: 13; font.weight: Font.DemiBold }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: if (!app.soundOnPhone && page.dev) app.toggleSoundPhone(page.dev.id) }
                                }
                            }
                        }
                    }

                    Rectangle {
                        visible: page.dev !== null && page.dev.reachable
                        Layout.fillWidth: true
                        implicitHeight: paCol.implicitHeight + 32
                        radius: 20
                        color: app.surface
                        border.width: 1; border.color: app.border

                        ColumnLayout {
                            id: paCol
                            anchors.fill: parent
                            anchors.margins: 16
                            spacing: 12

                            PC3.Label {
                                text: "PHONE AUDIO"
                                color: app.textMuted
                                font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                            }

                            Rectangle {
                                Layout.fillWidth: true
                                implicitHeight: 46; radius: 16
                                color: paHover.hovered ? app.surfaceHover : app.surface
                                border.width: 1; border.color: paHover.hovered ? app.borderStrong : app.border
                                RowLayout {
                                    anchors.centerIn: parent; spacing: 9
                                    Kirigami.Icon { implicitWidth: 17; implicitHeight: 17; source: "audio-input-microphone"; isMask: true; color: app.textPrimary }
                                    PC3.Label { text: "Listen on computer"; color: app.textPrimary; font.pixelSize: 13; font.weight: Font.DemiBold }
                                }
                                HoverHandler { id: paHover; cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: if (page.dev) app.ctl("mirror-audio " + page.dev.id) }
                            }
                        }
                    }
                }
            }
        }
    }
}
