import QtQuick

// A hundred dots are a hundred percent, and there may be more than a hundred. Drawn once per change.
Canvas {
    id: c
    property real value: 0
    property int columns: 50
    property bool warm: false
    property bool off: false
    property int most: 100
    readonly property int rows: most / columns
    readonly property real cell: width / columns
    implicitHeight: rows * cell
    height: implicitHeight
    Accessible.role: Accessible.ProgressBar
    Accessible.name: Math.round(value) + " percent"
    onValueChanged: requestPaint()
    onWidthChanged: requestPaint()
    onOffChanged: requestPaint()
    function mix(a, b, t) { return Qt.rgba(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, 1) }
    function shade(t) {
        const l = warm ? ["#e98ba6", "#f4a888", "#ffc56b"] : ["#8f86e6", "#e9a9d6", "#ffc56b"]
        const p = t * 2, i = Math.min(1, Math.floor(p))
        return mix(Qt.color(l[i]), Qt.color(l[i + 1]), p - i)
    }
    onPaint: {
        const g = getContext("2d")
        g.reset()
        const lit = Math.max(0, Math.min(most, value))
        for (let x = 0; x < columns; x++) {
            // Louder than the laptop was built for shows in another colour.
            const over = x * rows - 100
            const on = off ? Qt.color("#4a5078") : over >= 0 && most > 100 ? mix(Qt.color("#ffb87a"), Qt.color("#ff7a6b"), over / 50) : shade(columns > 1 ? Math.min(1, x / (100 / rows - 1)) : 0)
            for (let y = 0; y < rows; y++) {
                // Filled column by column. The dot in progress shows how far it is.
                const part = Math.max(0, Math.min(1, lit - (x * rows + y)))
                g.fillStyle = mix(Qt.color("#2b3052"), on, part)
                g.beginPath()
                g.arc((x + 0.5) * cell, (y + 0.5) * cell, cell * 0.36, 0, 2 * Math.PI)
                g.fill()
            }
        }
    }
}
