/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Sung-style seek bar: animated wave while playing, flat line when paused,
 * vertical white playhead and end dot.
 */
import QtQuick

Item {
    id: bar
    property real from: 0
    property real to: 1
    property real value: 0
    property bool playing: false
    property bool interactive: true
    property color accent: "#FF66B3"
    property color trackColor: "#313139"
    property real phase: 0
    signal seeked(real targetValue)

    implicitHeight: 22

    readonly property real fraction: {
        const span = to - from
        if (span <= 0) return 0
        return Math.max(0, Math.min(1, (value - from) / span))
    }

    Timer {
        interval: 40
        repeat: true
        running: bar.playing && bar.visible && bar.opacity > 0
        onTriggered: {
            bar.phase = (bar.phase + 0.16) % (Math.PI * 2)
            canvas.requestPaint()
        }
    }

    onFractionChanged: canvas.requestPaint()
    onPlayingChanged: canvas.requestPaint()
    onAccentChanged: canvas.requestPaint()
    onTrackColorChanged: canvas.requestPaint()
    onWidthChanged: canvas.requestPaint()

    Canvas {
        id: canvas
        anchors.fill: parent
        onPaint: {
            const ctx = getContext("2d")
            ctx.reset()
            const w = width
            const h = height
            if (w <= 16) return
            const midY = h / 2
            const endX = w - 3
            const thumbX = Math.max(4, Math.min(endX - 4, bar.fraction * (endX - 4) + 2))

            // Played segment
            ctx.beginPath()
            ctx.strokeStyle = bar.accent
            ctx.lineWidth = 2.6
            ctx.lineCap = "round"
            const playEnd = Math.max(2, thumbX - 6)
            if (bar.playing && playEnd > 4) {
                const amp = 4.0
                ctx.moveTo(2, midY + Math.sin(bar.phase) * amp)
                for (let x = 2; x <= playEnd; x += 3) {
                    ctx.lineTo(x, midY + Math.sin(x * 0.22 - bar.phase) * amp)
                }
            } else {
                ctx.moveTo(2, midY)
                ctx.lineTo(playEnd, midY)
            }
            ctx.stroke()

            // Unplayed track
            const restStart = thumbX + 6
            const restEnd = endX - 6
            if (restEnd > restStart) {
                ctx.beginPath()
                ctx.strokeStyle = bar.trackColor
                ctx.lineWidth = 2.8
                ctx.lineCap = "round"
                ctx.moveTo(restStart, midY)
                ctx.lineTo(restEnd, midY)
                ctx.stroke()
            }

            // End dot
            ctx.beginPath()
            ctx.fillStyle = "#FFFFFF"
            ctx.arc(endX, midY, 2.0, 0, Math.PI * 2)
            ctx.fill()

            // Playhead bar
            const rx = thumbX - 1.5
            const ry = midY - 7
            const rw = 3
            const rh = 14
            const rr = 1.5
            ctx.beginPath()
            ctx.fillStyle = "#FFFFFF"
            ctx.moveTo(rx + rr, ry)
            ctx.lineTo(rx + rw - rr, ry)
            ctx.arcTo(rx + rw, ry, rx + rw, ry + rr, rr)
            ctx.lineTo(rx + rw, ry + rh - rr)
            ctx.arcTo(rx + rw, ry + rh, rx + rw - rr, ry + rh, rr)
            ctx.lineTo(rx + rr, ry + rh)
            ctx.arcTo(rx, ry + rh, rx, ry + rh - rr, rr)
            ctx.lineTo(rx, ry + rr)
            ctx.arcTo(rx, ry, rx + rr, ry, rr)
            ctx.closePath()
            ctx.fill()
        }
    }

    MouseArea {
        enabled: bar.interactive && bar.to > bar.from
        anchors.fill: parent
        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
        function emitAt(mx) {
            const frac = Math.max(0, Math.min(1, mx / Math.max(1, width)))
            bar.seeked(bar.from + frac * (bar.to - bar.from))
        }
        onClicked: mouse => emitAt(mouse.x)
        onPositionChanged: mouse => { if (pressed) emitAt(mouse.x) }
    }
}
