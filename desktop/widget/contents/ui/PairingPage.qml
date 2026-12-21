/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Full-screen pairing view (6-digit key + circular Accept / Decline, matching 6a2b4d6).
 */
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.components as PC3
import org.kde.kirigami as Kirigami

Rectangle {
    id: page
    required property var app
    readonly property var p: app.pairing
    color: app.bg

    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(parent.width - 48, 360)
        spacing: 12

        PC3.Label {
            Layout.alignment: Qt.AlignHCenter
            text: "PAIRING"
            color: app.textMuted
            font.family: app.monoFamily
            font.pixelSize: 11
            font.letterSpacing: 1.6
        }

        PC3.Label {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            text: p ? p.name : ""
            color: app.textPrimary
            font.pixelSize: 24
            font.weight: Font.Bold
            elide: Text.ElideRight
        }

        PC3.Label {
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: 16
            Layout.bottomMargin: 32
            text: p ? p.key : ""
            color: app.accentLight
            font.family: app.monoFamily
            font.pixelSize: 44
            font.weight: Font.Bold
            font.letterSpacing: 6
        }

        // Incoming: round Decline + white Accept
        RowLayout {
            visible: p !== null && p.incoming
            Layout.alignment: Qt.AlignHCenter
            spacing: 44

            Rectangle {
                implicitWidth: 74; implicitHeight: 74; radius: 37
                color: decHover.hovered ? app.surfaceHover : "transparent"
                border.width: 1; border.color: app.borderStrong
                Kirigami.Icon {
                    anchors.centerIn: parent
                    width: 28; height: 28
                    source: "dialog-close"
                    isMask: true
                    color: app.textPrimary
                }
                HoverHandler { id: decHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: if (p) app.rejectPairing(p.id) }
            }

            Rectangle {
                implicitWidth: 74; implicitHeight: 74; radius: 37
                color: accHover.hovered ? "#EAEAEF" : "#FFFFFF"
                Kirigami.Icon {
                    anchors.centerIn: parent
                    width: 30; height: 30
                    source: "dialog-ok-apply"
                    isMask: true
                    color: "#000000"
                }
                HoverHandler { id: accHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: if (p) app.acceptPairing(p.id) }
            }
        }

        // Outgoing: pulsing accent ring + Cancel
        Item {
            visible: p !== null && !p.incoming
            Layout.alignment: Qt.AlignHCenter
            implicitWidth: 74
            implicitHeight: 74

            Rectangle {
                anchors.centerIn: parent
                width: 74; height: 74; radius: 37
                color: "transparent"
                border.width: 2; border.color: app.accent
                SequentialAnimation on scale {
                    running: p !== null && !p.incoming
                    loops: Animation.Infinite
                    NumberAnimation { from: 1.0; to: 1.62; duration: 1400; easing.type: Easing.OutCubic }
                }
                SequentialAnimation on opacity {
                    running: p !== null && !p.incoming
                    loops: Animation.Infinite
                    NumberAnimation { from: 0.9; to: 0.0; duration: 1400; easing.type: Easing.OutCubic }
                }
            }

            Rectangle {
                anchors.fill: parent; radius: 37
                color: canHover.hovered ? app.surfaceHover : app.bg
                border.width: 1; border.color: app.borderStrong
                Kirigami.Icon {
                    anchors.centerIn: parent
                    width: 26; height: 26
                    source: "dialog-close"
                    isMask: true
                    color: app.textPrimary
                }
                HoverHandler { id: canHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: if (p) app.rejectPairing(p.id) }
            }
        }
    }
}
