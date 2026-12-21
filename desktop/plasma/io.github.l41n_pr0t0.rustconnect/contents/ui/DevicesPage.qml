/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Devices view (compact popup / device picker).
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
        anchors.margins: 20
        spacing: 14

        RowLayout {
            Layout.fillWidth: true
            PC3.Label {
                Layout.fillWidth: true
                text: "Devices"
                color: app.textPrimary
                font.pixelSize: 26
                font.weight: Font.Bold
            }
            Rectangle {
                implicitWidth: 36; implicitHeight: 36; radius: 18
                color: refHover.hovered ? app.surfaceHover : app.surface
                border.width: 1; border.color: app.border
                Kirigami.Icon {
                    anchors.centerIn: parent
                    width: 16; height: 16
                    source: "view-refresh"
                    isMask: true
                    color: app.textPrimary
                }
                HoverHandler { id: refHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: app.ctl("refresh", null, "Scanning network…") }
            }
        }

        Flickable {
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentHeight: listCol.implicitHeight + 12
            clip: true

            ColumnLayout {
                id: listCol
                width: parent.width
                spacing: 10

                Rectangle {
                    visible: !app.serviceUp
                    Layout.fillWidth: true
                    implicitHeight: svcCol.implicitHeight + 28
                    radius: 18
                    color: app.surface
                    border.width: 1; border.color: app.danger
                    ColumnLayout {
                        id: svcCol
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 10
                        PC3.Label {
                            Layout.fillWidth: true
                            text: "The kdeconnect-rs service isn't running."
                            color: app.textPrimary
                            font.pixelSize: 13
                            wrapMode: Text.WordWrap
                        }
                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: 40; radius: 20
                            color: app.textPrimary
                            PC3.Label {
                                anchors.centerIn: parent
                                text: "Start service"
                                color: "#000000"
                                font.pixelSize: 13
                                font.weight: Font.Bold
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: app.runLocalShell("systemctl --user start kdeconnect-rs", () => app.refresh(true)) }
                        }
                    }
                }

                PC3.Label {
                    visible: app.pairedDevices.length > 0
                    text: "PAIRED"
                    color: app.textMuted
                    font.family: app.monoFamily
                    font.pixelSize: 10
                    font.letterSpacing: 1.4
                }

                Repeater {
                    model: app.pairedDevices
                    delegate: Rectangle {
                        required property var modelData
                        Layout.fillWidth: true
                        implicitHeight: 66
                        radius: 18
                        color: dHover.hovered ? app.surfaceHover : app.surface
                        border.width: 1
                        border.color: app.phone && app.phone.id === modelData.id ? app.accent : app.border

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 14
                            anchors.rightMargin: 14
                            spacing: 12
                            Rectangle {
                                implicitWidth: 40; implicitHeight: 40; radius: 12
                                color: app.surfaceRaised
                                border.width: 1; border.color: app.border
                                Kirigami.Icon {
                                    anchors.centerIn: parent
                                    width: 20; height: 20
                                    source: "smartphone"
                                    isMask: true
                                    color: modelData.reachable ? app.textPrimary : app.textMuted
                                }
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                PC3.Label {
                                    Layout.fillWidth: true
                                    text: modelData.name
                                    color: modelData.reachable ? app.textPrimary : app.textSecondary
                                    font.pixelSize: 15
                                    font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                }
                                RowLayout {
                                    spacing: 6
                                    Rectangle {
                                        implicitWidth: 7; implicitHeight: 7; radius: 3.5
                                        color: modelData.reachable ? app.accent : app.textMuted
                                    }
                                    PC3.Label {
                                        Layout.fillWidth: true
                                        text: app.statusText(modelData)
                                        color: app.textMuted
                                        font.pixelSize: 12
                                        elide: Text.ElideRight
                                    }
                                }
                            }
                            Kirigami.Icon {
                                implicitWidth: 16; implicitHeight: 16
                                source: "go-next-symbolic"
                                isMask: true
                                color: app.textMuted
                            }
                        }
                        HoverHandler { id: dHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: app.selectDevice(modelData.id) }
                    }
                }

                PC3.Label {
                    visible: app.nearbyDevices.length > 0
                    Layout.topMargin: 8
                    text: "NEARBY"
                    color: app.textMuted
                    font.family: app.monoFamily
                    font.pixelSize: 10
                    font.letterSpacing: 1.4
                }

                Repeater {
                    model: app.nearbyDevices
                    delegate: Rectangle {
                        required property var modelData
                        Layout.fillWidth: true
                        implicitHeight: 62
                        radius: 18
                        color: app.surface
                        border.width: 1; border.color: app.border
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 14
                            anchors.rightMargin: 12
                            spacing: 12
                            PC3.Label {
                                Layout.fillWidth: true
                                text: modelData.name
                                color: app.textPrimary
                                font.pixelSize: 14
                                font.weight: Font.Medium
                                elide: Text.ElideRight
                            }
                            Rectangle {
                                implicitWidth: 64; implicitHeight: 32; radius: 16
                                color: app.textPrimary
                                PC3.Label {
                                    anchors.centerIn: parent
                                    text: "Pair"
                                    color: "#000000"
                                    font.pixelSize: 12
                                    font.weight: Font.Bold
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.ctl("pair " + modelData.id, null, "Pairing request sent") }
                            }
                        }
                    }
                }
            }
        }
    }
}
