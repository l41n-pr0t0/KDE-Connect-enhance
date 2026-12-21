/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Connected virtual gamepads view (ADR-041): shows every phone acting as a standard Linux
 * uinput game controller simultaneously (Player 1, Player 2, ...).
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

    Component.onCompleted: app.refreshGamepads()

    Flickable {
        anchors.fill: parent
        anchors.margins: 22
        contentHeight: col.implicitHeight + 16
        clip: true

        ColumnLayout {
            id: col
            width: parent.width
            spacing: 14

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2
                    PC3.Label {
                        text: "Game controllers"
                        color: app.textPrimary
                        font.pixelSize: 24
                        font.weight: Font.Bold
                    }
                    PC3.Label {
                        text: "Open Game controller on one or more phones to use them simultaneously as standard Linux uinput gamepads."
                        color: app.textSecondary
                        font.pixelSize: 12
                        wrapMode: Text.WordWrap
                        Layout.fillWidth: true
                    }
                }
                Rectangle {
                    implicitWidth: 36; implicitHeight: 36; radius: 18
                    color: rHover.hovered ? app.surfaceHover : app.surface
                    border.width: 1; border.color: app.border
                    Kirigami.Icon {
                        anchors.centerIn: parent
                        width: 16; height: 16
                        source: "view-refresh"
                        isMask: true
                        color: app.textPrimary
                    }
                    HoverHandler { id: rHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: app.refreshGamepads() }
                }
            }

            // Empty state
            Rectangle {
                visible: app.gamepads.length === 0
                Layout.fillWidth: true
                implicitHeight: emptyCol.implicitHeight + 40
                radius: 20
                color: app.surface
                border.width: 1; border.color: app.border

                ColumnLayout {
                    id: emptyCol
                    anchors.fill: parent
                    anchors.margins: 20
                    spacing: 8
                    Kirigami.Icon {
                        implicitWidth: 34; implicitHeight: 34
                        source: "input-gaming"
                        isMask: true
                        color: app.textMuted
                    }
                    PC3.Label {
                        text: "No virtual gamepads active"
                        color: app.textPrimary
                        font.pixelSize: 15
                        font.weight: Font.DemiBold
                    }
                    PC3.Label {
                        Layout.fillWidth: true
                        text: "Each phone that opens Game controller in Rust-connect appears here as its own player slot (Player 1, Player 2, …) and is immediately detected by Steam, SDL2, RetroArch, and browsers."
                        color: app.textSecondary
                        font.pixelSize: 12
                        wrapMode: Text.WordWrap
                    }
                }
            }

            // Active controllers grid
            GridLayout {
                visible: app.gamepads.length > 0
                Layout.fillWidth: true
                columns: page.isWide ? 2 : 1
                columnSpacing: 14
                rowSpacing: 14

                Repeater {
                    model: app.gamepads
                    delegate: Rectangle {
                        required property var modelData
                        Layout.fillWidth: true
                        implicitHeight: gpCol.implicitHeight + 28
                        radius: 20
                        color: app.surface
                        border.width: 1; border.color: app.accent

                        ColumnLayout {
                            id: gpCol
                            anchors.fill: parent
                            anchors.margins: 14
                            spacing: 10

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 10
                                Rectangle {
                                    implicitWidth: 42; implicitHeight: 42; radius: 13
                                    color: app.tint(app.accent, 0.18)
                                    border.width: 1; border.color: app.accent
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: "P" + modelData.slot
                                        color: app.accent
                                        font.pixelSize: 14
                                        font.weight: Font.Bold
                                    }
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 2
                                    PC3.Label {
                                        Layout.fillWidth: true
                                        text: modelData.name
                                        color: app.textPrimary
                                        font.pixelSize: 15
                                        font.weight: Font.Bold
                                        elide: Text.ElideRight
                                    }
                                    PC3.Label {
                                        Layout.fillWidth: true
                                        text: modelData.node || "/dev/uinput"
                                        color: app.textMuted
                                        font.family: app.monoFamily
                                        font.pixelSize: 11
                                        elide: Text.ElideRight
                                    }
                                }
                                Rectangle {
                                    implicitWidth: 88; implicitHeight: 30; radius: 15
                                    color: app.surfaceRaised
                                    border.width: 1; border.color: app.borderStrong
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: "Disconnect"
                                        color: app.textSecondary
                                        font.pixelSize: 11
                                        font.weight: Font.DemiBold
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: app.disconnectGamepad(modelData.device) }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 12
                                PC3.Label {
                                    text: "L: " + modelData.lx.toFixed(2) + ", " + modelData.ly.toFixed(2)
                                    color: app.textSecondary
                                    font.family: app.monoFamily; font.pixelSize: 11
                                }
                                PC3.Label {
                                    text: "R: " + modelData.rx.toFixed(2) + ", " + modelData.ry.toFixed(2)
                                    color: app.textSecondary
                                    font.family: app.monoFamily; font.pixelSize: 11
                                }
                                PC3.Label {
                                    text: "LT: " + Math.round(modelData.lt * 100) + "%  RT: " + Math.round(modelData.rt * 100) + "%"
                                    color: app.textMuted
                                    font.family: app.monoFamily; font.pixelSize: 11
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
