import QtQuick
import "."

// One download or copy, live.
Rectangle {
    id: card
    property var job: ({})
    property var link
    readonly property bool active: job.phase === "running" || job.phase === "paused"
    readonly property string kind: job.phase ?? ""
    implicitHeight: col.implicitHeight + 32
    radius: 22
    color: Style.card
    function size(n) {
        const u = ["bytes", "KB", "MB", "GB", "TB"]
        let i = 0
        while (n >= 1000 && i < 4) { n /= 1000; i++ }
        return (i > 1 && n < 100 ? n.toFixed(1) : Math.round(n)) + " " + u[i]
    }
    function wait(s) { return s < 60 ? "less than a minute left" : s < 5400 ? Math.round(s / 60) + " min left" : Math.round(s / 3600) + " hours left" }
    readonly property string detail: {
        const l = []
        if (kind === "done") l.push(job.total > 0 ? "Finished, " + size(job.total) : "Finished")
        else if (kind === "failed") l.push(job.note || "It did not finish")
        else {
            if (kind === "paused") l.push("Paused")
            if (job.total > 0) l.push(size(job.done) + " of " + size(job.total))
            if (job.speed > 0) l.push(size(job.speed) + "/s")
            if (job.left > 0 && kind === "running") l.push(wait(job.left))
            if (!l.length) l.push(job.by || "Running")
        }
        return l.join(", ")
    }
    Column {
        id: col
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: 16 }
        spacing: 12
        Item {
            width: parent.width
            height: names.height
            Column {
                id: names
                width: parent.width - (pct.visible ? pct.width + 14 : 0)
                Say { width: parent.width; text: card.job.name ?? ""; font { pixelSize: 15; weight: Font.DemiBold } wrapMode: Text.NoWrap; elide: Text.ElideMiddle }
                Say { width: parent.width; text: card.detail; color: card.kind === "failed" ? Style.bad : Style.dim; font.pixelSize: 13; maximumLineCount: 2; elide: Text.ElideRight }
            }
            Percent { id: pct; anchors { right: parent.right; verticalCenter: parent.verticalCenter } visible: card.active && card.job.percent != null; value: card.job.percent ?? 0; cell: 3.6 }
        }
        Dots { width: parent.width; visible: card.active && card.job.percent != null; value: card.job.percent ?? 0; off: card.kind === "paused" }
        Row {
            id: buttons
            width: parent.width
            spacing: 10
            visible: card.active && (card.job.can_pause || card.job.can_cancel) === true
            readonly property real each: card.job.can_pause && card.job.can_cancel ? (width - spacing) / 2 : width
            Press {
                visible: card.job.can_pause === true
                width: buttons.each
                height: 40
                label: card.kind === "paused" ? "Go on" : "Pause"
                onPressed: card.link.job(card.job.id, card.kind === "paused" ? "resume" : "pause")
            }
            Press { visible: card.job.can_cancel === true; width: buttons.each; height: 40; label: "Cancel"; onPressed: card.link.job(card.job.id, "cancel") }
        }
    }
}
