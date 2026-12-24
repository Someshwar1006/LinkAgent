import QtQuick

// Numbers made of dots, like everything else that is counted here.
Canvas {
    id: c
    property string text
    property real cell: 3
    property color color: "#f2f5f8"
    readonly property var shapes: ({
        "0": "01110100011000110001100011000101110", "1": "00100011000010000100001000010001110",
        "2": "01110100010000100010001000100011111", "3": "11110000010000101110000010000111110",
        "4": "00010001100101010010111110001000010", "5": "11111100001111000001000011000101110",
        "6": "01110100001000011110100011000101110", "7": "11111000010001000100010000100001000",
        "8": "01110100011000101110100011000101110", "9": "01110100011000101111000010000101110",
        ":": "0010100", "-": "00000000000000011111000000000000000"
    })
    function wide(ch) { return ch === ":" ? 1 : 5 }
    implicitWidth: { let w = 0; for (const ch of text) w += wide(ch) + 1; return Math.max(0, w - 1) * cell }
    implicitHeight: 7 * cell
    width: implicitWidth
    height: implicitHeight
    onTextChanged: requestPaint()
    onColorChanged: requestPaint()
    Accessible.role: Accessible.StaticText
    Accessible.name: text
    onPaint: {
        const g = getContext("2d")
        g.reset()
        g.fillStyle = color
        let left = 0
        for (const ch of text) {
            const s = shapes[ch] ?? "", w = wide(ch)
            for (let i = 0; i < s.length; i++) {
                if (s[i] !== "1") continue
                g.beginPath()
                g.arc((left + i % w + 0.5) * cell, (Math.floor(i / w) + 0.5) * cell, cell * 0.44, 0, 2 * Math.PI)
                g.fill()
            }
            left += w + 1
        }
    }
}
