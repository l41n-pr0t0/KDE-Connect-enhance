/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Desktop Messages & Contacts view (real desktop->phone SMS via kdeconnect-rs deskphone).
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
    property string tab: "chats"   // "chats" | "contacts"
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

    function fmtDate(ms) {
        if (!ms) return ""
        const d = new Date(ms)
        return d.toLocaleDateString() + " " + d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 22
        spacing: 14

        // Header
        RowLayout {
            Layout.fillWidth: true
            spacing: 10
            PC3.Label {
                Layout.fillWidth: true
                text: "Messages"
                color: app.textPrimary
                font.pixelSize: 24
                font.weight: Font.Bold
            }

            // Tab switcher: Chats | Contacts
            Rectangle {
                implicitWidth: 164; implicitHeight: 34; radius: 17
                color: app.surface
                border.width: 1; border.color: app.border
                RowLayout {
                    anchors.fill: parent
                    anchors.margins: 3
                    spacing: 2
                    Rectangle {
                        Layout.fillWidth: true; Layout.fillHeight: true; radius: 14
                        color: page.tab === "chats" ? app.surfaceRaised : "transparent"
                        PC3.Label {
                            anchors.centerIn: parent
                            text: "Chats"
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
                            anchors.centerIn: parent
                            text: "Contacts"
                            color: page.tab === "contacts" ? app.textPrimary : app.textMuted
                            font.pixelSize: 12; font.weight: Font.DemiBold
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: { page.tab = "contacts"; if (page.dev) app.loadContacts(page.dev.id, "") } }
                    }
                }
            }

            Rectangle {
                implicitWidth: 84; implicitHeight: 34; radius: 17
                color: app.textPrimary
                PC3.Label {
                    anchors.centerIn: parent
                    text: "+ New"
                    color: "#000000"
                    font.pixelSize: 12; font.weight: Font.Bold
                }
                HoverHandler { cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: { page.tab = "chats"; page.composingNew = true } }
            }

            Rectangle {
                implicitWidth: 34; implicitHeight: 34; radius: 17
                color: rHover.hovered ? app.surfaceHover : app.surface
                border.width: 1; border.color: app.border
                Kirigami.Icon {
                    anchors.centerIn: parent
                    width: 15; height: 15
                    source: "view-refresh"
                    isMask: true
                    color: app.textPrimary
                }
                HoverHandler { id: rHover; cursorShape: Qt.PointingHandCursor }
                TapHandler {
                    onTapped: if (page.dev) {
                        app.loadConversations(page.dev.id)
                        app.loadContacts(page.dev.id, "")
                    }
                }
            }
        }

        // Offline notice
        PC3.Label {
            visible: app.smsOffline
            text: "Phone offline — showing cached messages"
            color: app.textMuted
            font.pixelSize: 12
        }

        // ---- CHATS TAB ----
        GridLayout {
            visible: page.tab === "chats"
            Layout.fillWidth: true
            Layout.fillHeight: true
            columns: page.isWide ? 2 : 1
            columnSpacing: 14
            rowSpacing: 12

            // Conversations list
            Rectangle {
                Layout.fillHeight: true
                Layout.preferredWidth: page.isWide ? 250 : -1
                Layout.fillWidth: !page.isWide
                radius: 18
                color: app.surface
                border.width: 1; border.color: app.border
                clip: true

                ListView {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 6
                    model: app.conversations
                    clip: true

                    delegate: Rectangle {
                        required property var modelData
                        width: ListView.view.width
                        height: 62
                        radius: 12
                        readonly property bool selected: app.activeThreadId === modelData.thread && !page.composingNew
                        color: selected ? app.tint(app.accent, 0.14) : (cHover.hovered ? app.surfaceHover : "transparent")
                        border.width: selected ? 1 : 0
                        border.color: app.accent

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 10
                            spacing: 3
                            PC3.Label {
                                Layout.fillWidth: true
                                text: page.fmtAddresses(modelData.addresses)
                                color: app.textPrimary
                                font.pixelSize: 13
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                            }
                            PC3.Label {
                                Layout.fillWidth: true
                                text: (modelData.sent ? "You: " : "") + modelData.body.replace(/\n/g, " ")
                                color: app.textMuted
                                font.pixelSize: 11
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
                        width: parent.width - 24
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.WordWrap
                        text: "No conversations cached yet.\nClick Refresh when your phone is connected."
                        color: app.textMuted
                        font.pixelSize: 12
                    }
                }
            }

            // Right side: active thread OR new message composer
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 18
                color: app.surface
                border.width: 1; border.color: app.border

                // New message composer
                ColumnLayout {
                    visible: page.composingNew
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        PC3.Label {
                            Layout.fillWidth: true
                            text: "New message"
                            color: app.textPrimary
                            font.pixelSize: 15; font.weight: Font.Bold
                        }
                        PC3.Label {
                            text: "Cancel"
                            color: app.accent
                            font.pixelSize: 12; font.weight: Font.DemiBold
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: page.composingNew = false }
                        }
                    }

                    QQC2.TextField {
                        id: toField
                        Layout.fillWidth: true
                        placeholderText: "Phone number or contact name"
                        color: app.textPrimary
                        placeholderTextColor: app.textMuted
                        background: Rectangle {
                            radius: 12; color: app.surfaceRaised
                            border.width: 1; border.color: toField.activeFocus ? app.accent : app.border
                        }
                    }

                    QQC2.TextArea {
                        id: newMsgBody
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        placeholderText: "Write your message…"
                        placeholderTextColor: app.textMuted
                        color: app.textPrimary
                        wrapMode: TextEdit.Wrap
                        background: Rectangle {
                            radius: 12; color: app.surfaceRaised
                            border.width: 1; border.color: newMsgBody.activeFocus ? app.accent : app.border
                        }
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 42; radius: 21
                        color: app.textPrimary
                        PC3.Label {
                            anchors.centerIn: parent
                            text: "Send message"
                            color: "#000000"
                            font.pixelSize: 13; font.weight: Font.Bold
                        }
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

                // Active thread view
                ColumnLayout {
                    visible: !page.composingNew
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

                    PC3.Label {
                        visible: app.activeThreadId >= 0
                        Layout.fillWidth: true
                        text: app.activeThreadTitle
                        color: app.textPrimary
                        font.pixelSize: 15; font.weight: Font.Bold
                        elide: Text.ElideRight
                    }

                    Rectangle {
                        visible: app.activeThreadId >= 0
                        Layout.fillWidth: true
                        implicitHeight: 1
                        color: app.border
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
                                width: Math.min(parent.width * 0.78, Math.max(80, msgLbl.implicitWidth + 24))
                                implicitHeight: msgCol.implicitHeight + 16
                                radius: 14
                                color: modelData.sent ? app.tint(app.accent, 0.22) : app.surfaceRaised
                                border.width: 1
                                border.color: modelData.sent ? app.accent : app.border

                                ColumnLayout {
                                    id: msgCol
                                    anchors.fill: parent
                                    anchors.margins: 8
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
                                        text: page.fmtDate(modelData.date)
                                        color: app.textMuted
                                        font.pixelSize: 9
                                    }
                                }
                            }
                        }

                        PC3.Label {
                            visible: app.activeThreadId < 0
                            anchors.centerIn: parent
                            text: "Select a conversation or start a new message"
                            color: app.textMuted
                            font.pixelSize: 13
                        }
                    }

                    // Reply bar
                    RowLayout {
                        visible: app.activeThreadId >= 0
                        Layout.fillWidth: true
                        spacing: 8
                        QQC2.TextField {
                            id: replyField
                            Layout.fillWidth: true
                            placeholderText: "Reply…"
                            color: app.textPrimary
                            placeholderTextColor: app.textMuted
                            background: Rectangle {
                                radius: 18; color: app.surfaceRaised
                                border.width: 1; border.color: replyField.activeFocus ? app.accent : app.border
                            }
                            onAccepted: replyBtn.send()
                        }
                        Rectangle {
                            id: replyBtn
                            implicitWidth: 68; implicitHeight: 36; radius: 18
                            color: app.textPrimary
                            function send() {
                                if (!page.dev) return
                                const t = replyField.text.trim()
                                if (t === "") return
                                app.replySms(page.dev.id, app.activeThreadId, t, () => { replyField.text = "" })
                            }
                            PC3.Label {
                                anchors.centerIn: parent
                                text: "Send"
                                color: "#000000"
                                font.pixelSize: 12; font.weight: Font.Bold
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: replyBtn.send() }
                        }
                    }
                }
            }
        }

        // ---- CONTACTS TAB ----
        ColumnLayout {
            visible: page.tab === "contacts"
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 10

            QQC2.TextField {
                id: contactSearch
                Layout.fillWidth: true
                placeholderText: "Search contacts by name or number…"
                color: app.textPrimary
                placeholderTextColor: app.textMuted
                background: Rectangle {
                    radius: 14; color: app.surface
                    border.width: 1; border.color: contactSearch.activeFocus ? app.accent : app.border
                }
                onTextChanged: if (page.dev) app.loadContacts(page.dev.id, text)
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 18
                color: app.surface
                border.width: 1; border.color: app.border
                clip: true

                ListView {
                    anchors.fill: parent
                    anchors.margins: 10
                    spacing: 6
                    model: app.contacts
                    clip: true

                    delegate: Rectangle {
                        required property var modelData
                        width: ListView.view.width
                        height: 50
                        radius: 12
                        color: ctHover.hovered ? app.surfaceHover : "transparent"

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 12
                            anchors.rightMargin: 10
                            spacing: 12
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 1
                                PC3.Label {
                                    text: modelData.name
                                    color: app.textPrimary
                                    font.pixelSize: 13; font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                }
                                PC3.Label {
                                    text: modelData.number
                                    color: app.textMuted
                                    font.family: app.monoFamily
                                    font.pixelSize: 11
                                }
                            }
                            Rectangle {
                                implicitWidth: 74; implicitHeight: 28; radius: 14
                                color: app.surfaceRaised
                                border.width: 1; border.color: app.borderStrong
                                PC3.Label {
                                    anchors.centerIn: parent
                                    text: "Message"
                                    color: app.textPrimary
                                    font.pixelSize: 11; font.weight: Font.DemiBold
                                }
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
                        text: "No contacts synced yet"
                        color: app.textMuted
                        font.pixelSize: 13
                    }
                }
            }
        }
    }
}
