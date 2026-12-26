import QtQuick
import "."

// The small form, with the same slides as the app: what matters most is first, and the wheel or a swipe shows the next. A click beside that line opens the whole conversation.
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
    // One second of the clock is enough to notice that something has become old.
    property double clock: Date.now()
    Timer { interval: 30000; repeat: true; running: card.visible; onTriggered: card.clock = Date.now() }
    readonly property var tips: [
        ["Find a file by what you remember", "find the pdf I downloaded last week"], ["Catch up in one sentence", "what did i miss"], ["Forgot a shortcut?", "how do i take a screenshot"],
        ["See what fills the drive", "show the largest files"], ["It does things by itself", "what do you do by yourself"], ["Look at your reminders", "show my reminders"]]
    property int tip: Math.floor(Date.now() / 86400000)
    readonly property var slides: {
        const l = [], v = link?.laptop?.vitals ?? {}, b = link?.laptop?.battery, up = link?.up ?? false
        const heat = Math.max(v.cpu ?? 0, v.gpu ?? 0), now = clock
        const fresh = last && now / 1000 - last.at < 600
        if (trouble || !up) l.push({ key: "off", pic: "calm", ink: Style.bad, title: trouble ? "That did not work" : "LinkAgent is not running", text: trouble || "Click to start it." })
        if (up && last?.ask && !last.picked) l.push({ key: "ask", pic: "ask", ink: "#ffc56b", title: last.text, text: "Click to answer" })
        else if (up && fresh) l.push({ key: "said", pic: "", title: "", text: "" })
        if (up && heat >= 85) l.push({ key: "hot", pic: "hot", ink: "#ff7a6b", level: Math.min(1, (heat - 80) / 20), title: heat + " °C inside", text: v.top ? v.top + " works hardest" : "It works hard right now.", deed: "Cool down", run: "save power" })
        if (up && b != null && b <= 20 && !link.laptop.charging) l.push({ key: "low", pic: "battery", ink: "#ff7a6b", level: b / 100, title: "Battery at " + b + "%", text: "Plug it in soon, or make it last longer.", deed: "Save power", run: "save power" })
        if (up && v.room != null) l.push({ key: "room", pic: "drive", ink: "#ffc56b", level: 0.95, title: "Only " + v.room + " GB free", text: "Large files are the quickest way to more room.", deed: "Show them", say: "show the largest files" })
        const n = link?.next
        if (up && n && n.due * 1000 > now) {
            const d = new Date(n.due * 1000), left = Math.round((n.due * 1000 - now) / 60000)
            l.push({ key: "next", pic: "clock", ink: "#8ee3b0", level: (d.getHours() % 12 * 60 + d.getMinutes()) / 720, title: n.text.charAt(0).toUpperCase() + n.text.slice(1),
                text: Qt.formatTime(d, "hh:mm") + ", in " + (left < 1 ? "a moment" : left < 60 ? left + " min" : Math.floor(left / 60) + " h " + left % 60 + " min") })
        }
        const m = link?.missed
        if (up && m?.n) l.push({ key: "missed", pic: "bell", ink: "#ffc56b", title: m.n === 1 ? "1 new chat on your phone" : m.n + " new chats on your phone", text: m.apps.join(", "), deed: "Catch up", say: "what did i miss" })
        const t = tips[tip % tips.length]
        if (up) l.push({ key: "tip", pic: "bulb", ink: "#f2d27e", title: t[0], text: "“" + t[1] + "”", deed: "Try it", say: t[1], other: true })
        return l
    }
    property string at: ""
    readonly property int place: Math.max(0, slides.findIndex(s => s.key === at))
    readonly property var slide: slides[place] ?? ({ key: "", pic: "calm", title: "", text: "" })
    // Something more important has come: then that is shown.
    readonly property string first: slides[0]?.key ?? ""
    onFirstChanged: at = first
    function go(n) { if (slides.length > 1) at = slides[(place + n + slides.length) % slides.length].key }
    function deed(s) { if (s.say) { link.say(s.say); opened() } else if (s.run) link.run(s.run, (ok, text) => { if (!ok && text) trouble = text }) }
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

    // The apps and the buttons have clicks of their own.
    Item { anchors { top: parent.top; left: parent.left; right: parent.right; bottom: shelf.top } TapHandler { onTapped: card.opened() } }
    // What runs has the place at the top.
    Column {
        id: work
        anchors { top: head.bottom; left: parent.left; right: parent.right; topMargin: visible ? 12 : 0; leftMargin: 20; rightMargin: 20 }
        height: visible ? implicitHeight : 0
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

    Item {
        id: body
        anchors { top: work.bottom; bottom: shelf.top; left: parent.left; right: parent.right; topMargin: 8; bottomMargin: 4; leftMargin: 20; rightMargin: 20 }
        clip: true
        readonly property bool picture: card.slide.pic !== "" && height >= 70
        Scene {
            id: scene
            x: -6
            width: Math.min(132, parent.height * 1.15)
            height: parent.height
            visible: body.picture
            pic: card.slide.pic || "calm"
            level: card.slide.level ?? 0
            color: card.slide.ink ?? Style.accent
            lively: over.hovered
            Behavior on color { ColorAnimation { duration: 500 } }
        }
        Column {
            id: words
            anchors { left: body.picture ? scene.right : parent.left; leftMargin: body.picture ? 12 : 0; right: parent.right; verticalCenter: parent.verticalCenter }
            spacing: 5
            visible: card.slide.key !== "said"
            Say { width: parent.width; text: card.slide.title; font { pixelSize: 16; weight: Font.DemiBold } lineHeight: 1.15; maximumLineCount: 2; elide: Text.ElideRight }
            Say { width: parent.width; visible: text !== ""; text: card.slide.text; color: card.slide.key === "ask" ? Style.accent : Style.soft; font.pixelSize: 13; lineHeight: 1.2; maximumLineCount: body.height > 110 ? 2 : 1; elide: Text.ElideRight }
            Row {
                spacing: 8
                topPadding: 5
                visible: (card.slide.deed ?? "") !== "" && body.height > 96
                Press { implicitHeight: 32; radius: 16; pad: 14; textSize: 13; strong: true; label: card.slide.deed ?? ""; onPressed: card.deed(card.slide) }
                Press { implicitHeight: 32; radius: 16; pad: 12; textSize: 13; visible: card.slide.other === true; label: "Another"; onPressed: card.tip++ }
            }
        }
        // What was said last.
        Column {
            anchors { left: parent.left; right: parent.right; top: parent.top; topMargin: 6 }
            spacing: 8
            visible: card.slide.key === "said"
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
                text: card.last?.text || "Here you go."
                color: card.last?.state === "failed" ? Style.bad : Style.text
                font.pixelSize: 15
                lineHeight: 1.25
                maximumLineCount: Math.max(1, Math.floor((body.height - y - 26) / 20))
                elide: Text.ElideRight
            }
        }
        WheelHandler { property double was: 0; onWheel: e => { if (Date.now() - was > 260 && e.angleDelta.y) { was = Date.now(); card.go(e.angleDelta.y < 0 ? 1 : -1) } } }
        DragHandler { target: null; yAxis.enabled: false; onActiveChanged: if (!active && Math.abs(activeTranslation.x) > 30) card.go(activeTranslation.x < 0 ? 1 : -1) }
    }
    // Which slide it is.
    Row {
        anchors { right: parent.right; rightMargin: 18; bottom: shelf.top; bottomMargin: 7 }
        spacing: 2
        visible: card.slides.length > 1
        Repeater {
            model: card.slides.length
            Item {
                id: pip
                required property int index
                width: mark.width + 6; height: 18
                Rectangle { id: mark; anchors.centerIn: parent; height: 6; width: pip.index === card.place ? 18 : 6; radius: 3; color: pip.index === card.place ? Style.accent : Style.line; Behavior on width { NumberAnimation { duration: 220; easing.type: Easing.OutCubic } } }
                TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: card.at = card.slides[pip.index].key }
            }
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
