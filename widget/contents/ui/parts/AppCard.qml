import QtQuick
import "."

// The phone's most used apps on the desktop. Each opens in a window of its own.
Rectangle {
    id: card
    property Link link
    readonly property bool near: over.hovered
    signal opened()
    radius: 26
    color: Style.thin
    border { width: 1; color: over.hovered ? Style.line : Style.edge }
    clip: true
    Component.onCompleted: link.wantsApps = true
    AppGrid {
        id: grid
        readonly property int rows: Math.max(1, Math.floor((card.height - 14) / 72))
        anchors.centerIn: parent
        width: card.width - 20
        columns: Math.max(3, Math.floor(width / 62))
        high: Math.min(80, (card.height - 14) / rows)
        link: card.link
        list: (card.link?.apps ?? []).slice(0, rows * columns - 1)
        more: list.length > 0
        onAll: card.opened()
        // Nothing opens without the phone.
        opacity: card.link?.main?.here ? 1 : 0.45
        Behavior on opacity { NumberAnimation { duration: 300 } }
    }
    Say {
        anchors { left: parent.left; right: parent.right; margins: 24; verticalCenter: parent.verticalCenter }
        visible: !grid.more
        horizontalAlignment: Text.AlignHCenter
        color: Style.dim
        font.pixelSize: 14
        text: !card.link?.up ? "LinkAgent is not running." : "Your phone's apps show here after LinkAgent was open on the phone, on the same Wi-Fi."
    }
    HoverHandler { id: over }
}
