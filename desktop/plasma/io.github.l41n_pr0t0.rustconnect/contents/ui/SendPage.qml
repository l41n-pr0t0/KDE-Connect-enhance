/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Send files / folders / text / links / clipboard to phone (opaque background).
 */
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import QtQuick.Dialogs
import org.kde.plasma.components as PC3
import org.kde.kirigami as Kirigami

Rectangle {
    id: page
    required property var app
    property bool isWide: true
    color: app.bg

    property var selectedFiles: []
    property string selectedText: ""
    property bool showTextBox: false

    function selectionSummary() {
        if (selectedFiles.length > 0) {
            return selectedFiles.length === 1
                ? selectedFiles[0].split("/").pop()
                : selectedFiles.length + " files selected"
        }
        if (selectedText !== "") {
            const one = selectedText.replace(/\s+/g, " ").trim()
            return one.length > 48 ? one.slice(0, 48) + "…" : one
        }
        return ""
    }

    function clearSelection() {
        selectedFiles = []
        selectedText = ""
        shareTextArea.text = ""
    }

    function sendTo(dev) {
        if (!dev) return
        if (selectedFiles.length > 0) {
            for (const path of selectedFiles) {
                app.ctl("share " + dev.id + " " + app.q(path), null, "Sent to " + dev.name)
            }
            clearSelection()
            return
        }
        if (selectedText !== "") {
            const isUrl = /^https?:\/\/\S+$/i.test(selectedText.trim())
            if (isUrl) app.ctl("share-url " + dev.id + " " + app.q(selectedText.trim()), null, "Sent link to " + dev.name)
            else app.ctl("share-text " + dev.id + " " + app.q(selectedText), null, "Sent text to " + dev.name)
            clearSelection()
            return
        }
        filePicker.open()
    }

    FileDialog {
        id: filePicker
        title: "Choose files to send"
        fileMode: FileDialog.OpenFiles
        onAccepted: {
            const paths = []
            for (const u of selectedFiles) paths.push(decodeURIComponent(u.toString().replace(/^file:\/\//, "")))
            page.selectedText = ""
            page.selectedFiles = paths
        }
    }

    FolderDialog {
        id: folderPicker
        title: "Choose folder to send"
        onAccepted: {
            const p = decodeURIComponent(selectedFolder.toString().replace(/^file:\/\//, ""))
            page.selectedText = ""
            page.selectedFiles = [p]
        }
    }

    component PickTile: Rectangle {
        id: pt
        property string label
        property string icon
        signal activated()
        Layout.fillWidth: true
        implicitHeight: 82
        radius: 18
        color: ptHover.hovered ? app.surfaceHover : app.surface
        border.width: 1; border.color: ptHover.hovered ? app.borderStrong : app.border
        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 14
            Kirigami.Icon {
                implicitWidth: 20; implicitHeight: 20
                source: pt.icon
                isMask: true
                color: app.textPrimary
            }
            Item { Layout.fillHeight: true }
            PC3.Label {
                text: pt.label
                color: app.textPrimary
                font.pixelSize: 13
                font.weight: Font.DemiBold
            }
        }
        HoverHandler { id: ptHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: pt.activated() }
    }

    Flickable {
        anchors.fill: parent
        anchors.margins: 22
        contentHeight: col.implicitHeight + 16
        clip: true

        ColumnLayout {
            id: col
            width: parent.width
            spacing: 14

            PC3.Label {
                text: "Send to phone"
                color: app.textPrimary
                font.pixelSize: 24
                font.weight: Font.Bold
            }

            PC3.Label {
                text: "SELECTION"
                color: app.textMuted
                font.family: app.monoFamily
                font.pixelSize: 10
                font.letterSpacing: 1.4
            }

            GridLayout {
                Layout.fillWidth: true
                columns: page.isWide ? 4 : 2
                columnSpacing: 10
                rowSpacing: 10

                PickTile { label: "File"; icon: "document-new"; onActivated: filePicker.open() }
                PickTile { label: "Folder"; icon: "folder-new"; onActivated: folderPicker.open() }
                PickTile { label: "Text / Link"; icon: "insert-link"; onActivated: page.showTextBox = !page.showTextBox }
                PickTile {
                    label: "Clipboard"
                    icon: "edit-paste"
                    onActivated: app.runLocalShell("wl-paste -n 2>/dev/null || xclip -o -selection clipboard 2>/dev/null", text => {
                        if (!text || text.trim() === "") {
                            app.showNotice("Clipboard is empty", true)
                            return
                        }
                        page.selectedFiles = []
                        page.selectedText = text
                        page.showTextBox = false
                    })
                }
            }

            Rectangle {
                visible: page.showTextBox
                Layout.fillWidth: true
                implicitHeight: 96
                radius: 16
                color: app.surface
                border.width: 1; border.color: app.borderStrong
                QQC2.TextArea {
                    id: shareTextArea
                    anchors.fill: parent
                    anchors.margins: 10
                    placeholderText: "Paste a link or type text to share…"
                    placeholderTextColor: app.textMuted
                    color: app.textPrimary
                    wrapMode: TextEdit.Wrap
                    background: null
                    onTextChanged: {
                        page.selectedFiles = []
                        page.selectedText = text
                    }
                }
            }

            Rectangle {
                visible: page.selectionSummary() !== ""
                Layout.fillWidth: true
                implicitHeight: 44
                radius: 14
                color: app.tint(app.accent, 0.14)
                border.width: 1; border.color: app.accent
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 14
                    anchors.rightMargin: 10
                    PC3.Label {
                        Layout.fillWidth: true
                        text: page.selectionSummary()
                        color: app.textPrimary
                        font.pixelSize: 13
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    Rectangle {
                        implicitWidth: 26; implicitHeight: 26; radius: 13
                        color: "transparent"
                        Kirigami.Icon {
                            anchors.centerIn: parent
                            width: 14; height: 14
                            source: "dialog-close"
                            isMask: true
                            color: app.textPrimary
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: page.clearSelection() }
                    }
                }
            }

            PC3.Label {
                Layout.topMargin: 4
                text: "RECIPIENT"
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
                    implicitHeight: 62
                    radius: 18
                    color: tHover.hovered ? app.surfaceHover : app.surface
                    border.width: 1; border.color: tHover.hovered ? app.borderStrong : app.border
                    opacity: modelData.reachable ? 1 : 0.65

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 14
                        anchors.rightMargin: 14
                        spacing: 12
                        Rectangle {
                            implicitWidth: 38; implicitHeight: 38; radius: 12
                            color: app.surfaceRaised
                            border.width: 1; border.color: app.border
                            Kirigami.Icon {
                                anchors.centerIn: parent
                                width: 18; height: 18
                                source: "smartphone"
                                isMask: true
                                color: app.textPrimary
                            }
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            PC3.Label {
                                Layout.fillWidth: true
                                text: modelData.name
                                color: app.textPrimary
                                font.pixelSize: 14
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                            }
                            PC3.Label {
                                text: modelData.reachable ? "Click to send" : "Offline — queues automatically"
                                color: app.textMuted
                                font.pixelSize: 11
                            }
                        }
                        Rectangle {
                            implicitWidth: 74; implicitHeight: 32; radius: 16
                            color: app.textPrimary
                            PC3.Label {
                                anchors.centerIn: parent
                                text: page.selectionSummary() !== "" ? "Send" : "Pick"
                                color: "#000000"
                                font.pixelSize: 12
                                font.weight: Font.Bold
                            }
                        }
                    }
                    HoverHandler { id: tHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: page.sendTo(modelData) }
                }
            }

            // Offline queue
            PC3.Label {
                visible: app.queueItems.length > 0
                Layout.topMargin: 8
                text: "OFFLINE QUEUE"
                color: app.textMuted
                font.family: app.monoFamily
                font.pixelSize: 10
                font.letterSpacing: 1.4
            }

            Rectangle {
                visible: app.queueItems.length > 0
                Layout.fillWidth: true
                implicitHeight: qCol.implicitHeight + 24
                radius: 18
                color: app.surface
                border.width: 1; border.color: app.border
                ColumnLayout {
                    id: qCol
                    anchors.fill: parent
                    anchors.margins: 12
                    spacing: 6
                    RowLayout {
                        Layout.fillWidth: true
                        PC3.Label {
                            Layout.fillWidth: true
                            text: app.queueItems.length + " pending item(s)"
                            color: app.textPrimary
                            font.pixelSize: 13
                            font.weight: Font.DemiBold
                        }
                        PC3.Label {
                            text: "Clear"
                            color: app.accent
                            font.pixelSize: 12
                            font.weight: Font.DemiBold
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: app.ctl("queue-clear", null, "Queue cleared") }
                        }
                    }
                    Repeater {
                        model: app.queueItems
                        delegate: PC3.Label {
                            required property string modelData
                            Layout.fillWidth: true
                            text: modelData
                            color: app.textSecondary
                            font.family: app.monoFamily
                            font.pixelSize: 11
                            elide: Text.ElideRight
                        }
                    }
                }
            }
        }
    }
}
