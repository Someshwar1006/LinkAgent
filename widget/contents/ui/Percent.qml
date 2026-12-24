import QtQuick
import "."

Row {
    id: p
    property real value
    property real cell: 3
    property color color: Style.text
    spacing: 4
    Digits { id: d; text: Math.round(p.value); cell: p.cell; color: p.color }
    Say { text: "%"; color: Style.soft; font { pixelSize: 14; weight: Font.DemiBold } wrapMode: Text.NoWrap; y: d.height - baselineOffset }
}
