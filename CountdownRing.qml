import QtQuick
import qs.Commons
import "Helpers.js" as Helpers

Item {
    id: root

    property int totalSeconds: 120
    property int remainingSeconds: totalSeconds
    property bool running: false
    property color trackColor: Qt.rgba(1, 1, 1, 0.16)
    property color ringColor: "#f59e0b"
    property color textColor: "#ffffff"
    property string fontFamily: Style.font.family

    readonly property real progress: totalSeconds > 0
        ? Math.max(0, Math.min(1, remainingSeconds / totalSeconds))
        : 0

    implicitWidth: Style.space(52)
    implicitHeight: Style.space(52)

    onProgressChanged: canvas.requestPaint()
    onRingColorChanged: canvas.requestPaint()
    onTrackColorChanged: canvas.requestPaint()

    Canvas {
        id: canvas
        anchors.fill: parent
        antialiasing: true

        onPaint: {
            var ctx = getContext("2d")
            ctx.reset()
            var w = width
            var h = height
            var cx = w / 2
            var cy = h / 2
            var stroke = Math.max(3, Math.min(w, h) * 0.1)
            var radius = Math.max(4, Math.min(w, h) / 2 - stroke)

            ctx.lineWidth = stroke
            ctx.lineCap = "round"

            // Background track
            ctx.beginPath()
            ctx.strokeStyle = root.trackColor
            ctx.arc(cx, cy, radius, 0, Math.PI * 2)
            ctx.stroke()

            // Active countdown arc
            if (root.progress > 0) {
                var startAngle = -Math.PI / 2
                var endAngle = startAngle + (Math.PI * 2 * root.progress)
                ctx.beginPath()
                ctx.strokeStyle = root.ringColor
                ctx.arc(cx, cy, radius, startAngle, endAngle)
                ctx.stroke()
            }
        }
    }

    PlainText {
        anchors.centerIn: parent
        text: Helpers.formatDuration(root.remainingSeconds)
        color: root.textColor
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        font.bold: true
    }
}
