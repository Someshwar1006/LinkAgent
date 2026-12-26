import QtQuick
import "."

// A request with several steps: which are done, which one is on, and what came of them.
Rectangle {
    id: steps
    property var list: []
    height: all.implicitHeight + 28
    radius: 22
    color: Style.card
    Column {
        id: all
        x: 16; y: 14
        width: parent.width - 32
        spacing: 11
        Repeater {
            model: steps.list
            Item {
                id: step
                required property var modelData
                readonly property string state: modelData.state ?? ""
                width: all.width
                height: words.implicitHeight
                Icon { visible: step.state === "done" || step.state === "failed"; width: 19; height: 19; y: 1; color: step.state === "done" ? Style.good : Style.bad; path: step.state === "done" ? "M4.500 11.500 9 16l8.500-10" : "M5.500 5.500l11 11M16.500 5.500l-11 11" }
                Rectangle {
                    visible: step.state !== "done" && step.state !== "failed"
                    x: 5; y: 7; width: 9; height: 9; radius: 5
                    color: step.state === "working" ? Style.accent : Style.line
                    SequentialAnimation on scale { running: step.state === "working" && step.visible; loops: Animation.Infinite; alwaysRunToEnd: true; NumberAnimation { to: 1.5; duration: 420; easing.type: Easing.InOutSine } NumberAnimation { to: 1; duration: 420; easing.type: Easing.InOutSine } }
                }
                Column {
                    id: words
                    x: 32
                    width: parent.width - 32
                    Say { width: parent.width; text: step.modelData.text; color: step.state ? Style.text : Style.dim; font { pixelSize: 14; weight: step.state === "working" ? Font.DemiBold : Font.Normal } }
                    Say { width: parent.width; visible: text !== ""; text: step.modelData.note ?? ""; color: step.state === "failed" ? Style.bad : Style.dim; font.pixelSize: 13 }
                }
            }
        }
    }
}
