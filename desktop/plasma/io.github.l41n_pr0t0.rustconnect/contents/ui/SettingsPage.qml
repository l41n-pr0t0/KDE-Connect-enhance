/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Desktop Settings: Appearance (accent shades matching phone icon palette),
 * Connection (connect by IP), Commands offered TO the phone (moved off the main dashboard
 * because Lock/Unlock run on this PC when triggered from the phone), Device actions, and Service.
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

    property bool showAddCmd: false
    property bool confirmUnpair: false

    Flickable {
        anchors.fill: parent
        anchors.margins: 22
        contentHeight: col.implicitHeight + 20
        clip: true

        ColumnLayout {
            id: col
            width: parent.width
            spacing: 16

            PC3.Label {
                text: "Settings"
                color: app.textPrimary
                font.pixelSize: 24; font.weight: Font.Bold
            }

            // ---- APPEARANCE ----
            PC3.Label {
                text: "APPEARANCE"
                color: app.textMuted
                font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: accRow.implicitHeight + 28
                radius: 18
                color: app.surface
                border.width: 1; border.color: app.border

                RowLayout {
                    id: accRow
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 14
                    PC3.Label {
                        Layout.fillWidth: true
                        text: "Accent color"
                        color: app.textPrimary
                        font.pixelSize: 14; font.weight: Font.DemiBold
                    }
                    RowLayout {
                        spacing: 10
                        Repeater {
                            model: app.accentPalette
                            delegate: Rectangle {
                                required property var modelData
                                readonly property bool selected: modelData.color.toLowerCase() === String(app.accent).toLowerCase()
                                implicitWidth: 32; implicitHeight: 32; radius: 16
                                color: modelData.color
                                border.width: selected ? 3 : 0
                                border.color: "#FFFFFF"
                                PC3.ToolTip.text: modelData.label
                                PC3.ToolTip.visible: swHover.hovered
                                HoverHandler { id: swHover; cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.setAccent(modelData.id) }
                            }
                        }
                    }
                }
            }

            // ---- CONNECTION ----
            PC3.Label {
                text: "CONNECTION"
                color: app.textMuted
                font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: connCol.implicitHeight + 28
                radius: 18
                color: app.surface
                border.width: 1; border.color: app.border

                ColumnLayout {
                    id: connCol
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10
                    PC3.Label {
                        text: "Connect by IP"
                        color: app.textPrimary
                        font.pixelSize: 14; font.weight: Font.DemiBold
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8
                        QQC2.TextField {
                            id: ipField
                            Layout.fillWidth: true
                            placeholderText: "192.168.1.25:1716"
                            color: app.textPrimary
                            placeholderTextColor: app.textMuted
                            background: Rectangle {
                                radius: 12; color: app.surfaceRaised
                                border.width: 1; border.color: ipField.activeFocus ? app.accent : app.border
                            }
                        }
                        Rectangle {
                            implicitWidth: 88; implicitHeight: 38; radius: 19
                            color: app.textPrimary
                            PC3.Label {
                                anchors.centerIn: parent
                                text: "Connect"
                                color: "#000000"
                                font.pixelSize: 12; font.weight: Font.Bold
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                onTapped: {
                                    const h = ipField.text.trim()
                                    if (h === "") return
                                    app.ctl("connect " + app.q(h), null, "Connecting to " + h)
                                    ipField.text = ""
                                }
                            }
                        }
                    }
                }
            }

            // ---- COMMANDS OFFERED TO PHONE (clearly separated from desktop->phone controls) ----
            PC3.Label {
                text: "COMMANDS OFFERED TO PHONE"
                color: app.textMuted
                font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: cmdCol.implicitHeight + 28
                radius: 18
                color: app.surface
                border.width: 1; border.color: app.border

                ColumnLayout {
                    id: cmdCol
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 10
                        PC3.Label {
                            Layout.fillWidth: true
                            text: "These commands appear in your phone's Run Command screen and execute on this computer."
                            color: app.textSecondary
                            font.pixelSize: 12
                            wrapMode: Text.WordWrap
                        }
                        PC3.Label {
                            text: "Restore defaults"
                            color: app.accent
                            font.pixelSize: 12; font.weight: Font.DemiBold
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: app.ctl("command-defaults", null, "Default commands restored") }
                        }
                        Rectangle {
                            implicitWidth: 66; implicitHeight: 30; radius: 15
                            color: app.textPrimary
                            PC3.Label {
                                anchors.centerIn: parent
                                text: "+ Add"
                                color: "#000000"
                                font.pixelSize: 11; font.weight: Font.Bold
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: page.showAddCmd = !page.showAddCmd }
                        }
                    }

                    Repeater {
                        model: app.commands
                        delegate: Rectangle {
                            required property var modelData
                            Layout.fillWidth: true
                            implicitHeight: 44
                            radius: 12
                            color: app.surfaceRaised
                            border.width: 1; border.color: app.border
                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 12
                                anchors.rightMargin: 8
                                spacing: 10
                                Kirigami.Icon {
                                    implicitWidth: 16; implicitHeight: 16
                                    source: {
                                        const k = (modelData.key || modelData.name || "").toLowerCase()
                                        if (k.includes("ping")) return "preferences-desktop-notification-bell"
                                        if (k.includes("unlock")) return "object-unlocked"
                                        if (k.includes("lock")) return "object-locked"
                                        return "utilities-terminal"
                                    }
                                    isMask: true
                                    color: app.textSecondary
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 1
                                    PC3.Label {
                                        text: modelData.name
                                        color: app.textPrimary
                                        font.pixelSize: 13; font.weight: Font.DemiBold
                                    }
                                    PC3.Label {
                                        Layout.fillWidth: true
                                        text: modelData.command || ""
                                        color: app.textMuted
                                        font.family: app.monoFamily
                                        font.pixelSize: 10
                                        elide: Text.ElideRight
                                    }
                                }
                                Rectangle {
                                    implicitWidth: 30; implicitHeight: 30; radius: 15
                                    color: delHover.hovered ? "#2A1215" : "transparent"
                                    Kirigami.Icon {
                                        anchors.centerIn: parent
                                        width: 15; height: 15
                                        source: "edit-delete"
                                        isMask: true
                                        color: delHover.hovered ? app.danger : app.textMuted
                                    }
                                    HoverHandler { id: delHover; cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: app.ctl("command-remove " + app.q(modelData.key || modelData.name), null, "Removed " + modelData.name)
                                    }
                                }
                            }
                        }
                    }

                    // Inline Add Command form
                    ColumnLayout {
                        visible: page.showAddCmd
                        Layout.fillWidth: true
                        spacing: 8
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            QQC2.TextField {
                                id: cmdName
                                Layout.preferredWidth: 160
                                placeholderText: "Name"
                                color: app.textPrimary
                                placeholderTextColor: app.textMuted
                                background: Rectangle {
                                    radius: 10; color: app.surfaceRaised
                                    border.width: 1; border.color: cmdName.activeFocus ? app.accent : app.border
                                }
                            }
                            QQC2.TextField {
                                id: cmdShell
                                Layout.fillWidth: true
                                placeholderText: "Shell command"
                                color: app.textPrimary
                                placeholderTextColor: app.textMuted
                                background: Rectangle {
                                    radius: 10; color: app.surfaceRaised
                                    border.width: 1; border.color: cmdShell.activeFocus ? app.accent : app.border
                                }
                            }
                            Rectangle {
                                implicitWidth: 64; implicitHeight: 36; radius: 18
                                color: app.textPrimary
                                PC3.Label {
                                    anchors.centerIn: parent
                                    text: "Save"
                                    color: "#000000"
                                    font.pixelSize: 12; font.weight: Font.Bold
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        const n = cmdName.text.trim()
                                        const c = cmdShell.text.trim()
                                        if (n === "" || c === "") return
                                        app.ctl("command-add " + app.q(n) + " '|' " + app.q(c), null, "Added " + n)
                                        cmdName.text = ""
                                        cmdShell.text = ""
                                        page.showAddCmd = false
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ---- SERVICE & DEVICE ----
            PC3.Label {
                text: "SERVICE & DEVICE"
                color: app.textMuted
                font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: svcRow.implicitHeight + 28
                radius: 18
                color: app.surface
                border.width: 1; border.color: app.border

                RowLayout {
                    id: svcRow
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10
                    Rectangle {
                        implicitWidth: 8; implicitHeight: 8; radius: 4
                        color: app.serviceUp ? app.accent : app.danger
                    }
                    PC3.Label {
                        Layout.fillWidth: true
                        text: app.serviceUp ? "kdeconnect-rs running" : "kdeconnect-rs stopped"
                        color: app.textPrimary
                        font.pixelSize: 13; font.weight: Font.Medium
                    }
                    Rectangle {
                        visible: app.phone !== null
                        implicitWidth: page.confirmUnpair ? 116 : 74
                        implicitHeight: 32; radius: 16
                        color: page.confirmUnpair ? "#2A1215" : app.surfaceRaised
                        border.width: 1; border.color: page.confirmUnpair ? app.danger : app.borderStrong
                        PC3.Label {
                            anchors.centerIn: parent
                            text: page.confirmUnpair ? "Confirm unpair" : "Unpair"
                            color: page.confirmUnpair ? app.danger : app.textSecondary
                            font.pixelSize: 11; font.weight: Font.DemiBold
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: {
                                if (!page.confirmUnpair) { page.confirmUnpair = true; return }
                                page.confirmUnpair = false
                                if (app.phone) app.ctl("unpair " + app.phone.id, null, "Unpaired")
                            }
                        }
                    }
                    Rectangle {
                        implicitWidth: 74; implicitHeight: 32; radius: 16
                        color: app.surfaceRaised
                        border.width: 1; border.color: app.borderStrong
                        PC3.Label {
                            anchors.centerIn: parent
                            text: app.serviceUp ? "Restart" : "Start"
                            color: app.textPrimary
                            font.pixelSize: 12; font.weight: Font.DemiBold
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: app.runLocalShell("systemctl --user restart kdeconnect-rs", () => app.refresh(true)) }
                    }
                }
            }
        }
    }
}
