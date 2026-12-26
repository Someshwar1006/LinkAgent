import QtQuick
import "."

// What an AI agent or a build says about its work.
Rectangle {
    id: card
    property var r: ({})
    readonly property bool on: (r.phase ?? "running") === "running"
    height: all.implicitHeight + 24
    radius: 18
    color: Style.card
    Rectangle {
        id: light
        x: 16; y: 18; width: 9; height: 9; radius: 5
        color: card.r.phase === "failed" ? Style.bad : card.r.phase === "done" ? Style.good : card.r.phase === "waiting" ? "#ffcf9e" : Style.accent
        // Two steps a second. A soft change would make the whole desktop draw sixty times a second for hours.
        opacity: card.on && beat.low ? 0.4 : 1
        Timer { id: beat; property bool low: false; interval: 700; repeat: true; running: card.on && card.visible; onTriggered: low = !low }
    }
    Column {
        id: all
        x: 38; y: 12
        width: parent.width - 54
        spacing: 3
        Item {
            width: parent.width
            height: name.height
            Say { id: name; width: parent.width - (pct.visible ? pct.width + 12 : 0); text: card.r.task || card.r.from || ""; font { pixelSize: 14; weight: Font.DemiBold } wrapMode: Text.NoWrap; elide: Text.ElideRight }
            Percent { id: pct; anchors { right: parent.right; verticalCenter: parent.verticalCenter } visible: card.r.percent != null; value: card.r.percent ?? 0; cell: 2.4 }
        }
        Say { width: parent.width; text: [card.r.task ? card.r.from : "", card.r.text].filter(s => s).join(": "); color: Style.dim; font.pixelSize: 13; maximumLineCount: 2; elide: Text.ElideRight }
    }
}
