/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Desktop Settings matching approved Phase 7 mock-up (Black only):
 * This computer -> Name (calls `rename`), Appearance -> Accent (5 presets + custom hex),
 * Connections -> Add by IP, Commands offered to phone, System -> Service / Unpair / About.
 */
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.plasma.plasmoid
import org.kde.plasma.components as PC3
import org.kde.kirigami as Kirigami

Rectangle {
    id: page
    required property var app
    property bool isWide: true
    color: app.bg

    property bool editingName: false
    property bool showCustomHex: false
    property bool showAddCmd: false
    property bool confirmUnpair: false

    Component.onCompleted: if (app.wantCommandAdd) Qt.callLater(openCommandAdd)
    Connections {
        target: page.app
        function onWantCommandAddChanged() { if (page.app.wantCommandAdd) Qt.callLater(page.openCommandAdd) }
    }
    function openCommandAdd() {
        app.wantCommandAdd = false
        showAddCmd = true
        flick.contentY = Math.max(0, Math.min(cmdCol.mapToItem(col, 0, 0).y - 16, flick.contentHeight - flick.height))
        cmdName.forceActiveFocus()
    }

    Flickable {
        id: flick
        anchors.fill: parent
        anchors.margins: page.isWide ? 24 : 16
        contentHeight: col.implicitHeight + 20
        clip: true

        ColumnLayout {
            id: col
            width: parent.width
            spacing: 16

            PC3.Label {
                text: "Settings"
                color: app.textPrimary
                font.pixelSize: page.isWide ? 26 : 22
                font.weight: Font.Bold
            }

            // ---- THIS COMPUTER ----
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 8
                PC3.Label {
                    Layout.leftMargin: 4
                    text: "THIS COMPUTER"
                    color: app.textMuted
                    font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 54
                    radius: 20
                    color: app.surface
                    border.width: 1; border.color: app.border

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 16; anchors.rightMargin: 14
                        spacing: 14

                        PC3.Label {
                            text: "Name"
                            color: app.textPrimary
                            font.pixelSize: 14; font.weight: Font.DemiBold
                        }

                        Item { visible: !page.editingName; Layout.fillWidth: true }

                        RowLayout {
                            visible: !page.editingName
                            spacing: 8
                            PC3.Label {
                                text: app.computerName !== "" ? app.computerName : "—"
                                color: app.textSecondary
                                font.pixelSize: 13
                            }
                            Kirigami.Icon {
                                implicitWidth: 16; implicitHeight: 16
                                source: "go-next-symbolic"; isMask: true; color: app.textMuted
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler {
                                onTapped: {
                                    nameField.text = app.computerName
                                    page.editingName = true
                                    nameField.forceActiveFocus()
                                }
                            }
                        }

                        RowLayout {
                            visible: page.editingName
                            Layout.fillWidth: true
                            Layout.maximumWidth: 320
                            spacing: 8
                            QQC2.TextField {
                                id: nameField
                                Layout.fillWidth: true
                                implicitHeight: 34
                                placeholderText: "Computer name"
                                color: app.textPrimary
                                placeholderTextColor: app.textMuted
                                maximumLength: 32
                                background: Rectangle {
                                    radius: 10; color: app.surfaceRaised
                                    border.width: 1; border.color: nameField.activeFocus ? app.tint(app.accent, 0.55) : app.border
                                }
                                onAccepted: saveNameBtn.save()
                            }
                            Rectangle {
                                id: saveNameBtn
                                implicitWidth: 60; implicitHeight: 34; radius: 17
                                color: "#FFFFFF"
                                function save() {
                                    const v = nameField.text.trim()
                                    if (v !== "") app.renameComputer(v)
                                    page.editingName = false
                                }
                                PC3.Label { anchors.centerIn: parent; text: "Save"; color: "#000000"; font.pixelSize: 12; font.weight: Font.Bold }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: saveNameBtn.save() }
                            }
                        }
                    }
                }
            }

            // ---- APPEARANCE (Black only; accent picker + custom hex) ----
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 8
                PC3.Label {
                    Layout.leftMargin: 4
                    text: "APPEARANCE"
                    color: app.textMuted
                    font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: accCol.implicitHeight
                    radius: 20
                    color: app.surface
                    border.width: 1; border.color: app.border
                    clip: true

                    ColumnLayout {
                        id: accCol
                        anchors.left: parent.left; anchors.right: parent.right
                        spacing: 0

                        RowLayout {
                            Layout.fillWidth: true
                            Layout.margins: 16
                            spacing: 12
                            PC3.Label {
                                Layout.fillWidth: true
                                text: "Accent"
                                color: app.textPrimary
                                font.pixelSize: 14; font.weight: Font.DemiBold
                            }
                            RowLayout {
                                spacing: 10
                                Repeater {
                                    model: app.accentPalette
                                    delegate: Rectangle {
                                        required property var modelData
                                        readonly property bool selected: String(Plasmoid.configuration.customAccent || "") === ""
                                            && modelData.color.toLowerCase() === String(app.accent).toLowerCase()
                                        implicitWidth: 34; implicitHeight: 34; radius: 17
                                        color: "transparent"
                                        border.width: selected ? 2 : 0
                                        border.color: "#FFFFFF"
                                        Rectangle {
                                            anchors.centerIn: parent
                                            width: 26; height: 26; radius: 13
                                            color: modelData.light
                                        }
                                        PC3.ToolTip.text: modelData.label
                                        PC3.ToolTip.visible: swHover.hovered
                                        HoverHandler { id: swHover; cursorShape: Qt.PointingHandCursor }
                                        TapHandler {
                                            onTapped: {
                                                page.showCustomHex = false
                                                app.setAccent(modelData.id)
                                            }
                                        }
                                    }
                                }

                                // Custom hex trigger
                                Rectangle {
                                    readonly property bool selected: String(Plasmoid.configuration.customAccent || "") !== ""
                                    implicitWidth: 34; implicitHeight: 34; radius: 17
                                    color: "transparent"
                                    border.width: selected ? 2 : 0
                                    border.color: "#FFFFFF"
                                    Canvas {
                                        anchors.centerIn: parent
                                        width: 26; height: 26
                                        onPaint: {
                                            const ctx = getContext("2d")
                                            ctx.reset()
                                            const cols = ["#E0218A", "#FFBD59", "#4E9A5C", "#4A86C0", "#8E78D9"]
                                            const step = (Math.PI * 2) / cols.length
                                            for (let i = 0; i < cols.length; i++) {
                                                ctx.beginPath()
                                                ctx.moveTo(13, 13)
                                                ctx.arc(13, 13, 13, i * step, (i + 1) * step)
                                                ctx.closePath()
                                                ctx.fillStyle = cols[i]
                                                ctx.fill()
                                            }
                                        }
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler {
                                        onTapped: {
                                            hexField.text = String(Plasmoid.configuration.customAccent || app.accent).toUpperCase()
                                            page.showCustomHex = !page.showCustomHex
                                        }
                                    }
                                }
                            }
                        }

                        Rectangle { visible: page.showCustomHex; Layout.fillWidth: true; implicitHeight: 1; color: app.border }

                        RowLayout {
                            visible: page.showCustomHex
                            Layout.fillWidth: true
                            Layout.margins: 14
                            spacing: 8
                            QQC2.TextField {
                                id: hexField
                                Layout.fillWidth: true
                                implicitHeight: 36
                                placeholderText: "#E0218A"
                                color: app.textPrimary
                                placeholderTextColor: app.textMuted
                                font.family: app.monoFamily
                                background: Rectangle {
                                    radius: 10; color: app.surfaceRaised
                                    border.width: 1; border.color: hexField.activeFocus ? app.tint(app.accent, 0.55) : app.border
                                }
                                onAccepted: hexApply.apply()
                            }
                            Rectangle {
                                id: hexApply
                                implicitWidth: 68; implicitHeight: 36; radius: 18
                                color: "#FFFFFF"
                                function apply() {
                                    if (app.setCustomAccent(hexField.text)) page.showCustomHex = false
                                    else app.showNotice("Invalid hex", true)
                                }
                                PC3.Label { anchors.centerIn: parent; text: "Apply"; color: "#000000"; font.pixelSize: 12; font.weight: Font.Bold }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: hexApply.apply() }
                            }
                        }
                    }
                }
            }

            // ---- CONNECTIONS ----
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 8
                PC3.Label {
                    Layout.leftMargin: 4
                    text: "CONNECTIONS"
                    color: app.textMuted
                    font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 60
                    radius: 20
                    color: app.surface
                    border.width: 1; border.color: app.border

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 16; anchors.rightMargin: 14
                        spacing: 12
                        PC3.Label {
                            text: "Add by IP"
                            color: app.textPrimary
                            font.pixelSize: 14; font.weight: Font.DemiBold
                        }
                        Item { Layout.fillWidth: true; visible: page.isWide }
                        QQC2.TextField {
                            id: ipField
                            Layout.fillWidth: !page.isWide
                            Layout.preferredWidth: page.isWide ? 240 : -1
                            implicitHeight: 34
                            placeholderText: "192.168.1.25:1716"
                            color: app.textPrimary
                            placeholderTextColor: app.textMuted
                            background: Rectangle {
                                radius: 10; color: app.surfaceRaised
                                border.width: 1; border.color: ipField.activeFocus ? app.tint(app.accent, 0.55) : app.border
                            }
                            onAccepted: connBtn.go()
                        }
                        Rectangle {
                            id: connBtn
                            implicitWidth: 78; implicitHeight: 34; radius: 17
                            color: "#FFFFFF"
                            function go() {
                                const h = ipField.text.trim()
                                if (h === "") return
                                app.ctl("connect " + app.q(h))
                                ipField.text = ""
                            }
                            PC3.Label { anchors.centerIn: parent; text: "Connect"; color: "#000000"; font.pixelSize: 12; font.weight: Font.Bold }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: connBtn.go() }
                        }
                    }
                }
            }

            // ---- COMMANDS OFFERED TO PHONE ----
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 8

                RowLayout {
                    Layout.fillWidth: true
                    Layout.leftMargin: 4; Layout.rightMargin: 4
                    spacing: 12
                    PC3.Label {
                        Layout.fillWidth: true
                        text: "COMMANDS OFFERED TO PHONE"
                        color: app.textMuted
                        font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                    }
                    PC3.Label {
                        text: "Defaults"
                        color: app.accentLight
                        font.pixelSize: 12; font.weight: Font.DemiBold
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: app.ctl("command-defaults") }
                    }
                    Rectangle {
                        implicitWidth: 62; implicitHeight: 28; radius: 14
                        color: "#FFFFFF"
                        PC3.Label { anchors.centerIn: parent; text: "+ Add"; color: "#000000"; font.pixelSize: 11; font.weight: Font.Bold }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: page.showAddCmd = !page.showAddCmd }
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: cmdCol.implicitHeight
                    radius: 20
                    color: app.surface
                    border.width: 1; border.color: app.border
                    clip: true

                    ColumnLayout {
                        id: cmdCol
                        anchors.left: parent.left; anchors.right: parent.right
                        spacing: 0

                        PC3.Label {
                            visible: app.commands.length === 0 && !page.showAddCmd
                            Layout.margins: 16
                            text: "No commands"
                            color: app.textMuted
                            font.pixelSize: 13
                        }

                        Repeater {
                            model: app.commands
                            delegate: Rectangle {
                                required property var modelData
                                required property int index
                                Layout.fillWidth: true
                                implicitHeight: 54
                                color: "transparent"

                                Rectangle {
                                    visible: index > 0
                                    anchors.top: parent.top; anchors.left: parent.left; anchors.right: parent.right
                                    height: 1; color: app.border
                                }

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 16; anchors.rightMargin: 12
                                    spacing: 12
                                    Kirigami.Icon {
                                        implicitWidth: 16; implicitHeight: 16
                                        source: {
                                            const k = (modelData.key || modelData.name || "").toLowerCase()
                                            if (k.includes("ping")) return "preferences-desktop-notification-bell"
                                            if (k.includes("unlock")) return "object-unlocked"
                                            if (k.includes("lock")) return "object-locked"
                                            return "utilities-terminal"
                                        }
                                        isMask: true; color: app.textSecondary
                                    }
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: 1
                                        PC3.Label { text: modelData.name; color: app.textPrimary; font.pixelSize: 13; font.weight: Font.DemiBold; elide: Text.ElideRight }
                                        PC3.Label {
                                            Layout.fillWidth: true
                                            text: modelData.command || ""
                                            color: app.textMuted
                                            font.family: app.monoFamily; font.pixelSize: 10
                                            elide: Text.ElideRight
                                        }
                                    }
                                    Rectangle {
                                        implicitWidth: 30; implicitHeight: 30; radius: 15
                                        color: delHover.hovered ? app.dangerBg : "transparent"
                                        Kirigami.Icon {
                                            anchors.centerIn: parent; width: 15; height: 15
                                            source: "edit-delete"; isMask: true
                                            color: delHover.hovered ? app.danger : app.textMuted
                                        }
                                        HoverHandler { id: delHover; cursorShape: Qt.PointingHandCursor }
                                        TapHandler { onTapped: app.ctl("command-remove " + app.q(modelData.key || modelData.name)) }
                                    }
                                }
                            }
                        }

                        Rectangle { visible: page.showAddCmd && app.commands.length > 0; Layout.fillWidth: true; implicitHeight: 1; color: app.border }

                        RowLayout {
                            visible: page.showAddCmd
                            Layout.fillWidth: true
                            Layout.margins: 12
                            spacing: 8
                            QQC2.TextField {
                                id: cmdName
                                Layout.preferredWidth: 130
                                implicitHeight: 34
                                placeholderText: "Name"
                                color: app.textPrimary; placeholderTextColor: app.textMuted
                                background: Rectangle { radius: 10; color: app.surfaceRaised; border.width: 1; border.color: cmdName.activeFocus ? app.tint(app.accent, 0.55) : app.border }
                            }
                            QQC2.TextField {
                                id: cmdShell
                                Layout.fillWidth: true
                                implicitHeight: 34
                                placeholderText: "Command"
                                color: app.textPrimary; placeholderTextColor: app.textMuted
                                background: Rectangle { radius: 10; color: app.surfaceRaised; border.width: 1; border.color: cmdShell.activeFocus ? app.tint(app.accent, 0.55) : app.border }
                            }
                            Rectangle {
                                implicitWidth: 60; implicitHeight: 34; radius: 17
                                color: "#FFFFFF"
                                PC3.Label { anchors.centerIn: parent; text: "Save"; color: "#000000"; font.pixelSize: 12; font.weight: Font.Bold }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        const n = cmdName.text.trim()
                                        const c = cmdShell.text.trim()
                                        if (n === "" || c === "") return
                                        app.ctl("command-add " + app.q(n) + " '|' " + app.q(c))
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

            // ---- SYSTEM ----
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 8
                PC3.Label {
                    Layout.leftMargin: 4
                    text: "SYSTEM"
                    color: app.textMuted
                    font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: sysCol.implicitHeight
                    radius: 20
                    color: app.surface
                    border.width: 1; border.color: app.border
                    clip: true

                    ColumnLayout {
                        id: sysCol
                        anchors.left: parent.left; anchors.right: parent.right
                        spacing: 0

                        RowLayout {
                            Layout.fillWidth: true
                            Layout.margins: 16
                            spacing: 10
                            Rectangle {
                                implicitWidth: 7; implicitHeight: 7; radius: 3.5
                                color: app.serviceUp ? app.accent : app.danger
                            }
                            PC3.Label {
                                Layout.fillWidth: true
                                text: app.serviceUp ? "Service running" : "Service stopped"
                                color: app.textPrimary
                                font.pixelSize: 14; font.weight: Font.DemiBold
                            }
                            Rectangle {
                                visible: app.phone !== null
                                implicitWidth: page.confirmUnpair ? 114 : 74
                                implicitHeight: 32; radius: 16
                                color: page.confirmUnpair ? app.dangerBg : app.surface
                                border.width: 1; border.color: page.confirmUnpair ? app.danger : app.tint(app.danger, 0.45)
                                PC3.Label {
                                    anchors.centerIn: parent
                                    text: page.confirmUnpair ? "Confirm unpair" : "Unpair"
                                    color: app.danger
                                    font.pixelSize: 12; font.weight: Font.DemiBold
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        if (!page.confirmUnpair) { page.confirmUnpair = true; return }
                                        page.confirmUnpair = false
                                        if (app.phone) app.ctl("unpair " + app.phone.id)
                                    }
                                }
                            }
                            Rectangle {
                                implicitWidth: 74; implicitHeight: 32; radius: 16
                                color: app.surface; border.width: 1; border.color: app.borderStrong
                                PC3.Label {
                                    anchors.centerIn: parent
                                    text: app.serviceUp ? "Restart" : "Start"
                                    color: app.textPrimary
                                    font.pixelSize: 12; font.weight: Font.DemiBold
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: app.runLocalShell("systemctl --user restart klink", () => app.refresh(true)) }
                            }
                        }

                        Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: app.border }

                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: 54
                            color: abHover.hovered ? app.surfaceHover : "transparent"
                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 16; anchors.rightMargin: 14
                                PC3.Label { Layout.fillWidth: true; text: "About"; color: app.textPrimary; font.pixelSize: 14; font.weight: Font.DemiBold }
                                Kirigami.Icon { implicitWidth: 16; implicitHeight: 16; source: "go-next-symbolic"; isMask: true; color: app.textMuted }
                            }
                            HoverHandler { id: abHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: app.goTo("about") }
                        }
                    }
                }
            }
        }
    }
}
