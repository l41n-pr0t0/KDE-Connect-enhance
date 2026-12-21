/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Devices view matching 6a2b4d6 DeviceCard design, minimal copy.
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

    property string confirmUnpairId: ""

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: page.isWide ? 24 : 16
        spacing: 14

        RowLayout {
            Layout.fillWidth: true
            PC3.Label {
                Layout.fillWidth: true
                text: "Devices"
                color: app.textPrimary
                font.pixelSize: page.isWide ? 26 : 22
                font.weight: Font.Bold
            }
            Rectangle {
                implicitWidth: 38; implicitHeight: 38; radius: 19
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
                TapHandler { onTapped: app.ctl("refresh") }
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
                spacing: 12

                // Service stopped
                ColumnLayout {
                    visible: !app.serviceUp
                    Layout.alignment: Qt.AlignHCenter
                    Layout.topMargin: 40
                    spacing: 14
                    PC3.Label {
                        Layout.alignment: Qt.AlignHCenter
                        text: "Service stopped"
                        color: app.textPrimary
                        font.pixelSize: 16; font.weight: Font.Bold
                    }
                    Rectangle {
                        Layout.alignment: Qt.AlignHCenter
                        implicitWidth: 138; implicitHeight: 42; radius: 21
                        color: "#FFFFFF"
                        PC3.Label { anchors.centerIn: parent; text: "Start service"; color: "#000000"; font.pixelSize: 13; font.weight: Font.Bold }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: app.runLocalShell("systemctl --user start klink", () => app.refresh(true)) }
                    }
                }

                PC3.Label {
                    visible: app.pairedDevices.length > 0
                    text: "PAIRED"
                    color: app.textMuted
                    font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                    Layout.leftMargin: 4
                }

                Repeater {
                    model: app.pairedDevices
                    delegate: Rectangle {
                        required property var modelData
                        readonly property bool confirming: page.confirmUnpairId === modelData.id
                        Layout.fillWidth: true
                        implicitHeight: 96
                        radius: 24
                        color: dHover.hovered ? app.surfaceHover : app.surface
                        border.width: 1
                        border.color: app.phone && app.phone.id === modelData.id ? app.borderStrong : app.border

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 18; anchors.rightMargin: 14
                            spacing: 16

                            RowLayout {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                spacing: 16

                                Rectangle {
                                    implicitWidth: 60; implicitHeight: 60; radius: 18
                                    color: app.surfaceRaised
                                    border.width: 1; border.color: app.border
                                    Kirigami.Icon {
                                        anchors.centerIn: parent
                                        width: 26; height: 26
                                        source: "smartphone"
                                        isMask: true
                                        color: modelData.reachable ? app.textPrimary : app.textMuted
                                    }
                                }

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 4
                                    PC3.Label {
                                        Layout.fillWidth: true
                                        text: modelData.name
                                        color: modelData.reachable ? app.textPrimary : app.textSecondary
                                        font.pixelSize: 18
                                        font.weight: Font.Bold
                                        elide: Text.ElideRight
                                    }
                                    RowLayout {
                                        spacing: 7
                                        Rectangle {
                                            implicitWidth: 7; implicitHeight: 7; radius: 3.5
                                            color: modelData.reachable ? app.accent : app.borderStrong
                                        }
                                        PC3.Label {
                                            Layout.fillWidth: true
                                            text: app.statusText(modelData)
                                            color: app.textSecondary
                                            font.pixelSize: 13
                                            elide: Text.ElideRight
                                        }
                                    }
                                }

                                TapHandler {
                                    onTapped: {
                                        page.confirmUnpairId = ""
                                        app.selectDevice(modelData.id)
                                    }
                                }
                            }

                            Rectangle {
                                implicitWidth: confirming ? 76 : 34
                                implicitHeight: 34; radius: 17
                                color: confirming ? app.dangerBg : "transparent"
                                border.width: confirming ? 1 : 0
                                border.color: app.danger
                                PC3.Label {
                                    visible: confirming
                                    anchors.centerIn: parent
                                    text: "Unpair"
                                    color: app.danger
                                    font.pixelSize: 12; font.weight: Font.DemiBold
                                }
                                Kirigami.Icon {
                                    visible: !confirming
                                    anchors.centerIn: parent
                                    width: 18; height: 18
                                    source: "overflow-menu"
                                    isMask: true
                                    color: app.textMuted
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        if (!confirming) {
                                            page.confirmUnpairId = modelData.id
                                        } else {
                                            page.confirmUnpairId = ""
                                            app.ctl("unpair " + modelData.id)
                                        }
                                    }
                                }
                            }
                        }

                        HoverHandler { id: dHover; cursorShape: Qt.PointingHandCursor }
                    }
                }

                PC3.Label {
                    visible: app.nearbyDevices.length > 0
                    Layout.topMargin: 8
                    Layout.leftMargin: 4
                    text: "NEARBY"
                    color: app.textMuted
                    font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                }

                Repeater {
                    model: app.nearbyDevices
                    delegate: Rectangle {
                        required property var modelData
                        Layout.fillWidth: true
                        implicitHeight: 84
                        radius: 24
                        color: app.surface
                        border.width: 1; border.color: app.border

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 18; anchors.rightMargin: 16
                            spacing: 16

                            Rectangle {
                                implicitWidth: 52; implicitHeight: 52; radius: 16
                                color: app.surfaceRaised
                                border.width: 1; border.color: app.border
                                Kirigami.Icon {
                                    anchors.centerIn: parent
                                    width: 24; height: 24
                                    source: "smartphone"
                                    isMask: true
                                    color: app.textPrimary
                                }
                            }

                            PC3.Label {
                                Layout.fillWidth: true
                                text: modelData.name
                                color: app.textPrimary
                                font.pixelSize: 17
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                            }

                            Rectangle {
                                implicitWidth: 68; implicitHeight: 36; radius: 18
                                color: "#FFFFFF"
                                PC3.Label {
                                    anchors.centerIn: parent
                                    text: "Pair"
                                    color: "#000000"
                                    font.pixelSize: 13; font.weight: Font.Bold
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.startPairing(modelData) }
                            }
                        }
                    }
                }
            }
        }
    }
}
