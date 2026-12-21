/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Second Monitor (hidden in nav until issue #13), styled to match approved Phase 7 mock-up.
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
    readonly property var ds: app.displayStatus

    property int cfgW: ds && ds.width ? ds.width : 1920
    property int cfgH: ds && ds.height ? ds.height : 1200
    property real cfgScale: ds && ds.scale ? ds.scale : 1.0
    property string cfgPos: ds && ds.position ? ds.position : "right"
    property string cfgRot: ds && ds.rotation ? ds.rotation : "none"
    property int cfgQuality: ds && ds.quality ? ds.quality : 85
    property bool showPassword: false

    Component.onCompleted: app.refreshDisplayStatus()

    readonly property var presets: [
        { label: "1920×1200", w: 1920, h: 1200, s: 1.0 },
        { label: "1600×1000", w: 1600, h: 1000, s: 1.0 },
        { label: "1920×1080", w: 1920, h: 1080, s: 1.0 },
        { label: "1600×720",  w: 1600, h: 720,  s: 1.0 },
        { label: "1280×800",  w: 1280, h: 800,  s: 1.0 }
    ]

    function applyLiveLayout() {
        if (ds && ds.active) {
            app.ctl("display-layout pos=" + cfgPos + " rot=" + cfgRot + " scale=" + cfgScale, out => app.parseDisplayStatus(out))
        }
    }

    function copyText(label, val) {
        if (!val) return
        app.runLocalShell("printf '%s' " + app.q(val) + " | (wl-copy 2>/dev/null || xclip -selection clipboard 2>/dev/null)", () => {
            app.showNotice("Copied " + label, false)
        })
    }

    component Pill: Rectangle {
        id: pl
        property string label
        property bool active: false
        signal activated()
        Layout.fillWidth: true
        implicitHeight: 36
        radius: 12
        color: active ? app.tint(app.accent, 0.15) : (plHover.hovered ? app.surfaceHover : app.surfaceRaised)
        border.width: 1
        border.color: active ? app.tint(app.accent, 0.55) : (plHover.hovered ? app.borderStrong : app.border)
        PC3.Label {
            anchors.centerIn: parent
            text: pl.label
            color: pl.active ? app.textPrimary : app.textSecondary
            font.pixelSize: 12; font.weight: pl.active ? Font.DemiBold : Font.Medium
        }
        HoverHandler { id: plHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: pl.activated() }
    }

    Flickable {
        anchors.fill: parent
        anchors.margins: page.isWide ? 24 : 16
        contentHeight: col.implicitHeight + 20
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        ColumnLayout {
            id: col
            width: parent.width
            spacing: 14

            PC3.Label {
                text: "Second monitor"
                color: app.textPrimary
                font.pixelSize: page.isWide ? 26 : 22
                font.weight: Font.Bold
            }

            Rectangle {
                visible: page.ds !== null && !page.ds.available
                Layout.fillWidth: true
                implicitHeight: warnLbl.implicitHeight + 24
                radius: 16
                color: app.dangerBg
                border.width: 1; border.color: app.danger
                PC3.Label {
                    id: warnLbl
                    anchors.fill: parent; anchors.margins: 12
                    text: "krdpserver or kscreen-doctor missing"
                    color: app.danger; font.pixelSize: 12
                }
            }

            Rectangle {
                visible: page.ds !== null && page.ds.active
                Layout.fillWidth: true
                implicitHeight: connCol.implicitHeight + 32
                radius: 20
                color: app.surface
                border.width: 1
                border.color: page.ds && page.ds.connected ? app.tint(app.accent, 0.55) : app.borderStrong

                ColumnLayout {
                    id: connCol
                    anchors.fill: parent; anchors.margins: 16
                    spacing: 12

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8
                        Rectangle { implicitWidth: 7; implicitHeight: 7; radius: 3.5; color: page.ds && page.ds.connected ? app.accent : app.accentLight }
                        PC3.Label {
                            Layout.fillWidth: true
                            text: page.ds && page.ds.connected ? page.ds.output : "Waiting"
                            color: app.textPrimary; font.pixelSize: 14; font.weight: Font.Bold; elide: Text.ElideRight
                        }
                        Rectangle {
                            implicitWidth: 68; implicitHeight: 32; radius: 16
                            color: app.surface; border.width: 1; border.color: app.tint(app.accent, 0.55)
                            PC3.Label { anchors.centerIn: parent; text: "Stop"; color: app.accentLight; font.pixelSize: 12; font.weight: Font.DemiBold }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: app.stopSecondMonitor() }
                        }
                    }

                    GridLayout {
                        Layout.fillWidth: true
                        columns: page.isWide ? 3 : 1
                        columnSpacing: 10; rowSpacing: 8

                        Rectangle {
                            Layout.fillWidth: true; implicitHeight: 54; radius: 12
                            color: app.surfaceRaised; border.width: 1; border.color: app.border
                            ColumnLayout {
                                anchors.fill: parent; anchors.margins: 10; spacing: 2
                                PC3.Label { text: "ADDRESS"; color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 9; font.letterSpacing: 1.2 }
                                PC3.Label { Layout.fillWidth: true; text: page.ds ? (page.ds.host + ":" + page.ds.port) : ""; color: app.textPrimary; font.family: app.monoFamily; font.pixelSize: 12; font.weight: Font.Bold; elide: Text.ElideRight }
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: if (page.ds) page.copyText("address", page.ds.host + ":" + page.ds.port) }
                        }
                        Rectangle {
                            Layout.fillWidth: true; implicitHeight: 54; radius: 12
                            color: app.surfaceRaised; border.width: 1; border.color: app.border
                            ColumnLayout {
                                anchors.fill: parent; anchors.margins: 10; spacing: 2
                                PC3.Label { text: "USER"; color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 9; font.letterSpacing: 1.2 }
                                PC3.Label { Layout.fillWidth: true; text: page.ds ? page.ds.user : ""; color: app.textPrimary; font.family: app.monoFamily; font.pixelSize: 12; font.weight: Font.Bold; elide: Text.ElideRight }
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: if (page.ds) page.copyText("user", page.ds.user) }
                        }
                        Rectangle {
                            Layout.fillWidth: true; implicitHeight: 54; radius: 12
                            color: app.surfaceRaised; border.width: 1; border.color: app.border
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 10; spacing: 6
                                ColumnLayout {
                                    Layout.fillWidth: true; spacing: 2
                                    PC3.Label { text: "PASSWORD"; color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 9; font.letterSpacing: 1.2 }
                                    PC3.Label { Layout.fillWidth: true; text: page.ds ? (page.showPassword ? page.ds.password : "••••••••••••") : ""; color: app.textPrimary; font.family: app.monoFamily; font.pixelSize: 12; font.weight: Font.Bold; elide: Text.ElideRight }
                                }
                                PC3.Label {
                                    text: page.showPassword ? "Hide" : "Show"
                                    color: app.accentLight; font.pixelSize: 11; font.weight: Font.DemiBold
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: page.showPassword = !page.showPassword }
                                }
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: if (page.ds) page.copyText("password", page.ds.password) }
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true; spacing: 10
                        Rectangle {
                            visible: page.dev !== null && page.dev.reachable
                            Layout.fillWidth: true; implicitHeight: 40; radius: 20; color: "#FFFFFF"
                            PC3.Label { anchors.centerIn: parent; text: "Send link"; color: "#000000"; font.pixelSize: 13; font.weight: Font.Bold }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: if (page.dev && page.ds && page.ds.url) app.ctl("share-url " + page.dev.id + " " + app.q(page.ds.url)) }
                        }
                        Rectangle {
                            implicitWidth: 104; implicitHeight: 40; radius: 20
                            color: app.surface; border.width: 1; border.color: app.borderStrong
                            PC3.Label { anchors.centerIn: parent; text: "Copy URL"; color: app.textPrimary; font.pixelSize: 13; font.weight: Font.DemiBold }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: if (page.ds) page.copyText("URL", page.ds.url) }
                        }
                    }

                    PC3.Label {
                        visible: page.ds !== null && page.ds.error !== ""
                        Layout.fillWidth: true
                        text: page.ds ? page.ds.error : ""
                        color: app.danger; font.pixelSize: 11; wrapMode: Text.WordWrap
                    }
                }
            }

            GridLayout {
                Layout.fillWidth: true
                columns: page.isWide ? 2 : 1
                columnSpacing: 12; rowSpacing: 12

                Rectangle {
                    Layout.fillWidth: true; Layout.fillHeight: true
                    implicitHeight: resCol.implicitHeight + 30
                    radius: 20; color: app.surface; border.width: 1; border.color: app.border

                    ColumnLayout {
                        id: resCol
                        anchors.fill: parent; anchors.margins: 15; spacing: 12

                        PC3.Label { text: "RESOLUTION & SCALE"; color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4 }

                        Flow {
                            Layout.fillWidth: true; spacing: 6
                            Repeater {
                                model: page.presets
                                delegate: Rectangle {
                                    required property var modelData
                                    readonly property bool active: page.cfgW === modelData.w && page.cfgH === modelData.h
                                    height: 30; width: prLbl.implicitWidth + 20; radius: 15
                                    color: active ? app.tint(app.accent, 0.15) : app.surfaceRaised
                                    border.width: 1; border.color: active ? app.tint(app.accent, 0.55) : app.border
                                    PC3.Label {
                                        id: prLbl; anchors.centerIn: parent
                                        text: modelData.label
                                        color: active ? app.textPrimary : app.textSecondary
                                        font.family: app.monoFamily; font.pixelSize: 11
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: { page.cfgW = modelData.w; page.cfgH = modelData.h; page.cfgScale = modelData.s } }
                                }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true; spacing: 6
                            Repeater {
                                model: [1.0, 1.25, 1.5, 2.0]
                                delegate: Pill {
                                    required property real modelData
                                    label: modelData + "×"
                                    active: Math.abs(page.cfgScale - modelData) < 0.01
                                    onActivated: { page.cfgScale = modelData; page.applyLiveLayout() }
                                }
                            }
                        }
                    }
                }

                Rectangle {
                    Layout.fillWidth: true; Layout.fillHeight: true
                    implicitHeight: layCol.implicitHeight + 30
                    radius: 20; color: app.surface; border.width: 1; border.color: app.border

                    ColumnLayout {
                        id: layCol
                        anchors.fill: parent; anchors.margins: 15; spacing: 12

                        PC3.Label { text: "ORIENTATION"; color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4 }
                        GridLayout {
                            Layout.fillWidth: true; columns: 2; columnSpacing: 8; rowSpacing: 8
                            Pill { label: "Landscape"; active: page.cfgRot === "none"; onActivated: { page.cfgRot = "none"; page.applyLiveLayout() } }
                            Pill { label: "Left"; active: page.cfgRot === "left"; onActivated: { page.cfgRot = "left"; page.applyLiveLayout() } }
                            Pill { label: "Right"; active: page.cfgRot === "right"; onActivated: { page.cfgRot = "right"; page.applyLiveLayout() } }
                            Pill { label: "Flipped"; active: page.cfgRot === "inverted"; onActivated: { page.cfgRot = "inverted"; page.applyLiveLayout() } }
                        }

                        PC3.Label { text: "POSITION"; color: app.textMuted; font.family: app.monoFamily; font.pixelSize: 10; font.letterSpacing: 1.4 }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 6
                            Pill { label: "Left"; active: page.cfgPos === "left"; onActivated: { page.cfgPos = "left"; page.applyLiveLayout() } }
                            Pill { label: "Right"; active: page.cfgPos === "right"; onActivated: { page.cfgPos = "right"; page.applyLiveLayout() } }
                            Pill { label: "Above"; active: page.cfgPos === "above"; onActivated: { page.cfgPos = "above"; page.applyLiveLayout() } }
                            Pill { label: "Below"; active: page.cfgPos === "below"; onActivated: { page.cfgPos = "below"; page.applyLiveLayout() } }
                        }
                    }
                }
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 46; radius: 23
                color: page.ds && page.ds.active ? app.surface : "#FFFFFF"
                border.width: page.ds && page.ds.active ? 1 : 0
                border.color: app.borderStrong
                enabled: page.ds === null || page.ds.available
                opacity: enabled ? 1 : 0.36
                PC3.Label {
                    anchors.centerIn: parent
                    text: page.ds && page.ds.active ? "Restart" : "Start"
                    color: page.ds && page.ds.active ? app.textPrimary : "#000000"
                    font.pixelSize: 14; font.weight: Font.Bold
                }
                HoverHandler { cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: app.startSecondMonitor(page.cfgW, page.cfgH, page.cfgScale, page.cfgPos, page.cfgRot, page.cfgQuality) }
            }
        }
    }
}
