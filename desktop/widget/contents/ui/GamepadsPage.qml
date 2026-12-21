/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Connected virtual gamepads (minimal text, approved Phase 7 mock-up).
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

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: page.isWide ? 24 : 16
        spacing: 14

        RowLayout {
            Layout.fillWidth: true
            PC3.Label {
                Layout.fillWidth: true
                text: "Gamepads"
                color: app.textPrimary
                font.pixelSize: page.isWide ? 26 : 22
                font.weight: Font.Bold
            }
            Rectangle {
                implicitWidth: 36; implicitHeight: 36; radius: 18
                color: rHover.hovered ? app.surfaceHover : app.surface
                border.width: 1; border.color: app.border
                Kirigami.Icon { anchors.centerIn: parent; width: 15; height: 15; source: "view-refresh"; isMask: true; color: app.textPrimary }
                HoverHandler { id: rHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: app.refreshGamepads() }
            }
        }

        ColumnLayout {
            visible: app.gamepads.length === 0
            Layout.fillWidth: true
            Layout.fillHeight: true
            Item { Layout.fillHeight: true }
            Kirigami.Icon {
                Layout.alignment: Qt.AlignHCenter
                implicitWidth: 28; implicitHeight: 28
                source: "input-gaming"; isMask: true; color: app.textMuted
            }
            PC3.Label {
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 10
                text: "No active controller"
                color: app.textSecondary
                font.pixelSize: 14
            }
            Item { Layout.fillHeight: true }
        }

        Flickable {
            visible: app.gamepads.length > 0
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentHeight: gpGrid.implicitHeight + 12
            clip: true

            GridLayout {
                id: gpGrid
                width: parent.width
                columns: page.isWide ? 2 : 1
                columnSpacing: 12
                rowSpacing: 12

                Repeater {
                    model: app.gamepads
                    delegate: Rectangle {
                        required property var modelData
                        Layout.fillWidth: true
                        implicitHeight: gpCol.implicitHeight + 28
                        radius: 20
                        color: app.surface
                        border.width: 1; border.color: app.tint(app.accent, 0.55)

                        ColumnLayout {
                            id: gpCol
                            anchors.fill: parent
                            anchors.margins: 14
                            spacing: 14

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 12
                                Rectangle {
                                    implicitWidth: 42; implicitHeight: 42; radius: 13
                                    color: app.tint(app.accent, 0.15)
                                    border.width: 1; border.color: app.tint(app.accent, 0.55)
                                    PC3.Label {
                                        anchors.centerIn: parent
                                        text: "P" + modelData.slot
                                        color: app.accentLight
                                        font.pixelSize: 14; font.weight: Font.Bold
                                    }
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 2
                                    PC3.Label {
                                        Layout.fillWidth: true
                                        text: modelData.name
                                        color: app.textPrimary
                                        font.pixelSize: 15; font.weight: Font.Bold
                                        elide: Text.ElideRight
                                    }
                                    PC3.Label {
                                        Layout.fillWidth: true
                                        text: modelData.node || "/dev/uinput"
                                        color: app.textMuted
                                        font.family: app.monoFamily; font.pixelSize: 11
                                        elide: Text.ElideRight
                                    }
                                }
                                Rectangle {
                                    implicitWidth: 88; implicitHeight: 32; radius: 16
                                    color: app.surface; border.width: 1; border.color: app.borderStrong
                                    PC3.Label { anchors.centerIn: parent; text: "Disconnect"; color: app.textPrimary; font.pixelSize: 12; font.weight: Font.DemiBold }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: app.disconnectGamepad(modelData.device) }
                                }
                            }

                            Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: app.border }

                            RowLayout {
                                Layout.fillWidth: true
                                PC3.Label {
                                    text: "L " + modelData.lx.toFixed(2) + ", " + modelData.ly.toFixed(2)
                                    color: app.textSecondary; font.family: app.monoFamily; font.pixelSize: 11
                                }
                                Item { Layout.fillWidth: true }
                                PC3.Label {
                                    text: "R " + modelData.rx.toFixed(2) + ", " + modelData.ry.toFixed(2)
                                    color: app.textSecondary; font.family: app.monoFamily; font.pixelSize: 11
                                }
                                Item { Layout.fillWidth: true }
                                PC3.Label {
                                    text: "LT " + Math.round(modelData.lt * 100) + "% · RT " + Math.round(modelData.rt * 100) + "%"
                                    color: app.textSecondary; font.family: app.monoFamily; font.pixelSize: 11
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
