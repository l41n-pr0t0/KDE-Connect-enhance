/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Remote input matching approved Phase 7 mock-up (minimal copy, drawn mouse glyphs, accent wheel).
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

    readonly property var dev: app.phone
    property bool liveKeyboard: false
    property bool pressEnter: true
    property real pendingDx: 0
    property real pendingDy: 0
    property real lastX: 0
    property real lastY: 0
    property bool moved: false

    Timer {
        id: moveFlush
        interval: 35
        onTriggered: {
            if (!page.dev) return
            const dx = Math.round(page.pendingDx * 2.2)
            const dy = Math.round(page.pendingDy * 2.2)
            page.pendingDx = 0
            page.pendingDy = 0
            if (dx !== 0 || dy !== 0) app.ctl("mouse " + page.dev.id + " move " + dx + " " + dy)
        }
    }

    function sendKey(combo) {
        if (page.dev) app.ctl("key " + page.dev.id + " " + combo)
    }

    function sendTypedText() {
        if (!page.dev || typeArea.text === "") return
        const t = typeArea.text
        app.ctl("type " + page.dev.id + " " + app.q(t), () => {
            if (page.pressEnter) app.ctl("key " + page.dev.id + " enter")
        })
        typeArea.text = ""
    }

    component MouseGlyph: Item {
        property string which: "left"
        implicitWidth: 24; implicitHeight: 28
        readonly property color strokeCol: which === "middle" ? app.accentLight : "#FFFFFF"

        Rectangle {
            anchors.fill: parent
            anchors.topMargin: 2; anchors.bottomMargin: 2
            anchors.leftMargin: 3; anchors.rightMargin: 3
            radius: 9
            color: "transparent"
            border.width: 1.7
            border.color: strokeCol
            clip: true

            Rectangle {
                visible: which === "left"
                x: 0; y: 0; width: parent.width / 2; height: 10
                color: "#FFFFFF"
            }
            Rectangle {
                visible: which === "right"
                x: parent.width / 2; y: 0; width: parent.width / 2; height: 10
                color: "#FFFFFF"
            }
            Rectangle {
                anchors.left: parent.left; anchors.right: parent.right
                y: 9.5; height: 1.5; color: strokeCol
            }
            Rectangle {
                anchors.horizontalCenter: parent.horizontalCenter
                y: 0; width: 1.5; height: 10; color: strokeCol
            }
            Rectangle {
                visible: which === "middle"
                anchors.horizontalCenter: parent.horizontalCenter
                y: 3; width: 3; height: 5; radius: 1.5; color: app.accentLight
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: page.isWide ? 24 : 16
        spacing: 14

        RowLayout {
            Layout.fillWidth: true
            PC3.Label {
                Layout.fillWidth: true
                text: "Remote input"
                color: app.textPrimary
                font.pixelSize: page.isWide ? 26 : 22
                font.weight: Font.Bold
            }
            Rectangle {
                implicitWidth: lkRow.implicitWidth + 28
                implicitHeight: 38; radius: 19
                color: page.liveKeyboard ? app.tint(app.accent, 0.16) : app.surface
                border.width: 1; border.color: page.liveKeyboard ? app.tint(app.accent, 0.55) : app.borderStrong
                RowLayout {
                    id: lkRow
                    anchors.centerIn: parent; spacing: 7
                    Kirigami.Icon {
                        implicitWidth: 16; implicitHeight: 16
                        source: "input-keyboard"; isMask: true
                        color: page.liveKeyboard ? app.accentLight : app.textPrimary
                    }
                    PC3.Label {
                        text: page.liveKeyboard ? "Live on" : "Live keyboard"
                        color: page.liveKeyboard ? app.accentLight : app.textPrimary
                        font.pixelSize: 13; font.weight: Font.DemiBold
                    }
                }
                HoverHandler { cursorShape: Qt.PointingHandCursor }
                TapHandler {
                    onTapped: {
                        page.liveKeyboard = !page.liveKeyboard
                        if (page.liveKeyboard) keyCatcher.forceActiveFocus()
                    }
                }
            }
        }

        GridLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            columns: page.isWide ? 2 : 1
            columnSpacing: 14
            rowSpacing: 14

            // Touchpad + 3 drawn mouse buttons
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: page.isWide ? 105 : -1
                spacing: 10

                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.minimumHeight: 180
                    radius: 22
                    color: app.surface
                    border.width: 1
                    border.color: padMouse.pressed ? app.tint(app.accent, 0.65) : app.borderStrong

                    MouseArea {
                        id: padMouse
                        anchors.fill: parent
                        cursorShape: Qt.CrossCursor
                        onPressed: mouse => { page.lastX = mouse.x; page.lastY = mouse.y; page.moved = false }
                        onPositionChanged: mouse => {
                            if (!pressed) return
                            const dx = mouse.x - page.lastX
                            const dy = mouse.y - page.lastY
                            page.lastX = mouse.x; page.lastY = mouse.y
                            if (Math.abs(dx) + Math.abs(dy) > 1) {
                                page.moved = true
                                page.pendingDx += dx; page.pendingDy += dy
                                if (!moveFlush.running) moveFlush.start()
                            }
                        }
                        onReleased: {
                            if (!page.moved && page.dev) app.ctl("mouse " + page.dev.id + " click")
                        }
                        onWheel: wheel => {
                            if (!page.dev) return
                            app.ctl("mouse " + page.dev.id + " scroll 0 " + (wheel.angleDelta.y > 0 ? 1 : -1))
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    implicitHeight: 58
                    spacing: 10
                    Rectangle {
                        Layout.fillWidth: true; Layout.fillHeight: true; Layout.preferredWidth: 2
                        radius: 18; color: lmHover.hovered ? app.surfaceHover : app.surface
                        border.width: 1; border.color: lmHover.hovered ? app.borderStrong : app.border
                        MouseGlyph { anchors.centerIn: parent; which: "left" }
                        HoverHandler { id: lmHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: if (page.dev) app.ctl("mouse " + page.dev.id + " click") }
                    }
                    Rectangle {
                        Layout.fillHeight: true; Layout.preferredWidth: 66
                        radius: 18; color: mmHover.hovered ? app.surfaceHover : app.surface
                        border.width: 1; border.color: mmHover.hovered ? app.borderStrong : app.border
                        MouseGlyph { anchors.centerIn: parent; which: "middle" }
                        HoverHandler { id: mmHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: if (page.dev) app.ctl("mouse " + page.dev.id + " middle-click") }
                    }
                    Rectangle {
                        Layout.fillWidth: true; Layout.fillHeight: true; Layout.preferredWidth: 2
                        radius: 18; color: rmHover.hovered ? app.surfaceHover : app.surface
                        border.width: 1; border.color: rmHover.hovered ? app.borderStrong : app.border
                        MouseGlyph { anchors.centerIn: parent; which: "right" }
                        HoverHandler { id: rmHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: if (page.dev) app.ctl("mouse " + page.dev.id + " right-click") }
                    }
                }
            }

            // Type & send card
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: page.isWide ? 95 : -1
                implicitHeight: typeCol.implicitHeight + 32
                radius: 20
                color: app.surface
                border.width: 1; border.color: app.border

                ColumnLayout {
                    id: typeCol
                    anchors.fill: parent
                    anchors.margins: 16
                    spacing: 12

                    RowLayout {
                        Layout.fillWidth: true
                        PC3.Label {
                            text: "TYPE AND SEND"
                            color: app.textMuted
                            font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4
                        }
                        Item { Layout.fillWidth: true }
                        PC3.Label {
                            text: "Clear"
                            color: app.accentLight
                            font.pixelSize: 12; font.weight: Font.DemiBold
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: typeArea.text = "" }
                        }
                    }

                    QQC2.TextArea {
                        id: typeArea
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.minimumHeight: 96
                        placeholderText: "Type text"
                        placeholderTextColor: app.textMuted
                        color: app.textPrimary
                        font.pixelSize: 14
                        wrapMode: TextEdit.Wrap
                        selectByMouse: true
                        background: Rectangle {
                            radius: 12; color: app.surfaceRaised
                            border.width: 1; border.color: typeArea.activeFocus ? app.tint(app.accent, 0.55) : app.border
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        PC3.Label {
                            Layout.fillWidth: true
                            text: "Press Enter after sending"
                            color: app.textSecondary
                            font.pixelSize: 13
                        }
                        Rectangle {
                            implicitWidth: 42; implicitHeight: 24; radius: 12
                            color: page.pressEnter ? app.accent : app.surfaceRaised
                            border.width: 1; border.color: page.pressEnter ? app.accent : app.borderStrong
                            Rectangle {
                                width: 18; height: 18; radius: 9; y: 2
                                x: page.pressEnter ? 20 : 2
                                color: page.pressEnter ? "#FFFFFF" : app.textSecondary
                                Behavior on x { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: page.pressEnter = !page.pressEnter }
                        }
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 46; radius: 23
                        color: "#FFFFFF"
                        opacity: typeArea.text !== "" && page.dev && page.dev.reachable ? 1 : 0.36
                        PC3.Label {
                            anchors.centerIn: parent
                            text: "Send to phone"
                            color: "#000000"
                            font.pixelSize: 14; font.weight: Font.Bold
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: if (typeArea.text !== "" && page.dev && page.dev.reachable) page.sendTypedText() }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8
                        Repeater {
                            model: [
                                { label: "Esc", key: "esc" },
                                { label: "Tab", key: "tab" },
                                { label: "Bksp", key: "backspace" },
                                { label: "Enter", key: "enter" }
                            ]
                            delegate: Rectangle {
                                required property var modelData
                                Layout.fillWidth: true
                                implicitHeight: 34; radius: 10
                                color: kHover.hovered ? app.surfaceHover : app.surfaceRaised
                                border.width: 1; border.color: kHover.hovered ? app.borderStrong : app.border
                                PC3.Label {
                                    anchors.centerIn: parent
                                    text: modelData.label
                                    color: app.textSecondary
                                    font.pixelSize: 12; font.weight: Font.DemiBold
                                }
                                HoverHandler { id: kHover; cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: page.sendKey(modelData.key) }
                            }
                        }
                    }
                }
            }
        }

        TextInput {
            id: keyCatcher
            opacity: 0
            Layout.preferredWidth: 1
            Layout.preferredHeight: 1
            focus: page.liveKeyboard
            Keys.onPressed: event => {
                if (!page.liveKeyboard || !page.dev) return
                if (event.key === Qt.Key_Backspace) page.sendKey("backspace")
                else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) page.sendKey("enter")
                else if (event.key === Qt.Key_Tab) page.sendKey("tab")
                else if (event.key === Qt.Key_Escape) page.liveKeyboard = false
                else if (event.text && event.text.length > 0) app.ctl("type " + page.dev.id + " " + app.q(event.text))
                event.accepted = true
            }
        }
    }
}
