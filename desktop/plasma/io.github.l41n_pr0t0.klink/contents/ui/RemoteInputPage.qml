/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Remote input view (desktop -> phone pointer, mouse buttons, live keyboard & Type and send).
 * Side-by-side when wide, stacked when narrow.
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
    property bool pressEnter: false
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
        }, "Sent text")
        typeArea.text = ""
    }

    component MouseGlyph: Item {
        property string which: "left"
        implicitWidth: 20; implicitHeight: 26
        Rectangle {
            anchors.fill: parent; radius: 10
            color: "transparent"
            border.width: 1.6
            border.color: which === "middle" ? app.accent : app.textPrimary
            Rectangle {
                anchors.left: parent.left; anchors.right: parent.right
                anchors.top: parent.top; anchors.topMargin: 10
                height: 1.4; color: which === "middle" ? app.accent : app.textPrimary
            }
            Rectangle {
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.top: parent.top; height: 10; width: 1.4
                color: which === "middle" ? app.accent : app.textPrimary
            }
            Rectangle {
                visible: which === "left"
                x: 2; y: 2; width: 7; height: 7; radius: 3; color: app.textPrimary
            }
            Rectangle {
                visible: which === "right"
                x: 11; y: 2; width: 7; height: 7; radius: 3; color: app.textPrimary
            }
            Rectangle {
                visible: which === "middle"
                anchors.horizontalCenter: parent.horizontalCenter
                y: 4; width: 3; height: 6; radius: 1.5; color: app.accent
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 22
        spacing: 14

        RowLayout {
            Layout.fillWidth: true
            PC3.Label {
                Layout.fillWidth: true
                text: "Remote input"
                color: app.textPrimary
                font.pixelSize: 24; font.weight: Font.Bold
            }
            Rectangle {
                implicitWidth: 132; implicitHeight: 36; radius: 18
                color: page.liveKeyboard ? app.tint(app.accent, 0.2) : app.surface
                border.width: 1; border.color: page.liveKeyboard ? app.accent : app.borderStrong
                RowLayout {
                    anchors.centerIn: parent; spacing: 7
                    Kirigami.Icon {
                        implicitWidth: 16; implicitHeight: 16
                        source: "input-keyboard"; isMask: true
                        color: page.liveKeyboard ? app.accent : app.textPrimary
                    }
                    PC3.Label {
                        text: page.liveKeyboard ? "Live typing ON" : "Live keyboard"
                        color: app.textPrimary
                        font.pixelSize: 12; font.weight: Font.DemiBold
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
            columnSpacing: 16
            rowSpacing: 14

            // Left: Touchpad + 3-button mouse
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 10

                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.minimumHeight: 160
                    radius: 22
                    color: app.surface
                    border.width: 1
                    border.color: padMouse.pressed ? app.accent : app.borderStrong

                    PC3.Label {
                        anchors.centerIn: parent
                        text: padMouse.pressed ? "" : "Drag to move · Tap to click · Scroll wheel"
                        color: app.textMuted
                        font.pixelSize: 12
                    }

                    MouseArea {
                        id: padMouse
                        anchors.fill: parent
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
                    implicitHeight: 54
                    spacing: 10
                    Rectangle {
                        Layout.fillWidth: true; Layout.fillHeight: true; Layout.preferredWidth: 2
                        radius: 16; color: app.surface; border.width: 1; border.color: app.border
                        MouseGlyph { anchors.centerIn: parent; which: "left" }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: if (page.dev) app.ctl("mouse " + page.dev.id + " click") }
                    }
                    Rectangle {
                        Layout.fillHeight: true; Layout.preferredWidth: 62
                        radius: 16; color: app.surface; border.width: 1; border.color: app.border
                        MouseGlyph { anchors.centerIn: parent; which: "middle" }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: if (page.dev) app.ctl("mouse " + page.dev.id + " middle-click") }
                    }
                    Rectangle {
                        Layout.fillWidth: true; Layout.fillHeight: true; Layout.preferredWidth: 2
                        radius: 16; color: app.surface; border.width: 1; border.color: app.border
                        MouseGlyph { anchors.centerIn: parent; which: "right" }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: if (page.dev) app.ctl("mouse " + page.dev.id + " right-click") }
                    }
                }
            }

            // Right: Type & send + quick nav keys
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                implicitHeight: typeCol.implicitHeight + 28
                radius: 22
                color: app.surface
                border.width: 1; border.color: app.border

                ColumnLayout {
                    id: typeCol
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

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
                            color: app.accent
                            font.pixelSize: 12; font.weight: Font.DemiBold
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: typeArea.text = "" }
                        }
                    }

                    QQC2.TextArea {
                        id: typeArea
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.minimumHeight: 90
                        placeholderText: "Type text to enter on " + (page.dev ? page.dev.name : "phone") + "…"
                        placeholderTextColor: app.textMuted
                        color: app.textPrimary
                        font.pixelSize: 14
                        wrapMode: TextEdit.Wrap
                        selectByMouse: true
                        background: Rectangle {
                            radius: 14; color: app.surfaceRaised
                            border.width: 1; border.color: typeArea.activeFocus ? app.accent : app.border
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        PC3.Label {
                            Layout.fillWidth: true
                            text: "Press Enter after sending"
                            color: app.textSecondary
                            font.pixelSize: 12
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
                        implicitHeight: 44; radius: 22
                        color: app.textPrimary
                        opacity: typeArea.text !== "" && page.dev && page.dev.reachable ? 1 : 0.45
                        PC3.Label {
                            anchors.centerIn: parent
                            text: "Send to phone"
                            color: "#000000"
                            font.pixelSize: 13; font.weight: Font.Bold
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: if (typeArea.text !== "" && page.dev && page.dev.reachable) page.sendTypedText() }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 6
                        Repeater {
                            model: [
                                { label: "Back", key: "esc" },
                                { label: "Tab", key: "tab" },
                                { label: "Bksp", key: "backspace" },
                                { label: "Enter", key: "enter" }
                            ]
                            delegate: Rectangle {
                                required property var modelData
                                Layout.fillWidth: true
                                implicitHeight: 32; radius: 10
                                color: app.surfaceRaised
                                border.width: 1; border.color: app.border
                                PC3.Label {
                                    anchors.centerIn: parent
                                    text: modelData.label
                                    color: app.textSecondary
                                    font.pixelSize: 11; font.weight: Font.Medium
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: page.sendKey(modelData.key) }
                            }
                        }
                    }
                }
            }
        }

        // Hidden key catcher for Live keyboard mode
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
