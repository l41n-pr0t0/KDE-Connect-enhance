/*
 * SPDX-FileCopyrightText: 2026 l41n-pr0t0
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Navya TS's faceted K mark, tinted to the active accent shades.
 */
import QtQuick

Canvas {
    id: logo
    property color dark: "#A30F5D"
    property color mid: "#E0218A"
    property color light: "#FF66B3"

    implicitWidth: 24
    implicitHeight: 24

    onDarkChanged: requestPaint()
    onMidChanged: requestPaint()
    onLightChanged: requestPaint()
    onWidthChanged: requestPaint()
    onHeightChanged: requestPaint()

    onPaint: {
        const ctx = getContext("2d")
        ctx.reset()
        const s = Math.min(width / 64, height / 60)
        const ox = (width - 64 * s) / 2
        const oy = (height - 60 * s) / 2
        ctx.translate(ox, oy)
        ctx.scale(s, s)
        ctx.translate(-22, -24)

        function poly(pts, color) {
            ctx.beginPath()
            ctx.moveTo(pts[0], pts[1])
            for (let i = 2; i < pts.length; i += 2) ctx.lineTo(pts[i], pts[i + 1])
            ctx.closePath()
            ctx.fillStyle = color
            ctx.fill()
        }

        poly([30.82, 31.94, 42.04, 36.43, 42.04, 72.32, 30.82, 76.06], dark)
        poly([32.31, 33.44, 41.29, 37.17, 41.29, 71.57, 32.31, 74.56], mid)
        poly([30.82, 31.94, 32.31, 33.44, 32.31, 74.56, 30.82, 76.06], light)
        poly([30.82, 31.94, 42.04, 36.43, 41.29, 37.92, 32.31, 33.44], light)
        poly([32.31, 74.56, 41.29, 71.57, 42.04, 72.32, 30.82, 76.06], mid)
        poly([42.04, 55.12, 61.48, 43.9, 77.18, 37.92, 56.24, 52.13], dark)
        poly([42.04, 55.12, 61.48, 43.9, 77.18, 37.92], light)
        poly([42.04, 55.12, 77.18, 37.92, 56.24, 52.13], mid)
        poly([42.04, 55.12, 61.48, 63.35, 72.69, 74.56, 56.24, 66.34], dark)
        poly([42.04, 55.12, 61.48, 63.35, 72.69, 74.56], mid)
        poly([42.04, 55.12, 72.69, 74.56, 56.24, 66.34], light)
    }
}
