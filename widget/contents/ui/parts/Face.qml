import QtQuick
import QtQuick.Window
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import "."

// The whole conversation where there is room for it. Otherwise a small card, over which the conversation opens while it is used.
Item {
    id: face
    property var core
    // What is small, and what opens: files beside this one.
    property string little: "Card.qml"
    property string large: "Chat.qml"
    readonly property Item card: tile.item
    readonly property var link: core?.link ?? null
    readonly property bool small: width < 340 || height < 420
    property bool open: false
    property double shut: 0
    // Where the card is in the window, and where the conversation goes. Both are taken when it opens.
    property rect from: Qt.rect(0, 0, 0, 0)
    property rect to: Qt.rect(0, 0, 0, 0)
    readonly property Item ground: Window.contentItem
    // The key of this widget. The conversation comes above all windows, because those may cover the desktop.
    function focusInput() { if (link) { keyed.active = true; keyed.item?.toggle() } }
    // The icon in the taskbar was clicked.
    Connections { target: face.link; function onWanted(n, what) { if (what === "tray") { keyed.active = true; keyed.item?.toggle(true) } } }
    // Made in a quiet moment, so that it is there at once when it is wanted.
    Timer { interval: 4000; running: !!face.link; onTriggered: keyed.active = true }
    Loader { id: keyed; active: false; Component.onCompleted: setSource("Quick.qml", { core: Qt.binding(() => face.core) }) }
    function grow() {
        if (!ground || !link || !card) return
        const p = card.mapToItem(ground, 0, 0)
        from = Qt.rect(p.x, p.y, card.width, card.height)
        to = room()
        open = true
        big.item?.focusInput()
    }
    onSmallChanged: open = false
    // KDE hands the keyboard to a widget that says it is being written in.
    readonly property bool typing: card?.typing ?? false
    onTypingChanged: Plasmoid.status = typing ? PlasmaCore.Types.AcceptingInputStatus : PlasmaCore.Types.ActiveStatus

    // The other widgets on this desktop. Each is in a frame of KDE's, which knows its "applet".
    function others() {
        let frame = face
        while (frame && frame.applet === undefined) frame = frame.parent
        if (!frame?.parent) return []
        const l = []
        for (const c of frame.parent.children)
            if (c !== frame && c.applet && c.visible && c.width > 0) { const p = c.mapToItem(ground, 0, 0); l.push(Qt.rect(p.x, p.y, c.width, c.height)) }
        return l
    }
    // The largest free place beside the card, so that nothing else gets covered. The bars at the top and bottom stay free too.
    function room() {
        const gap = 14, top = 64, end = ground.height - 58, wide = ground.width
        const taken = others()
        taken.push(from)
        const clear = (x, y, w, h) => x >= 16 && y >= top && x + w <= wide - 16 && y + h <= end
            && !taken.some(o => x < o.x + o.width + gap && x + w > o.x - gap && y < o.y + o.height + gap && y + h > o.y - gap)
        let best = null, most = 0
        const bottom = Math.min(from.y + from.height, end)
        for (const w of [480, 440, 400, 360]) {
            // The best place always touches the edge of something.
            const xs = [from.x, from.x + from.width - w]
            for (const o of taken) xs.push(o.x + o.width + gap, o.x - gap - w)
            for (let h = 790; h >= 400; h -= 39) {
                const ys = [bottom - h, end - h, from.y, top]
                for (const o of taken) ys.push(o.y + o.height + gap, o.y - gap - h)
                for (const x of xs) for (const y of ys) {
                    // Near is worth a little more than large, and level with the card looks best.
                    const far = Math.abs(x + w / 2 - from.x - from.width / 2) + Math.abs(y + h - bottom)
                    const worth = w * h - far * 60
                    if (worth > most && clear(x, y, w, h)) { most = worth; best = Qt.rect(x, y, w, h) }
                }
            }
        }
        if (best) return best
        // No room at all on this desktop: then it opens where the card is.
        const w = Math.min(480, wide - 32), h = Math.min(790, end - top)
        return Qt.rect(Math.max(16, Math.min(from.x, wide - w - 16)), Math.max(top, Math.min(bottom - h, end - h)), w, h)
    }

    // The connection is there before any of them, and stays the same.
    function fill() {
        if (!link) return
        whole.setSource(large, { link: link })
        tile.setSource(little, { link: link })
        big.setSource(large, { link: link, popup: true })
    }
    onLinkChanged: fill()
    Component.onCompleted: {
        fill()
        // Another one can be chosen in the widget's settings, under "Keyboard Shortcuts".
        if (String(Plasmoid.globalShortcut) === "") Plasmoid.globalShortcut = "Meta+Space"
    }
    Loader { id: whole; anchors.fill: parent; active: !face.small }
    Connections { target: whole.item; function onStartWanted() { face.core.start() } }
    Loader { id: tile; anchors { fill: parent; leftMargin: 8; rightMargin: 8; topMargin: 4; bottomMargin: 4 } active: face.small }
    // The click that closed it does not open it again.
    Connections {
        target: tile.item
        ignoreUnknownSignals: true
        function onOpened() { if (Date.now() - face.shut > 600) { face.grow(); if (big.item?.view !== undefined) big.item.view = "chat" } }
        function onWanted(view) { face.grow(); if (big.item) big.item.view = view }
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
        function mix(a, b) { return a + (b - a) * t }

        MouseArea { anchors.fill: parent; enabled: face.open; acceptedButtons: Qt.AllButtons; onPressed: m => { face.shut = Date.now(); face.open = false; m.accepted = false } }
        Rectangle {
            id: panel
            x: over.mix(face.from.x, face.to.x)
            y: over.mix(face.from.y, face.to.y)
            width: over.mix(face.from.width, face.to.width)
            height: over.mix(face.from.height, face.to.height)
            opacity: Math.min(1, over.t * 3)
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
                active: face.small && (face.open || over.t > 0 || (face.card?.near ?? false))
                anchors { left: parent.left; bottom: parent.bottom }
                width: face.to.width || 480
                height: face.to.height || 790
                opacity: Math.max(0, over.t * 1.5 - 0.5)
                onLoaded: if (face.open) item.focusInput()
            }
            Connections { target: big.item; function onStartWanted() { face.core.start() } function onClosed() { face.open = false } }
        }
        // It goes back when something else is used, or when nobody has touched it for a while.
        readonly property bool held: big.item?.held ?? false
        Timer { interval: 250; running: face.open && !face.Window.active && !over.held; onTriggered: face.open = false }
        Timer { id: idle; interval: 60000; running: face.open && !near.hovered && !over.held; onTriggered: face.open = false }
        Connections { target: face.link; function onGrown() { if (idle.running) idle.restart() } }
    }
}
