import QtQuick
import "."

// How hot, how busy and how full the laptop is.
Rectangle {
    id: body
    property var l: ({})
    readonly property var v: l.vitals ?? ({})
    readonly property int hot: Math.max(v.cpu ?? 0, v.gpu ?? 0)
    readonly property color glow: hot < 65 ? Style.accent : hot < 82 ? "#ffb87a" : "#ff7a6b"
    height: all.implicitHeight + 34
    radius: 22
    color: Style.card
    Column {
        id: all
        x: 20; y: 17
        width: parent.width - 40
        spacing: 14
        Item {
            width: parent.width
            height: 42
            Digits { id: degrees; anchors.bottom: parent.bottom; text: String(body.v.cpu ?? 0); cell: 5; visible: body.v.cpu != null; color: body.glow; Behavior on color { ColorAnimation { duration: 800 } } }
            Say { anchors { left: degrees.right; leftMargin: 8; bottom: parent.bottom; bottomMargin: -4 } text: body.v.cpu != null ? "°C processor" : "No sensor"; color: Style.soft; font { pixelSize: 14; weight: Font.DemiBold } wrapMode: Text.NoWrap }
            Say { anchors { right: parent.right; bottom: parent.bottom; bottomMargin: -4 } text: body.l.battery != null ? body.l.battery + "%" + (body.l.charging ? ", charging" : " battery") : ""; color: Style.soft; font { pixelSize: 14; weight: Font.DemiBold } wrapMode: Text.NoWrap }
        }
        Repeater {
            model: [
                { name: "Busy", value: body.v.load ?? 0, text: (body.v.load ?? 0) + "%" },
                { name: "Memory", value: body.v.of ? body.v.memory * 100 / body.v.of : 0, text: ((body.v.memory ?? 0) / 1024).toFixed(1) + " of " + Math.round((body.v.of ?? 0) / 1024) + " GB" }
            ]
            Item {
                id: gauge
                required property var modelData
                width: all.width
                height: 18
                Say { id: what; width: 64; anchors.verticalCenter: parent.verticalCenter; text: gauge.modelData.name; font { pixelSize: 13; weight: Font.DemiBold } wrapMode: Text.NoWrap }
                Row {
                    id: dots
                    anchors { left: what.right; right: much.left; rightMargin: 12; verticalCenter: parent.verticalCenter }
                    readonly property int n: 26
                    Repeater {
                        model: dots.n
                        Item { required property int index; width: dots.width / dots.n; height: 6; Rectangle { width: 6; height: 6; radius: 3; color: gauge.modelData.value * dots.n / 100 > parent.index ? Style.accent : Style.line; Behavior on color { ColorAnimation { duration: 300 } } } }
                    }
                }
                Say { id: much; anchors { right: parent.right; verticalCenter: parent.verticalCenter } text: gauge.modelData.text; color: Style.soft; font { pixelSize: 13; weight: Font.DemiBold } wrapMode: Text.NoWrap }
            }
        }
        Say {
            readonly property var more: [body.v.gpu != null ? "Graphics " + body.v.gpu + " °C" : "", body.v.drive != null ? "Drive " + body.v.drive + " °C" : "", (body.v.fans ?? []).some(f => f > 0) ? "Fans " + Math.max(...body.v.fans) + " rpm" : ""].filter(s => s)
            visible: more.length > 0
            width: parent.width
            text: more.join("    ")
            color: Style.dim
            font.pixelSize: 13
        }
    }
}
