/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * About page: Navya TS's KLINK logo, credits, no KDE branding, no website entry.
 */
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.components as PC3
import org.kde.kirigami as Kirigami

Rectangle {
    id: page
    required property var app
    property bool isWide: true
    color: app.bg

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 24
        spacing: 14

        RowLayout {
            Layout.fillWidth: true
            spacing: 12

            Rectangle {
                implicitWidth: 36; implicitHeight: 36; radius: 18
                color: backHover.hovered ? app.surfaceHover : app.surface
                border.width: 1; border.color: app.border
                Kirigami.Icon {
                    anchors.centerIn: parent
                    width: 16; height: 16
                    source: "go-previous-symbolic"
                    isMask: true
                    color: app.textPrimary
                }
                HoverHandler { id: backHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: app.goTo("settings") }
            }

            PC3.Label {
                text: "About"
                color: app.textPrimary
                font.pixelSize: 26
                font.weight: Font.Bold
            }
        }

        Item { Layout.fillHeight: true }

        ColumnLayout {
            Layout.alignment: Qt.AlignHCenter
            Layout.preferredWidth: Math.min(parent.width, 440)
            spacing: 14

            KLogo {
                Layout.alignment: Qt.AlignHCenter
                implicitWidth: 76; implicitHeight: 76
                dark: app.accentDark
                mid: app.accent
                light: app.accentLight
            }

            ColumnLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: 2
                PC3.Label {
                    Layout.alignment: Qt.AlignHCenter
                    text: "KLINK"
                    color: app.textPrimary
                    font.pixelSize: 24
                    font.weight: Font.Bold
                    font.letterSpacing: 2
                }
                PC3.Label {
                    Layout.alignment: Qt.AlignHCenter
                    text: "0.1.0"
                    color: app.textMuted
                    font.family: app.monoFamily
                    font.pixelSize: 12
                }
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.topMargin: 8
                implicitHeight: credCol.implicitHeight
                radius: 20
                color: app.surface
                border.width: 1; border.color: app.border
                clip: true

                ColumnLayout {
                    id: credCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    spacing: 0

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 62
                        color: hHover.hovered ? app.surfaceHover : "transparent"
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 18; anchors.rightMargin: 18
                            spacing: 12
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                PC3.Label { text: "Harshul Kala"; color: app.textPrimary; font.pixelSize: 14; font.weight: Font.DemiBold }
                                PC3.Label { text: "Maintainer and developer"; color: app.textMuted; font.pixelSize: 12 }
                            }
                            PC3.Label {
                                text: "github.com/l41n-pr0t0"
                                color: app.accentLight
                                font.family: app.monoFamily
                                font.pixelSize: 11
                            }
                        }
                        HoverHandler { id: hHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: Qt.openUrlExternally("https://github.com/l41n-pr0t0") }
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 1
                        color: app.border
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 62
                        color: nHover.hovered ? app.surfaceHover : "transparent"
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 18; anchors.rightMargin: 18
                            spacing: 12
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                PC3.Label { text: "Navya TS"; color: app.textPrimary; font.pixelSize: 14; font.weight: Font.DemiBold }
                                PC3.Label { text: "App logo"; color: app.textMuted; font.pixelSize: 12 }
                            }
                            PC3.Label {
                                text: "github.com/NavyaTs22"
                                color: app.accentLight
                                font.family: app.monoFamily
                                font.pixelSize: 11
                            }
                        }
                        HoverHandler { id: nHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: Qt.openUrlExternally("https://github.com/NavyaTs22") }
                    }
                }
            }
        }

        Item { Layout.fillHeight: true }
    }
}
