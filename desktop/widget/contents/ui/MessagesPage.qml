/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Messages & Contacts matching approved Phase 7 mock-up (minimal text).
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
    property string tab: "chats"
    property bool composingNew: false

    Component.onCompleted: {
        if (dev) {
            app.loadConversations(dev.id)
            app.loadContacts(dev.id, "")
        }
    }

    function fmtAddresses(addrs) {
        if (!addrs || addrs.length === 0) return "Unknown"
        return addrs.join(", ")
    }

    function fmtTime(ms) {
        if (!ms) return ""
        const d = new Date(ms)
        return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: page.isWide ? 24 : 16
        spacing: 14

        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            PC3.Label {
                Layout.fillWidth: true
                text: "Messages"
                color: app.textPrimary
                font.pixelSize: page.isWide ? 26 : 22
                font.weight: Font.Bold
            }

            Rectangle {
                implicitWidth: 158; implicitHeight: 34; radius: 17
                color: app.surface
                border.width: 1; border.color: app.border
                RowLayout {
                    anchors.fill: parent; anchors.margins: 3; spacing: 2
                    Rectangle {
                        Layout.fillWidth: true; Layout.fillHeight: true; radius: 14
                        color: page.tab === "chats" ? app.surfaceRaised : "transparent"
                        PC3.Label {
                            anchors.centerIn: parent; text: "Chats"
                            color: page.tab === "chats" ? app.textPrimary : app.textMuted
                            font.pixelSize: 12; font.weight: Font.DemiBold
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: page.tab = "chats" }
                    }
                    Rectangle {
                        Layout.fillWidth: true; Layout.fillHeight: true; radius: 14
                        color: page.tab === "contacts" ? app.surfaceRaised : "transparent"
                        PC3.Label {
                            anchors.centerIn: parent; text: "Contacts"
                            color: page.tab === "contacts" ? app.textPrimary : app.textMuted
                            font.pixelSize: 12; font.weight: Font.DemiBold
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: { page.tab = "contacts"; if (page.dev) app.loadContacts(page.dev.id, "") } }
                    }
                }
            }

            Rectangle {
                implicitWidth: 74; implicitHeight: 34; radius: 17
                color: "#FFFFFF"
                PC3.Label { anchors.centerIn: parent; text: "+ New"; color: "#000000"; font.pixelSize: 12; font.weight: Font.Bold }
                HoverHandler { cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: { page.tab = "chats"; page.composingNew = true } }
            }

            Rectangle {
                implicitWidth: 34; implicitHeight: 34; radius: 17
                color: rHover.hovered ? app.surfaceHover : app.surface
                border.width: 1; border.color: app.border
                Kirigami.Icon { anchors.centerIn: parent; width: 15; height: 15; source: "view-refresh"; isMask: true; color: app.textPrimary }
                HoverHandler { id: rHover; cursorShape: Qt.PointingHandCursor }
                TapHandler {
                    onTapped: if (page.dev) {
                        app.loadConversations(page.dev.id)
                        app.loadContacts(page.dev.id, "")
                    }
                }
            }
        }

        PC3.Label {
            visible: app.smsOffline
            text: "Cached"
            color: app.textMuted
            font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.2
        }

        // Chats split
        GridLayout {
            visible: page.tab === "chats"
            Layout.fillWidth: true
            Layout.fillHeight: true
            columns: page.isWide ? 2 : 1
            columnSpacing: 12
            rowSpacing: 12

            Rectangle {
                Layout.fillHeight: true
                Layout.preferredWidth: page.isWide ? 238 : -1
                Layout.fillWidth: !page.isWide
                radius: 20
                color: app.surface
                border.width: 1; border.color: app.border
                clip: true

                ListView {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 4
                    model: app.conversations
                    clip: true

                    delegate: Rectangle {
                        required property var modelData
                        width: ListView.view.width
                        height: 60
                        radius: 13
                        readonly property bool selected: app.activeThreadId === modelData.thread && !page.composingNew
                        color: selected ? app.tint(app.accent, 0.15) : (cHover.hovered ? app.surfaceHover : "transparent")
                        border.width: selected ? 1 : 0
                        border.color: app.tint(app.accent, 0.55)

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 11
                            spacing: 3
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 8
                                PC3.Label {
                                    Layout.fillWidth: true
                                    text: page.fmtAddresses(modelData.addresses)
                                    color: app.textPrimary
                                    font.pixelSize: 13; font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                }
                                PC3.Label {
                                    text: page.fmtTime(modelData.date)
                                    color: app.textMuted
                                    font.family: app.monoFamily; font.pixelSize: 10
                                }
                            }
                            PC3.Label {
                                Layout.fillWidth: true
                                text: (modelData.sent ? "You: " : "") + modelData.body.replace(/\n/g, " ")
                                color: app.textMuted
                                font.pixelSize: 12
                                elide: Text.ElideRight
                            }
                        }
                        HoverHandler { id: cHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: {
                                page.composingNew = false
                                if (page.dev) app.loadThread(page.dev.id, modelData.thread, page.fmtAddresses(modelData.addresses))
                            }
                        }
                    }

                    PC3.Label {
                        visible: app.conversations.length === 0
                        anchors.centerIn: parent
                        text: "No messages"
                        color: app.textMuted
                        font.pixelSize: 13
                    }
                }
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 20
                color: app.surface
                border.width: 1; border.color: app.border

                // New message
                ColumnLayout {
                    visible: page.composingNew
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        PC3.Label { Layout.fillWidth: true; text: "New message"; color: app.textPrimary; font.pixelSize: 15; font.weight: Font.Bold }
                        PC3.Label {
                            text: "Cancel"
                            color: app.accentLight
                            font.pixelSize: 12; font.weight: Font.DemiBold
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: page.composingNew = false }
                        }
                    }

                    QQC2.TextField {
                        id: toField
                        Layout.fillWidth: true
                        placeholderText: "Recipient"
                        color: app.textPrimary
                        placeholderTextColor: app.textMuted
                        background: Rectangle {
                            radius: 12; color: app.surfaceRaised
                            border.width: 1; border.color: toField.activeFocus ? app.tint(app.accent, 0.55) : app.border
                        }
                    }

                    QQC2.TextArea {
                        id: newMsgBody
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        placeholderText: "Message"
                        placeholderTextColor: app.textMuted
                        color: app.textPrimary
                        wrapMode: TextEdit.Wrap
                        background: Rectangle {
                            radius: 12; color: app.surfaceRaised
                            border.width: 1; border.color: newMsgBody.activeFocus ? app.tint(app.accent, 0.55) : app.border
                        }
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 44; radius: 22
                        color: "#FFFFFF"
                        PC3.Label { anchors.centerIn: parent; text: "Send"; color: "#000000"; font.pixelSize: 14; font.weight: Font.Bold }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: {
                                if (!page.dev) return
                                const r = toField.text.trim()
                                const b = newMsgBody.text.trim()
                                if (r === "" || b === "") return
                                app.sendSms(page.dev.id, r, b, () => {
                                    toField.text = ""
                                    newMsgBody.text = ""
                                    page.composingNew = false
                                })
                            }
                        }
                    }
                }

                // Active thread
                ColumnLayout {
                    visible: !page.composingNew
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

                    RowLayout {
                        visible: app.activeThreadId >= 0
                        Layout.fillWidth: true
                        PC3.Label {
                            Layout.fillWidth: true
                            text: app.activeThreadTitle
                            color: app.textPrimary
                            font.pixelSize: 15; font.weight: Font.Bold
                            elide: Text.ElideRight
                        }
                        PC3.Label {
                            text: "SMS"
                            color: app.textMuted
                            font.family: app.monoFamily; font.pixelSize: 10
                        }
                    }

                    Rectangle {
                        visible: app.activeThreadId >= 0
                        Layout.fillWidth: true
                        implicitHeight: 1; color: app.border
                    }

                    ListView {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        spacing: 8
                        clip: true
                        model: app.threadMessages
                        onCountChanged: positionViewAtEnd()

                        delegate: Item {
                            required property var modelData
                            width: ListView.view.width
                            height: bubble.implicitHeight + 4

                            Rectangle {
                                id: bubble
                                anchors.right: modelData.sent ? parent.right : undefined
                                anchors.left: modelData.sent ? undefined : parent.left
                                width: Math.min(parent.width * 0.78, Math.max(84, msgLbl.implicitWidth + 26))
                                implicitHeight: msgCol.implicitHeight + 18
                                radius: 15
                                color: modelData.sent ? app.tint(app.accent, 0.15) : app.surfaceRaised
                                border.width: 1
                                border.color: modelData.sent ? app.tint(app.accent, 0.55) : app.border

                                ColumnLayout {
                                    id: msgCol
                                    anchors.fill: parent
                                    anchors.margins: 9
                                    spacing: 3
                                    PC3.Label {
                                        id: msgLbl
                                        Layout.fillWidth: true
                                        text: modelData.body
                                        color: app.textPrimary
                                        font.pixelSize: 13
                                        wrapMode: Text.WordWrap
                                    }
                                    PC3.Label {
                                        text: page.fmtTime(modelData.date)
                                        color: app.textMuted
                                        font.family: app.monoFamily; font.pixelSize: 9
                                    }
                                }
                            }
                        }

                        PC3.Label {
                            visible: app.activeThreadId < 0
                            anchors.centerIn: parent
                            text: "No thread selected"
                            color: app.textMuted
                            font.pixelSize: 13
                        }
                    }

                    RowLayout {
                        visible: app.activeThreadId >= 0
                        Layout.fillWidth: true
                        spacing: 8
                        QQC2.TextField {
                            id: replyField
                            Layout.fillWidth: true
                            placeholderText: "Message"
                            color: app.textPrimary
                            placeholderTextColor: app.textMuted
                            background: Rectangle {
                                radius: 12; color: app.surfaceRaised
                                border.width: 1; border.color: replyField.activeFocus ? app.tint(app.accent, 0.55) : app.border
                            }
                            onAccepted: replyBtn.send()
                        }
                        Rectangle {
                            id: replyBtn
                            implicitWidth: 68; implicitHeight: 40; radius: 20
                            color: "#FFFFFF"
                            function send() {
                                if (!page.dev) return
                                const t = replyField.text.trim()
                                if (t === "") return
                                app.replySms(page.dev.id, app.activeThreadId, t, () => { replyField.text = "" })
                            }
                            PC3.Label { anchors.centerIn: parent; text: "Send"; color: "#000000"; font.pixelSize: 13; font.weight: Font.Bold }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: replyBtn.send() }
                        }
                    }
                }
            }
        }

        // Contacts tab
        ColumnLayout {
            visible: page.tab === "contacts"
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 10

            QQC2.TextField {
                id: contactSearch
                Layout.fillWidth: true
                placeholderText: "Search"
                color: app.textPrimary
                placeholderTextColor: app.textMuted
                background: Rectangle {
                    radius: 12; color: app.surface
                    border.width: 1; border.color: contactSearch.activeFocus ? app.tint(app.accent, 0.55) : app.border
                }
                onTextChanged: if (page.dev) app.loadContacts(page.dev.id, text)
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 20
                color: app.surface
                border.width: 1; border.color: app.border
                clip: true

                ListView {
                    anchors.fill: parent
                    model: app.contacts
                    clip: true

                    delegate: Rectangle {
                        required property var modelData
                        required property int index
                        width: ListView.view.width
                        height: 62
                        color: ctHover.hovered ? app.surfaceHover : "transparent"

                        Rectangle {
                            visible: index > 0
                            anchors.top: parent.top; anchors.left: parent.left; anchors.right: parent.right
                            height: 1; color: app.border
                        }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 16; anchors.rightMargin: 16
                            spacing: 12
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                PC3.Label { text: modelData.name; color: app.textPrimary; font.pixelSize: 14; font.weight: Font.DemiBold; elide: Text.ElideRight }
                                PC3.Label { text: modelData.number; color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 11 }
                            }
                            Rectangle {
                                implicitWidth: 78; implicitHeight: 30; radius: 15
                                color: app.surfaceRaised; border.width: 1; border.color: app.borderStrong
                                PC3.Label { anchors.centerIn: parent; text: "Message"; color: app.textPrimary; font.pixelSize: 12; font.weight: Font.DemiBold }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    onTapped: {
                                        page.tab = "chats"
                                        page.composingNew = true
                                        toField.text = modelData.number
                                    }
                                }
                            }
                        }
                        HoverHandler { id: ctHover }
                    }

                    PC3.Label {
                        visible: app.contacts.length === 0
                        anchors.centerIn: parent
                        text: "No contacts"
                        color: app.textMuted
                        font.pixelSize: 13
                    }
                }
            }
        }
    }
}
