import QtQuick
import QtQuick.Window
import "."

// The whole conversation where there is room for it. Otherwise a small card, over which the conversation opens while it is used.
Item {
    id: face
    property var core
    readonly property var link: core?.link ?? null
    readonly property bool small: width < 340 || height < 420
    property bool open: false
    // Where the card is in the window, taken when it opens.
    property rect from: Qt.rect(0, 0, 0, 0)
    readonly property Item ground: Window.contentItem
    function focusInput() { if (small) grow(); else whole.item?.focusInput() }
    function grow() {
        if (!ground || !link) return
        const p = card.mapToItem(ground, 0, 0)
        from = Qt.rect(p.x, p.y, card.width, card.height)
        open = true
        big.item?.focusInput()
    }
    onSmallChanged: open = false

    Loader { id: whole; anchors.fill: parent; active: !face.small && face.link !== null; sourceComponent: Chat { link: face.link; onStartWanted: face.core.start() } }
    Card {
        id: card
        anchors { fill: parent; leftMargin: 8; rightMargin: 8; topMargin: 4; bottomMargin: 4 }
        visible: face.small && face.link !== null
        opacity: 1 - over.t
        link: face.link
        onOpened: face.grow()
    }

    // Lies over everything on this desktop, but only while it is open.
    Item {
        id: over
        parent: face.ground ?? face
        anchors.fill: parent
        z: 10000
        visible: t > 0
        property real t: face.open ? 1 : 0
        Behavior on t { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
        readonly property real w: Math.min(480, width - 32)
        readonly property real h: Math.min(790, height - 128)
        // It grows upwards from the card and stays clear of the bars at the top and bottom.
        readonly property real x1: Math.max(16, Math.min(face.from.x, width - w - 16))
        readonly property real y1: Math.max(64, Math.min(face.from.y + face.from.height - h, height - h - 58))
        function mix(a, b) { return a + (b - a) * t }

        MouseArea { anchors.fill: parent; enabled: face.open; acceptedButtons: Qt.AllButtons; onPressed: m => { face.open = false; m.accepted = false } }
        Rectangle {
            id: panel
            x: over.mix(face.from.x, over.x1)
            y: over.mix(face.from.y, over.y1)
            width: over.mix(face.from.width, over.w)
            height: over.mix(face.from.height, over.h)
            radius: over.mix(26, 32)
            color: Style.deep
            border { width: 1; color: Style.edge }
            clip: true
            HoverHandler { id: near }
            // Keeps clicks away from what lies below.
            MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; onWheel: w => w.accepted = true }
            Loader {
                id: big
                // Made when the mouse comes near, so that it opens at once.
                active: face.small && face.link !== null && (face.open || over.t > 0 || card.near)
                anchors { left: parent.left; bottom: parent.bottom }
                width: over.w
                height: over.h
                opacity: Math.max(0, over.t * 1.5 - 0.5)
                sourceComponent: Chat {
                    link: face.link
                    color: "transparent"
                    border.width: 0
                    popup: true
                    onStartWanted: face.core.start()
                    onClosed: face.open = false
                }
                onLoaded: if (face.open) item.focusInput()
            }
        }
        // It goes back when something else is used, or when nobody has touched it for a while.
        readonly property bool held: big.item?.held ?? false
        Timer { interval: 250; running: face.open && !face.Window.active && !over.held; onTriggered: face.open = false }
        Timer { id: idle; interval: 60000; running: face.open && !near.hovered && !over.held; onTriggered: face.open = false }
        Connections { target: face.link; function onGrown() { if (idle.running) idle.restart() } }
    }
}
