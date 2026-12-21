/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Media & Sound view: Sung-inspired phone media player + one-tap audio routing (ADR-038)
 * + Sync play launcher (ADR-039). Responsive 2-column desktop layout.
 */
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import QtQuick.Dialogs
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

    FileDialog {
        id: videoPicker
        title: "Pick a local file for sync play"
        fileMode: FileDialog.OpenFile
        onAccepted: {
            const p = decodeURIComponent(selectedFile.toString().replace(/^file:\/\//, ""))
            syncUrlField.text = p
        }
    }

    Flickable {
        anchors.fill: parent
        anchors.margins: 22
        contentHeight: rootCol.implicitHeight + 16
        clip: true

        ColumnLayout {
            id: rootCol
            width: parent.width
            spacing: 16

            PC3.Label {
                text: "Media & Sound"
                color: app.textPrimary
                font.pixelSize: 24
                font.weight: Font.Bold
            }

            GridLayout {
                Layout.fillWidth: true
                columns: page.isWide ? 2 : 1
                columnSpacing: 16
                rowSpacing: 16

                // ---- Left: Sung-inspired phone media player ----
                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    implicitHeight: playerCol.implicitHeight + 36
                    radius: 22
                    color: app.surface
                    border.width: 1
                    border.color: page.m && page.m.playing ? app.tint(app.accent, 0.45) : app.border

                    ColumnLayout {
                        id: playerCol
                        anchors.fill: parent
                        anchors.margins: 18
                        spacing: 14

                        Flow {
                            visible: app.mprisPlayers.length > 1
                            Layout.fillWidth: true
                            spacing: 6
                            Repeater {
                                model: app.mprisPlayers
                                delegate: Rectangle {
                                    required property string modelData
                                    readonly property bool active: page.m && page.m.player === modelData
                                    height: 28
                                    width: plLbl.implicitWidth + 20
                                    radius: 14
                                    color: active ? app.tint(app.accent, 0.2) : app.surfaceRaised
                                    border.width: 1; border.color: active ? app.accent : app.border
                                    PC3.Label {
                                        id: plLbl
                                        anchors.centerIn: parent
                                        text: modelData
                                        color: active ? app.textPrimary : app.textSecondary
                                        font.pixelSize: 11; font.weight: Font.Medium
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: app.selectPlayer(modelData) }
                                }
                            }
                        }

                        Rectangle {
                            Layout.alignment: Qt.AlignHCenter
                            implicitWidth: 160; implicitHeight: 160
                            radius: 28
                            color: app.surfaceRaised
                            border.width: 1
                            border.color: page.m && page.m.playing ? app.tint(app.accent, 0.5) : app.border

                            Rectangle {
                                visible: page.m !== null && page.m.playing
                                anchors.centerIn: parent
                                width: 108; height: 108; radius: 54
                                color: app.tint(app.accent, 0.14)
                            }
                            Kirigami.Icon {
                                anchors.centerIn: parent
                                width: 52; height: 52
                                source: "audio-x-generic-symbolic"
                                isMask: true
                                color: page.m && page.m.playing ? app.accent : app.textMuted
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 3
                            PC3.Label {
                                Layout.fillWidth: true
                                horizontalAlignment: Text.AlignHCenter
                                text: page.m ? (page.m.title || page.m.player) : "Nothing playing"
                                color: app.textPrimary
                                font.pixelSize: 17; font.weight: Font.Bold
                                elide: Text.ElideRight
                            }
                            PC3.Label {
                                Layout.fillWidth: true
                                horizontalAlignment: Text.AlignHCenter
                                visible: page.m !== null && page.m.artist !== ""
                                text: page.m ? page.m.artist : ""
                                color: app.textSecondary
                                font.pixelSize: 13
                                elide: Text.ElideRight
                            }
                        }

                        ColumnLayout {
                            visible: page.m !== null && page.m.length > 0
                            Layout.fillWidth: true
                            spacing: 3
                            QQC2.Slider {
                                id: seekSlider
                                Layout.fillWidth: true
                                from: 0
                                to: page.m && page.m.length > 0 ? page.m.length : 1
                                value: page.m ? Math.min(page.m.pos, to) : 0
                                onMoved: app.mediaCtl("position " + Math.round(value))
                                background: Rectangle {
                                    x: seekSlider.leftPadding
                                    y: seekSlider.topPadding + seekSlider.availableHeight / 2 - height / 2
                                    width: seekSlider.availableWidth
                                    height: 4; radius: 2; color: app.borderStrong
                                    Rectangle {
                                        width: seekSlider.visualPosition * parent.width
                                        height: parent.height; radius: 2; color: app.accent
                                    }
                                }
                                handle: Rectangle {
                                    x: seekSlider.leftPadding + seekSlider.visualPosition * (seekSlider.availableWidth - width)
                                    y: seekSlider.topPadding + seekSlider.availableHeight / 2 - height / 2
                                    width: 14; height: 14; radius: 7; color: app.textPrimary
                                }
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                PC3.Label {
                                    text: page.fmtTime(page.m ? page.m.pos : 0)
                                    color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 10
                                }
                                Item { Layout.fillWidth: true }
                                PC3.Label {
                                    text: page.fmtTime(page.m ? page.m.length : 0)
                                    color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 10
                                }
                            }
                        }

                        RowLayout {
                            Layout.alignment: Qt.AlignHCenter
                            spacing: 16
                            enabled: page.m !== null && page.dev !== null && page.dev.reachable
                            opacity: enabled ? 1 : 0.35

                            Rectangle {
                                implicitWidth: 44; implicitHeight: 44; radius: 22
                                color: app.surfaceRaised
                                border.width: 1; border.color: app.border
                                Kirigami.Icon {
                                    anchors.centerIn: parent; width: 20; height: 20
                                    source: "media-skip-backward"; isMask: true; color: app.textPrimary
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("previous") }
                            }

                            Rectangle {
                                implicitWidth: 60; implicitHeight: 60
                                radius: page.m && page.m.playing ? 30 : 18
                                Behavior on radius { NumberAnimation { duration: 150; easing.type: Easing.OutCubic } }
                                color: app.textPrimary
                                Kirigami.Icon {
                                    anchors.centerIn: parent; width: 26; height: 26
                                    source: page.m && page.m.playing ? "media-playback-pause" : "media-playback-start"
                                    isMask: true; color: "#000000"
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("play-pause") }
                            }

                            Rectangle {
                                implicitWidth: 44; implicitHeight: 44; radius: 22
                                color: app.surfaceRaised
                                border.width: 1; border.color: app.border
                                Kirigami.Icon {
                                    anchors.centerIn: parent; width: 20; height: 20
                                    source: "media-skip-forward"; isMask: true; color: app.textPrimary
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.mediaCtl("next") }
                            }
                        }

                        RowLayout {
                            visible: page.m !== null && page.m.volume >= 0
                            Layout.fillWidth: true
                            spacing: 10
                            Kirigami.Icon {
                                implicitWidth: 16; implicitHeight: 16
                                source: "audio-volume-medium"; isMask: true; color: app.textSecondary
                            }
                            QQC2.Slider {
                                id: volSlider
                                Layout.fillWidth: true
                                from: 0; to: 100; stepSize: 1
                                value: page.m ? page.m.volume : 0
                                onMoved: volDebounce.restart()
                                Timer {
                                    id: volDebounce; interval: 220
                                    onTriggered: app.mediaCtl("volume " + Math.round(volSlider.value))
                                }
                                background: Rectangle {
                                    x: volSlider.leftPadding
                                    y: volSlider.topPadding + volSlider.availableHeight / 2 - height / 2
                                    width: volSlider.availableWidth
                                    height: 4; radius: 2; color: app.borderStrong
                                    Rectangle {
                                        width: volSlider.visualPosition * parent.width
                                        height: parent.height; radius: 2; color: app.textPrimary
                                    }
                                }
                                handle: Rectangle {
                                    x: volSlider.leftPadding + volSlider.visualPosition * (volSlider.availableWidth - width)
                                    y: volSlider.topPadding + volSlider.availableHeight / 2 - height / 2
                                    width: 14; height: 14; radius: 7; color: app.textPrimary
                                }
                            }
                        }
                    }
                }

                // ---- Right: Audio routing + Sync play ----
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignTop
                    spacing: 14

                    // Sound routing card
                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: routeCol.implicitHeight + 30
                        radius: 22
                        color: app.surface
                        border.width: 1; border.color: app.border

                        ColumnLayout {
                            id: routeCol
                            anchors.fill: parent
                            anchors.margins: 15
                            spacing: 12

                            PC3.Label {
                                text: "COMPUTER SOUND OUTPUT"
                                color: app.textMuted
                                font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 8
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 46; radius: 14
                                    color: !app.soundOnPhone ? app.tint(app.accent, 0.16) : app.surfaceRaised
                                    border.width: 1; border.color: !app.soundOnPhone ? app.accent : app.border
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: "This computer"
                                        color: app.textPrimary
                                        font.pixelSize: 13; font.weight: Font.DemiBold
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: if (app.soundOnPhone) app.toggleSoundPhone(page.dev ? page.dev.id : "") }
                                }
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 46; radius: 14
                                    color: app.soundOnPhone ? app.tint(app.accent, 0.16) : app.surfaceRaised
                                    border.width: 1; border.color: app.soundOnPhone ? app.accent : app.border
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: page.dev ? page.dev.name : "Phone"
                                        color: app.textPrimary
                                        font.pixelSize: 13; font.weight: Font.DemiBold
                                        elide: Text.ElideRight
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: if (!app.soundOnPhone && page.dev) app.toggleSoundPhone(page.dev.id) }
                                }
                            }

                            Rectangle {
                                visible: page.dev !== null && page.dev.reachable
                                Layout.fillWidth: true
                                implicitHeight: 42; radius: 14
                                color: paHover.hovered ? app.surfaceHover : app.surfaceRaised
                                border.width: 1; border.color: app.border
                                RowLayout {
                                    anchors.centerIn: parent
                                    spacing: 8
                                    Kirigami.Icon {
                                        implicitWidth: 16; implicitHeight: 16
                                        source: "audio-input-microphone"; isMask: true; color: app.textPrimary
                                    }
                                    PC3.Label {
                                        text: "Play phone audio on this computer"
                                        color: app.textPrimary
                                        font.pixelSize: 12; font.weight: Font.Medium
                                    }
                                }
                                HoverHandler { id: paHover; cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: if (page.dev) app.ctl("mirror-audio " + page.dev.id, null, "Starting phone audio…") }
                            }
                        }
                    }

                    // Sync play card
                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: syncCol.implicitHeight + 30
                        radius: 22
                        color: app.surface
                        border.width: 1; border.color: app.border

                        ColumnLayout {
                            id: syncCol
                            anchors.fill: parent
                            anchors.margins: 15
                            spacing: 12

                            PC3.Label {
                                text: "SYNC PLAY"
                                color: app.textMuted
                                font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                            }

                            PC3.Label {
                                Layout.fillWidth: true
                                text: "Watch a link or local video on this computer and your phone at the exact same second."
                                color: app.textSecondary
                                font.pixelSize: 12
                                wrapMode: Text.WordWrap
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 8
                                QQC2.TextField {
                                    id: syncUrlField
                                    Layout.fillWidth: true
                                    placeholderText: "Paste link or pick a file…"
                                    color: app.textPrimary
                                    placeholderTextColor: app.textMuted
                                    background: Rectangle {
                                        radius: 12; color: app.surfaceRaised
                                        border.width: 1; border.color: syncUrlField.activeFocus ? app.accent : app.border
                                    }
                                }
                                Rectangle {
                                    implicitWidth: 42; implicitHeight: 38; radius: 12
                                    color: app.surfaceRaised
                                    border.width: 1; border.color: app.borderStrong
                                    Kirigami.Icon {
                                        anchors.centerIn: parent; width: 17; height: 17
                                        source: "folder-open"; isMask: true; color: app.textPrimary
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: videoPicker.open() }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 8
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 40; radius: 20
                                    color: app.textPrimary
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: "Play on both"
                                        color: "#000000"
                                        font.pixelSize: 13; font.weight: Font.Bold
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            const u = syncUrlField.text.trim()
                                            if (!page.dev || u === "") return
                                            app.ctl("sync-play " + page.dev.id + " " + app.q(u), (o, err) => {
                                                if (!err) app.syncPlaying = true
                                            }, "Starting sync play…")
                                        }
                                    }
                                }
                                Rectangle {
                                    visible: app.syncPlaying
                                    implicitWidth: 78; implicitHeight: 40; radius: 20
                                    color: app.tint(app.accent, 0.16)
                                    border.width: 1; border.color: app.accent
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: "Stop"
                                        color: app.textPrimary
                                        font.pixelSize: 13; font.weight: Font.DemiBold
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: app.ctl("sync-stop", () => { app.syncPlaying = false }, "Sync play stopped")
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
