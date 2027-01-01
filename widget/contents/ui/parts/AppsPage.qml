import QtQuick
import "."

// All apps of the phone, with a search that forgives typing mistakes.
Rectangle {
    id: page
    property Link link
    // Opened over the small card.
    property bool popup: false
    // A page of the conversation, which has a head of its own.
    property bool inside: false
    readonly property bool held: false
    signal closed()
    signal startWanted()
    radius: 32
    color: popup || inside ? "transparent" : Style.glass
    border { width: popup || inside ? 0 : 1; color: Style.edge }
    clip: true
    Component.onCompleted: link.wantsApps = true
    function focusInput() { input.forceActiveFocus() }

    readonly property string asked: input.text.trim().toLowerCase()
    readonly property var used: link.apps.filter(a => a.used > 0).slice(0, 10)
    readonly property var found: {
        if (!asked) return link.apps.slice().sort((a, b) => a.name.localeCompare(b.name))
        const l = []
        for (const a of link.apps) { const w = page.worth(a.name.toLowerCase(), asked); if (w) l.push([w, a]) }
        return l.sort((a, b) => b[0] - a[0]).map(x => x[1])
    }
    function worth(name, q) {
        if (name.startsWith(q)) return 5
        if (name.split(/[^a-z0-9]+/).some(w => w.startsWith(q))) return 4
        if (name.includes(q)) return 3
        // The same letters in the same order, with some left out, or one that is wrong.
        const plain = name.replace(/[^a-z0-9]/g, ""), short = q.replace(/[^a-z0-9]/g, "")
        const fits = s => { let i = 0; for (const c of plain) if (c === s[i]) i++; return i === s.length }
        if (short.length < 3) return 0
        if (plain[0] === short[0] && fits(short)) return 2
        for (let i = 1; i < short.length; i++) if (plain[0] === short[0] && fits(short.slice(0, i) + short.slice(i + 1))) return 1
        return 0
    }

    Item {
        id: head
        width: parent.width
        height: page.inside ? 62 : 70
        Say { anchors { left: parent.left; leftMargin: 24; verticalCenter: parent.verticalCenter } text: page.inside ? "Opens here on the laptop" : "Phone apps"; font { pixelSize: 18; weight: Font.DemiBold } wrapMode: Text.NoWrap }
        Press { anchors { right: parent.right; rightMargin: page.popup ? 62 : 14; verticalCenter: parent.verticalCenter } plain: true; radius: 22; hint: "Mouse and keyboard on the phone"; icon: "M11 3a5 5 0 0 1 5 5v6a5 5 0 0 1-10 0V8a5 5 0 0 1 5-5ZM11 7v3"; onPressed: page.link.openApp("linkagent.control") }
        Press { anchors { right: parent.right; rightMargin: page.popup ? 110 : 62; verticalCenter: parent.verticalCenter } plain: true; radius: 22; hint: "Whole phone screen"; icon: "M7 2.500h8A1.500 1.500 0 0 1 16.500 4v14a1.500 1.500 0 0 1-1.500 1.500H7A1.500 1.500 0 0 1 5.500 18V4A1.500 1.500 0 0 1 7 2.500ZM10 17h2"; onPressed: page.link.openApp("linkagent.screen") }
        Press { visible: page.popup; anchors { right: parent.right; rightMargin: 14; verticalCenter: parent.verticalCenter } plain: true; radius: 22; hint: "Make it small again"; icon: "M9.500 4v5.500H4M12.500 18v-5.500H18M9.500 9.500 3.500 3.500M12.500 12.500l6 6"; onPressed: page.closed() }
    }
    Rectangle {
        id: search
        anchors { top: head.bottom; left: parent.left; right: parent.right; margins: 16; topMargin: 0 }
        height: 48
        radius: 24
        color: Style.field
        border { width: input.activeFocus ? 1 : 0; color: Style.line }
        Icon { x: 16; anchors.verticalCenter: parent.verticalCenter; width: 20; height: 20; color: Style.dim; path: "M9.500 3.500a6 6 0 1 0 .010 0M14 14l5 5" }
        Say { x: 46; anchors.verticalCenter: parent.verticalCenter; visible: !input.text; text: "Search " + page.link.apps.length + " apps"; color: Style.dim; font.pixelSize: 15; wrapMode: Text.NoWrap }
        TextInput {
            id: input
            anchors { left: parent.left; leftMargin: 46; right: parent.right; rightMargin: 18; verticalCenter: parent.verticalCenter }
            color: Style.text
            selectionColor: Style.accent
            selectedTextColor: Style.ink
            selectByMouse: true
            clip: true
            maximumLength: 60
            font { family: Style.font; pixelSize: 15 }
            Accessible.name: "Search the phone's apps"
            onAccepted: if (page.asked && page.found.length) page.link.openApp(page.found[0].package)
            Keys.onEscapePressed: { if (text) text = ""; else page.closed() }
        }
        TapHandler { onTapped: input.forceActiveFocus() }
    }
    GridView {
        id: grid
        anchors { top: search.bottom; bottom: parent.bottom; left: parent.left; right: parent.right; topMargin: 8; leftMargin: 14; rightMargin: 14; bottomMargin: 6 }
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        cellWidth: width / Math.max(3, Math.floor(width / 86))
        cellHeight: 88
        cacheBuffer: 400
        model: page.found
        header: Column {
            width: grid.width
            visible: !page.asked && page.used.length > 0
            height: visible ? implicitHeight : 0
            Say { x: 10; height: 34; verticalAlignment: Text.AlignVCenter; text: "Most used"; color: Style.dim; font { pixelSize: 13; weight: Font.DemiBold } wrapMode: Text.NoWrap }
            AppGrid { width: parent.width; columns: Math.round(grid.width / grid.cellWidth); high: 88; size: 48; link: page.link; list: page.used }
            Say { x: 10; height: 34; verticalAlignment: Text.AlignVCenter; text: "All apps"; color: Style.dim; font { pixelSize: 13; weight: Font.DemiBold } wrapMode: Text.NoWrap }
        }
        footer: Item { width: 1; height: 14 }
        delegate: AppIcon {
            required property var modelData
            width: grid.cellWidth
            height: grid.cellHeight
            size: 48
            name: modelData.name
            picture: modelData.icon ?? ""
            busy: page.link.busyWith(modelData.package)
            onPressed: page.link.openApp(modelData.package)
        }
        WheelHandler { onWheel: e => grid.contentY = Math.max(grid.originY, Math.min(grid.contentY - e.angleDelta.y * 0.6, grid.originY + Math.max(0, grid.contentHeight - grid.height))) }
    }
    Column {
        anchors { left: parent.left; right: parent.right; margins: 30; top: search.bottom; topMargin: 40 }
        spacing: 14
        visible: page.found.length === 0
        Say { width: parent.width; horizontalAlignment: Text.AlignHCenter; color: Style.dim; text: !page.link.up ? "LinkAgent is not running." : page.asked ? "No app is called that." : "Your phone's apps show here after LinkAgent was open on the phone, on the same Wi-Fi." }
        Press { visible: !page.link.up; anchors.horizontalCenter: parent.horizontalCenter; strong: true; label: "Start LinkAgent"; onPressed: page.startWanted() }
    }
}
