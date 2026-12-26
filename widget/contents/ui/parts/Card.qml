import QtQuick
import "."

// The small form: who is there, what runs or was said last, and a line to write on. A click beside that line opens the whole conversation.
Rectangle {
    id: card
    property Link link
    readonly property bool near: over.hovered
    signal opened()
    signal wanted(string view)
    radius: 26
    color: Style.thin
    border { width: 1; color: over.hovered || activeFocus ? Style.line : Style.edge }
    clip: true
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: "LinkAgent. Press to open the conversation."
    Keys.onReturnPressed: e => { if (activeFocus) opened(); else e.accepted = false }
    Keys.onSpacePressed: e => { if (activeFocus) opened(); else e.accepted = false }

    readonly property var phone: link?.main ?? null
    readonly property var job: link?.running[0] ?? null
    // The phone's most used apps, if there is room for them.
    readonly property bool apps: height >= 330 && (link?.apps ?? []).length > 0
    property var asked: null
    property var last: null
    function look() {
        let a = null, q = null
        const n = link?.lines.count ?? 0
        for (let i = n - 1; i >= Math.max(0, n - 12) && !(a && q); i--) {
            const l = JSON.parse(link.lines.get(i).json)
            if (!a && !l.me) a = l
            else if (!q && l.me) { q = l; break }
        }
        last = a
        asked = q
    }
    readonly property bool typing: input.activeFocus
    property string trouble: ""
    function send() {
        const text = input.text.trim()
        if (!text) return
        if (!link?.up) { trouble = "LinkAgent is not running. Click here to start it."; return }
        input.text = ""
        trouble = ""
        link.say(text, why => { if (!input.text) input.text = text; trouble = "That did not reach LinkAgent. Try again in a moment." })
    }
    onLinkChanged: look()
    Component.onCompleted: { look(); link.wantsApps = true }
    Connections { target: card.link; function onGrown() { card.look() } }

    Item {
        id: head
        width: parent.width
        height: 58
        Icon { id: device; x: 18; anchors.verticalCenter: parent.verticalCenter; width: 28; height: 28; box: 40; stroke: 2.6; path: "M7 2h12a5 5 0 0 1 5 5v26a5 5 0 0 1-5 5H7a5 5 0 0 1-5-5V7a5 5 0 0 1 5-5ZM10.500 32.500h5" }
        Say {
            id: name
            anchors { left: device.right; leftMargin: 2; verticalCenter: parent.verticalCenter }
            width: Math.min(implicitWidth, parent.width - 200)
            text: card.phone?.name ?? "LinkAgent"
            font { pixelSize: 15; weight: Font.DemiBold }
            wrapMode: Text.NoWrap; elide: Text.ElideRight
        }
        Row {
            anchors { right: parent.right; rightMargin: 18; verticalCenter: parent.verticalCenter }
            spacing: 7
            Say { visible: card.link?.laptop?.vitals?.cpu != null; text: (card.link?.laptop?.vitals?.cpu ?? "") + " °C"; color: (card.link?.laptop?.vitals?.cpu ?? 0) > 82 ? Style.bad : Style.dim; font.pixelSize: 13; wrapMode: Text.NoWrap; anchors.verticalCenter: parent.verticalCenter; rightPadding: 8 }
            Rectangle { width: 7; height: 7; radius: 4; anchors.verticalCenter: parent.verticalCenter; color: card.link?.dot ?? Style.line }
            Say { text: card.link?.brief ?? ""; color: Style.soft; font.pixelSize: 13; wrapMode: Text.NoWrap; anchors.verticalCenter: parent.verticalCenter }
        }
        Rectangle { anchors { bottom: parent.bottom; left: parent.left; right: parent.right } height: 1; color: Style.hair }
    }

    Column {
        id: body
        anchors { top: head.bottom; bottom: shelf.top; left: parent.left; right: parent.right; topMargin: 14; leftMargin: 20; rightMargin: 20 }
        spacing: 10
        clip: true
        // What runs.
        Column {
            width: parent.width
            spacing: 9
            visible: card.job !== null
            Item {
                width: parent.width
                height: pct.height
                Say { anchors.verticalCenter: parent.verticalCenter; width: parent.width - pct.width - 14; text: (card.job?.name ?? "") + ((card.link?.running.length ?? 0) > 1 ? " and " + (card.link.running.length - 1) + " more" : ""); font { pixelSize: 14; weight: Font.DemiBold } wrapMode: Text.NoWrap; elide: Text.ElideMiddle }
                Percent { id: pct; anchors.right: parent.right; visible: card.job?.percent != null; value: card.job?.percent ?? 0; cell: 2.6 }
            }
            Dots { width: parent.width; visible: card.job?.percent != null; value: card.job?.percent ?? 0; off: card.job?.phase === "paused" }
        }
        Say {
            width: parent.width
            visible: card.asked !== null && card.last !== null && card.asked.at <= card.last.at && card.job === null
            text: card.asked?.text ?? ""
            color: Style.dim
            font.pixelSize: 13
            wrapMode: Text.NoWrap; elide: Text.ElideRight
        }
        Say {
            width: parent.width
            text: card.trouble ? card.trouble : !card.link?.up ? "LinkAgent is not running. Click to start it."
                : card.last ? (card.last.text || "Here you go.") : "Write what you want done, the way you would say it."
            color: card.trouble || card.last?.state === "failed" ? Style.bad : Style.text
            font.pixelSize: 15
            lineHeight: 1.25
            maximumLineCount: Math.max(1, Math.floor((body.height - y - (hint.visible ? 26 : 0)) / 20))
            elide: Text.ElideRight
        }
        Say {
            id: hint
            visible: card.last?.ask != null
            text: "Click to answer"
            color: Style.accent
            font { pixelSize: 13; weight: Font.DemiBold }
            wrapMode: Text.NoWrap
        }
    }

    // One click opens an app of the phone in a window.
    Item {
        id: shelf
        anchors { left: parent.left; right: parent.right; bottom: foot.top; leftMargin: 10; rightMargin: 10; bottomMargin: card.apps ? 4 : 0 }
        height: card.apps ? 92 : 0
        visible: card.apps
        Rectangle { x: 10; width: parent.width - 20; height: 1; color: Style.hair }
        AppGrid {
            anchors { fill: parent; topMargin: 8 }
            columns: Math.max(3, Math.floor(width / 64))
            high: 80
            size: 42
            link: card.link
            list: (card.link?.apps ?? []).slice(0, columns - 1)
            more: true
            onAll: card.wanted("apps")
            // Nothing opens without the phone.
            opacity: card.link?.main?.here ? 1 : 0.45
            Behavior on opacity { NumberAnimation { duration: 300 } }
        }
    }

    Rectangle {
        id: foot
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 12 }
        height: 46
        radius: 23
        color: Style.field
        border { width: input.activeFocus ? 1 : 0; color: Style.accent }
        Say { x: 18; anchors.verticalCenter: parent.verticalCenter; visible: input.text === "" && input.preeditText === ""; text: input.activeFocus ? "Write to LinkAgent" : "Message, or drop a file here"; color: Style.dim; font.pixelSize: 15; wrapMode: Text.NoWrap }
        HoverHandler { cursorShape: Qt.IBeamCursor }
        TapHandler { onTapped: input.forceActiveFocus() }
        TextInput {
            id: input
            anchors { left: parent.left; leftMargin: 18; right: arrow.left; rightMargin: 10; top: parent.top; bottom: parent.bottom }
            verticalAlignment: TextInput.AlignVCenter
            clip: true
            color: Style.text
            selectionColor: Style.accent
            selectedTextColor: Style.ink
            selectByMouse: true
            font { family: Style.font; pixelSize: 15 }
            maximumLength: 4000
            Accessible.name: "Message to LinkAgent"
            onAccepted: card.send()
            Keys.onEscapePressed: { if (text) text = ""; else card.forceActiveFocus() }
        }
        Rectangle {
            id: arrow
            anchors { right: parent.right; rightMargin: 4; verticalCenter: parent.verticalCenter }
            width: 38; height: 38; radius: 19
            color: Style.accent
            scale: push.pressed ? 0.88 : 1
            Behavior on scale { NumberAnimation { duration: 140; easing.type: Easing.OutBack } }
            TapHandler { id: push; onTapped: input.text.trim() ? card.send() : input.forceActiveFocus() }
            Icon { anchors.centerIn: parent; path: "M11 18V4M5 10l6-6 6 6"; color: Style.ink; width: 20; height: 20 }
        }
    }
    HoverHandler { id: over; cursorShape: Qt.PointingHandCursor }
    // The apps have clicks of their own.
    Item { anchors { top: parent.top; left: parent.left; right: parent.right; bottom: shelf.top } TapHandler { onTapped: card.opened() } }
    DropArea {
        id: drop
        anchors.fill: parent
        keys: ["text/uri-list"]
        onDropped: e => { for (const u of e.urls) if (String(u).startsWith("file://")) card.link.sendFile(u); e.accept(Qt.CopyAction) }
        Rectangle {
            anchors.fill: parent
            radius: card.radius
            visible: drop.containsDrag
            color: "#f0191d33"
            border { width: 2; color: Style.accent }
            Say { anchors.centerIn: parent; text: "Drop to send it to " + (card.phone?.name ?? "the phone"); font { pixelSize: 16; weight: Font.DemiBold } }
        }
    }
}
