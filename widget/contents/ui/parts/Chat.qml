import QtQuick
import QtQuick.Dialogs
import "."

// The whole widget: who is there, the conversation, and where to write.
Rectangle {
    id: chat
    property Link link
    // "chat", "controls" or "apps"
    property string view: "chat"
    readonly property bool talks: view === "chat"
    property string trouble: ""
    signal startWanted()
    // Opened over the small card: it has a way back, and stays while a file is being picked or something is half written.
    property bool popup: false
    readonly property bool held: files.visible || input.text !== ""
    readonly property bool picking: files.visible
    signal closed()
    radius: 32
    color: popup ? "transparent" : Style.glass
    border { width: popup ? 0 : 1; color: Style.edge }
    clip: true

    readonly property var phone: link.main
    readonly property string status: !link.up ? "LinkAgent is not running"
        : !phone ? "No phone paired yet"
        : phone.here ? "Here on Wi-Fi" + (phone.battery != null ? ", battery " + phone.battery + "%" : "")
        : link.away ? "Away, reached over the internet" : "Not connected"

    function send(text) {
        text = text.trim()
        if (!text) return
        view = "chat"
        trouble = ""
        const kept = input.text
        input.text = ""
        list.stick = true
        link.say(text, why => { if (!input.text) input.text = kept || text; trouble = "That did not reach LinkAgent. Try again in a moment." })
    }
    function focusInput() { input.forceActiveFocus() }

    // Who is there.
    Item {
        id: head
        width: parent.width
        height: top.height + (chat.popup ? tabs.height + 14 : 0)
        Item {
        id: top
        width: parent.width
        height: chat.popup ? 70 : 78
        Icon { id: device; x: 22; anchors.verticalCenter: parent.verticalCenter; width: 40; height: 40; box: 40; stroke: 2; path: "M7 2h12a5 5 0 0 1 5 5v26a5 5 0 0 1-5 5H7a5 5 0 0 1-5-5V7a5 5 0 0 1 5-5ZM10.500 32.500h5" }
        Column {
            anchors { left: device.right; right: tools.left; rightMargin: 8; verticalCenter: parent.verticalCenter }
            Say { width: parent.width; text: chat.phone?.name ?? "LinkAgent"; font { pixelSize: 17; weight: Font.DemiBold } wrapMode: Text.NoWrap; elide: Text.ElideRight }
            Row {
                width: parent.width
                spacing: 8
                Rectangle { width: 8; height: 8; radius: 4; anchors.verticalCenter: parent.verticalCenter; color: chat.link.dot }
                Say { width: parent.width - 16; text: chat.status; color: Style.soft; font.pixelSize: 14; wrapMode: Text.NoWrap; elide: Text.ElideRight }
            }
        }
        Row {
            id: tools
            anchors { right: parent.right; rightMargin: 14; verticalCenter: parent.verticalCenter }
            Press { plain: true; radius: 22; visible: !!chat.phone && !chat.popup; hint: "Find my phone"; icon: "M5 15.500V10a6 6 0 0 1 12 0v5.500l1.500 1.500h-15ZM9 19.500h4"; onPressed: chat.send("Find my phone") }
            Press { plain: true; radius: 22; visible: !!chat.phone; hint: "Send a file to the phone"; icon: "m18 10.500-7.300 7.300a4.400 4.400 0 0 1-6.200-6.200L12 4.100a3 3 0 0 1 4.200 4.200L8.900 15.600a1.500 1.500 0 0 1-2.100-2.100l6.600-6.600"; onPressed: files.open() }
            Press { plain: chat.view !== "apps"; radius: 22; visible: !!chat.phone && !chat.popup; hint: chat.view === "apps" ? "Back to the conversation" : "Phone apps"; icon: "M4 4h5v5H4ZM13 4h5v5h-5ZM4 13h5v5H4ZM13 13h5v5h-5Z"; onPressed: chat.view = chat.view === "apps" ? "chat" : "apps" }
            Press { plain: chat.view !== "controls"; radius: 22; visible: !chat.popup; hint: chat.view === "controls" ? "Back to the conversation" : "Volume, brightness and temperatures"; icon: "M3 7h8M15 7h4M3 15h3M10 15h9M13 5a2 2 0 1 0 .010 0M8 13a2 2 0 1 0 .010 0"; onPressed: chat.view = chat.view === "controls" ? "chat" : "controls" }
            Press { plain: true; radius: 22; visible: chat.popup; hint: "Close"; icon: "M9.500 4v5.500H4M12.500 18v-5.500H18M9.500 9.500 3.500 3.500M12.500 12.500l6 6"; onPressed: chat.closed() }
        }
        }
        // Opened from the taskbar or by its key, it has its pages side by side, each with its name.
        Rectangle {
            id: tabs
            visible: chat.popup
            anchors { top: top.bottom; left: parent.left; right: parent.right; leftMargin: 16; rightMargin: 16 }
            height: 44
            radius: 22
            color: Style.field
            readonly property var pages: chat.phone ? [["chat", "Chat"], ["apps", "Phone apps"], ["controls", "Controls"]] : [["chat", "Chat"], ["controls", "Controls"]]
            readonly property real each: (width - 8) / pages.length
            Rectangle {
                x: 4 + tabs.each * Math.max(0, tabs.pages.findIndex(t => t[0] === chat.view))
                y: 4; width: tabs.each; height: parent.height - 8; radius: height / 2
                color: Style.accent
                Behavior on x { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
            }
            Row {
                x: 4; height: parent.height
                Repeater {
                    model: tabs.pages
                    Item {
                        id: tab
                        required property var modelData
                        readonly property bool on: chat.view === modelData[0]
                        function go() { chat.view = modelData[0]; if (chat.talks) chat.focusInput() }
                        width: tabs.each; height: tabs.height
                        activeFocusOnTab: true
                        Accessible.role: Accessible.PageTab
                        Accessible.name: modelData[1]
                        Accessible.onPressAction: go()
                        Keys.onReturnPressed: go()
                        Keys.onSpacePressed: go()
                        Rectangle { anchors { fill: parent; margins: 4 } radius: height / 2; color: "transparent"; border { width: tab.activeFocus && !tab.on ? 2 : 0; color: Style.accent } }
                        Say { anchors.centerIn: parent; text: tab.modelData[1]; color: tab.on ? Style.ink : over.hovered ? Style.text : Style.soft; font { pixelSize: 14; weight: Font.DemiBold } wrapMode: Text.NoWrap }
                        HoverHandler { id: over; cursorShape: Qt.PointingHandCursor }
                        TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: tab.go() }
                    }
                }
            }
        }
        Rectangle { anchors { bottom: parent.bottom; left: parent.left; right: parent.right } height: 1; visible: !chat.popup; color: Style.hair }
    }

    // What runs right now, unless the conversation just showed it.
    Item {
        id: strip
        anchors { top: head.bottom; left: parent.left; right: parent.right }
        readonly property var job: chat.link.running[0] ?? null
        readonly property bool wanted: job !== null && chat.talks && !list.shown.includes(job.id)
        height: wanted ? 74 : 0
        visible: height > 0
        clip: true
        Behavior on height { NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
        Say {
            x: 22; y: 12
            width: parent.width - 44 - stripPct.width - 12
            text: (strip.job?.name ?? "") + (chat.link.running.length > 1 ? " and " + (chat.link.running.length - 1) + " more" : "")
            font { pixelSize: 14; weight: Font.DemiBold }
            wrapMode: Text.NoWrap; elide: Text.ElideMiddle
        }
        Percent { id: stripPct; anchors { right: parent.right; rightMargin: 22 } y: 12; visible: strip.job?.percent != null; value: strip.job?.percent ?? 0; cell: 2.8 }
        Dots { x: 22; y: 42; width: parent.width - 44; visible: strip.job?.percent != null; value: strip.job?.percent ?? 0; off: strip.job?.phase === "paused" }
        TapHandler { onTapped: chat.send("What's downloading?") }
        HoverHandler { cursorShape: Qt.PointingHandCursor }
    }

    ListView {
        id: list
        property bool stick: true
        // The downloads that the last lines show.
        property var shown: []
        function look() {
            const l = []
            for (let i = Math.max(0, count - 3); i < count; i++) {
                const c = JSON.parse(chat.link.lines.get(i).json).card
                if (c?.t === "jobs") l.push(...c.ids)
            }
            shown = l
        }
        visible: chat.talks
        // As tall as what it holds, so that a short conversation sits right above where one writes.
        anchors { bottom: chips.top; left: parent.left; right: parent.right; leftMargin: 22; rightMargin: 22 }
        height: Math.min(contentHeight, chips.y - strip.y - strip.height - 2)
        clip: true
        spacing: 18
        header: Item { height: 16; width: 1 }
        footer: Item { height: 14; width: 1 }
        boundsBehavior: Flickable.StopAtBounds
        cacheBuffer: 1500
        model: chat.link.lines
        delegate: Bubble { width: list.width; link: chat.link }
        onContentHeightChanged: if (stick) Qt.callLater(positionViewAtEnd)
        onHeightChanged: if (stick) Qt.callLater(positionViewAtEnd)
        onMovementEnded: stick = atYEnd
        WheelHandler { onWheel: e => { list.contentY = Math.max(list.originY, Math.min(list.contentY - e.angleDelta.y * 0.6, list.originY + list.contentHeight - list.height)); list.stick = list.atYEnd } }
        Connections { target: chat.link; function onGrown() { list.look(); if (list.stick) Qt.callLater(list.positionViewAtEnd) } }
    }

    // An empty conversation says what it is for.
    Column {
        visible: chat.talks && list.count === 0
        anchors { left: parent.left; right: parent.right; margins: 22; bottom: chips.top; bottomMargin: 20 }
        spacing: 14
        Digits { text: Qt.formatTime(new Date(), "hh:mm"); cell: 7; color: Style.accent; visible: chat.link.up }
        Say { width: parent.width; text: chat.link.up ? "Write what you want done, the way you would say it." : "LinkAgent is not running, so nobody is listening here."; font { pixelSize: 20; weight: Font.DemiBold } }
        Say { width: parent.width; visible: chat.link.up; color: Style.dim; text: "It works from your phone too, and both show the same conversation. Drop a file here to send it to the phone." }
        Press { visible: !chat.link.up; strong: true; label: "Start LinkAgent"; onPressed: chat.startWanted() }
    }

    Controls { visible: chat.view === "controls"; anchors { top: head.bottom; bottom: foot.top; left: parent.left; right: parent.right } link: chat.link; onAsked: chat.view = "chat" }
    Loader { active: chat.view === "apps"; anchors { top: head.bottom; bottom: foot.top; left: parent.left; right: parent.right } sourceComponent: AppsPage { link: chat.link; inside: true; onClosed: chat.view = "chat" } }

    ListView {
        id: chips
        visible: chat.talks && chat.link.up
        anchors { left: parent.left; right: parent.right; leftMargin: 16; rightMargin: 16; bottom: foot.top; bottomMargin: 10 }
        height: visible ? 44 : 0
        orientation: ListView.Horizontal
        spacing: 8
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        // What is useful right now comes first.
        model: {
            const l = []
            if (chat.link.running.length) l.push("What's downloading?", chat.link.after ? "Keep it on" : "Shut down when it's done")
            if (chat.phone) l.push("Find my phone")
            if (!chat.link.running.length) l.push("Show my screen")
            if (chat.link.works.length) l.unshift("What is Claude doing?")
            l.push("How hot is it?", "What did I miss?", "What can you do?")
            return l
        }
        delegate: Press { required property string modelData; outlined: true; radius: 22; textSize: 14; label: modelData; onPressed: chat.send(modelData) }
    }

    // More of them lie to the right.
    Rectangle {
        visible: chips.visible && !chips.atXEnd
        anchors { right: chips.right; top: chips.top; bottom: chips.bottom }
        width: 40
        gradient: Gradient { orientation: Gradient.Horizontal; GradientStop { position: 0; color: Qt.alpha(Style.deep, 0) } GradientStop { position: 1; color: Style.deep } }
    }

    Column {
        id: foot
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 16 }
        spacing: 8
        Say { visible: chat.trouble !== ""; x: 6; width: parent.width - 12; text: chat.trouble; color: Style.bad; font.pixelSize: 13 }
        Rectangle {
            width: parent.width
            height: 54
            radius: 27
            color: Style.field
            border { width: input.activeFocus ? 1 : 0; color: Style.line }
            Say { x: 20; anchors.verticalCenter: parent.verticalCenter; width: parent.width - 80; visible: !input.text; text: "Message, or drop a file here"; color: Style.dim; elide: Text.ElideRight; wrapMode: Text.NoWrap }
            TextInput {
                id: input
                anchors { left: parent.left; leftMargin: 20; right: go.left; rightMargin: 8; verticalCenter: parent.verticalCenter }
                color: Style.text
                selectionColor: Style.accent
                selectedTextColor: Style.ink
                selectByMouse: true
                clip: true
                maximumLength: 1000
                font { family: Style.font; pixelSize: 16 }
                Accessible.name: "Message"
                onAccepted: chat.send(text)
                Keys.onEscapePressed: { if (text || !chat.popup) { text = ""; focus = false } else chat.closed() }
                // The last thing said, to change and send again.
                Keys.onUpPressed: { for (let i = list.count - 1; i >= 0 && !text; i--) { const l = JSON.parse(chat.link.lines.get(i).json); if (l.me) text = l.text } }
            }
            TapHandler { onTapped: input.forceActiveFocus() }
            Press { id: go; anchors { right: parent.right; rightMargin: 5; verticalCenter: parent.verticalCenter } hint: "Send"; strong: true; radius: 22; icon: "M11 18V4M5 10l6-6 6 6"; onPressed: chat.send(input.text) }
        }
    }

    DropArea {
        id: drop
        anchors.fill: parent
        keys: ["text/uri-list"]
        onDropped: e => { for (const u of e.urls) if (String(u).startsWith("file://")) chat.link.sendFile(u); chat.view = "chat"; e.accept(Qt.CopyAction) }
        Rectangle {
            anchors.fill: parent
            radius: chat.radius
            visible: drop.containsDrag
            color: "#f0191d33"
            border { width: 2; color: Style.accent }
            Say { anchors.centerIn: parent; text: "Drop to send it to " + (chat.phone?.name ?? "the phone"); font { pixelSize: 18; weight: Font.DemiBold } }
        }
    }
    FileDialog { id: files; title: "Send to the phone"; fileMode: FileDialog.OpenFiles; onAccepted: { for (const u of selectedFiles) chat.link.sendFile(u) } }
}
