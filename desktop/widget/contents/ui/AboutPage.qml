/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * About page: Navya TS's KLINK logo, credits with aligned GitHub icon links,
 * no KDE branding, no website entry.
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

    readonly property url githubIcon: Qt.resolvedUrl("../icons/github.svg")

    component CreditRow: Rectangle {
        id: row
        required property string name
        required property string role
        required property string handle
        readonly property string url: "https://github.com/" + handle

        Layout.fillWidth: true
        implicitHeight: 64
        color: rowHover.hovered ? page.app.surfaceHover : "transparent"

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 18
            anchors.rightMargin: 14
            spacing: 12

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                PC3.Label {
                    Layout.fillWidth: true
                    text: row.name
                    color: page.app.textPrimary
                    font.pixelSize: 14
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                PC3.Label {
                    Layout.fillWidth: true
                    text: row.role
                    color: page.app.textMuted
                    font.pixelSize: 12
                    elide: Text.ElideRight
                }
            }

            Rectangle {
                implicitWidth: 36
                implicitHeight: 36
                radius: 18
                color: rowHover.hovered ? page.app.tint(page.app.accent, 0.15) : page.app.surfaceRaised
                border.width: 1
                border.color: rowHover.hovered ? page.app.tint(page.app.accent, 0.55) : page.app.border

                Kirigami.Icon {
                    anchors.centerIn: parent
                    width: 18
                    height: 18
                    source: page.githubIcon
                    isMask: true
                    color: rowHover.hovered ? page.app.accentLight : page.app.textSecondary
                }
            }
        }

        PC3.ToolTip.text: "github.com/" + row.handle
        PC3.ToolTip.visible: rowHover.hovered
        HoverHandler { id: rowHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: Qt.openUrlExternally(row.url) }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: page.isWide ? 24 : 16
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
                font.pixelSize: page.isWide ? 26 : 22
                font.weight: Font.Bold
            }
        }

        Item { Layout.fillHeight: true }

        ColumnLayout {
            Layout.alignment: Qt.AlignHCenter
            Layout.fillWidth: true
            Layout.maximumWidth: 440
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

                    CreditRow {
                        name: "Harshul Kala"
                        role: "Maintainer and developer"
                        handle: "l41n-pr0t0"
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 1
                        color: app.border
                    }

                    CreditRow {
                        name: "Navya TS"
                        role: "App logo"
                        handle: "NavyaTs22"
                    }
                }
            }
        }

        Item { Layout.fillHeight: true }
    }
}
