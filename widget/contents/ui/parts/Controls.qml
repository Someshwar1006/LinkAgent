import QtQuick
import "."

// Music, volume, brightness and a few buttons.
Flickable {
    id: page
    property var link
    readonly property var l: link.laptop
    readonly property var players: l.players ?? []
    readonly property var loud: players.filter(p => p.volume != null)
    contentHeight: col.implicitHeight + 40
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    onVisibleChanged: if (visible) link.wantsApps = true
    property bool every: false
    onLChanged: {
        if (!vol.held) vol.value = l.volume ?? 0
        if (!bright.held) bright.value = l.brightness ?? 0
    }
    Column {
        id: col
        x: 22
        y: 20
        width: page.width - 44
        spacing: 26
        // Every program that plays or could go on, the one that plays first.
        Column {
            width: parent.width
            spacing: 8
            visible: page.players.length > 0
            Repeater {
                model: page.players.length
                Playing { required property int index; width: parent.width; p: page.players[index] ?? ({}); big: index === 0; onWanted: what => page.link.run(what) }
            }
        }
        Rectangle {
            width: parent.width
            height: 64
            radius: 22
            color: Style.card
            visible: page.link.sound !== null
            Icon { id: ears; x: 18; anchors.verticalCenter: parent.verticalCenter; color: Style.accent; path: "M4 13v-2a7 7 0 0 1 14 0v2M4 13h2.500v5H5a1 1 0 0 1-1-1ZM18 13h-2.500v5H17a1 1 0 0 0 1-1Z" }
            Say {
                anchors { left: ears.right; leftMargin: 12; right: hush.left; rightMargin: 12; verticalCenter: parent.verticalCenter }
                text: page.link.sound?.out ? "This laptop plays on " + page.link.sound.phone : "Sound from " + (page.link.sound?.phone ?? "")
                font { pixelSize: 15; weight: Font.DemiBold }
                maximumLineCount: 2; elide: Text.ElideRight; lineHeight: 1.1
            }
            Press { id: hush; anchors { right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter } radius: 20; textSize: 14; label: "Stop"; onPressed: page.link.run("stop listening") }
        }
        Column {
            width: parent.width
            spacing: 12
            visible: page.link.photos.length > 0
            Say { text: "Newest photos"; font { pixelSize: 15; weight: Font.DemiBold } }
            ListView {
                width: parent.width
                height: 96
                orientation: ListView.Horizontal
                spacing: 10
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: page.link.photos
                delegate: Photo {}
            }
        }
        Column {
            width: parent.width
            spacing: 10
            Slider {
                id: vol
                width: parent.width
                name: "Volume"
                sub: page.l.muted ? "muted" : page.loud.length ? "of everything" : ""
                dim: page.l.muted === true
                known: page.l.volume != null
                icon: "M3 8.500v5h3.500L11 17.500v-13L6.500 8.500ZM14 8a4.500 4.500 0 0 1 0 6M16.500 5.500a8 8 0 0 1 0 11"
                onWanted: (v, last) => page.link.run("volume " + v)
            }
            // And of each program by itself.
            Repeater {
                model: page.loud.length
                Level { required property int index; width: parent.width; p: page.loud[index] ?? ({}); onWanted: what => page.link.run(what) }
            }
        }
        Slider {
            id: bright
            width: parent.width
            name: "Brightness"
            known: page.l.brightness != null
            icon: "M11 7.500a3.500 3.500 0 1 0 .01 0M11 2v2M11 18v2M2 11h2M18 11h2M4.600 4.600 6 6M16 16l1.400 1.400M4.600 17.400 6 16M16 6l1.400-1.400"
            onWanted: (v, last) => { if (last) page.link.run("brightness " + Math.max(5, v)) }
        }
        Column {
            width: parent.width
            spacing: 12
            visible: (page.l.routines ?? []).length > 0
            Say { text: "Routines"; font { pixelSize: 15; weight: Font.DemiBold } }
            Flow {
                width: parent.width
                spacing: 8
                Repeater {
                    model: page.l.routines ?? []
                    Press { required property string modelData; radius: 22; textSize: 14; label: modelData; onPressed: { page.link.say(modelData); page.asked() } }
                }
            }
        }
        Grid {
            id: tiles
            width: parent.width
            columns: 3
            spacing: 10
            Repeater {
                model: [
                    { name: "Mute", say: "mute", icon: "M3 8.500v5h3.500L11 17.500v-13L6.500 8.500ZM15 9l4 4M19 9l-4 4" },
                    { name: "See screen", chat: "show my screen", icon: "M3 4h16v10H3ZM8 18h6M11 14v4" },
                    { name: "Games", chat: "list games", icon: "M7 6h8a5 5 0 0 1 5 6l-.500 2a2.500 2.500 0 0 1-4.500 1l-1.500-2h-5L7 15a2.500 2.500 0 0 1-4.500-1L2 12a5 5 0 0 1 5-6ZM7 8.500v3M5.500 10h3M15 10h.010" },
                    { name: "Battery", chat: "battery", icon: "M3 7h14v8H3ZM19.500 10v2M6 10v2" },
                    { name: "Hotspot", chat: "hotspot on", icon: "M11 13.500v.010M8.170 16.300a4 4 0 1 1 5.660 0M5.340 19.100a8 8 0 1 1 11.320 0" },
                    { name: "Downloads", chat: "downloads", icon: "M11 3v10M7 9.500l4 4 4-4M4 16v2.500h14V16" },
                    { name: "Ring phone", chat: "find my phone", icon: "M7 3h8v16H7ZM10 16.500h2M3.500 8v6M18.500 8v6" },
                    { name: "Lock", chat: "lock", icon: "M5 10h12v9H5ZM7.500 10V7a3.500 3.500 0 0 1 7 0v3" },
                    { name: "Sleep", chat: "sleep", icon: "M18.500 13A8 8 0 0 1 9 3.500a8 8 0 1 0 9.500 9.500Z" }
                ]
                Rectangle {
                    id: tile
                    required property var modelData
                    readonly property bool unmute: modelData.name === "Mute" && page.l.muted === true
                    readonly property bool spot: modelData.name === "Hotspot" && page.link.main?.spot === true
                    width: (tiles.width - 20) / 3
                    height: 78
                    radius: 18
                    color: over.hovered ? Style.button : Style.field
                    activeFocusOnTab: true
                    border { width: activeFocus ? 2 : 0; color: Style.accent }
                    Accessible.role: Accessible.Button
                    Accessible.name: title.text
                    function go() { if (spot) page.link.say("hotspot off"); else if (modelData.chat) page.link.say(modelData.chat); else page.link.run(unmute ? "unmute" : modelData.say) }
                    Keys.onReturnPressed: go()
                    Keys.onSpacePressed: go()
                    Column {
                        anchors.centerIn: parent
                        spacing: 8
                        Icon { path: tile.modelData.icon; color: Style.accent; anchors.horizontalCenter: parent.horizontalCenter }
                        Say { id: title; text: tile.unmute ? "Unmute" : tile.spot ? "Hotspot off" : tile.modelData.name; font { pixelSize: 14; weight: Font.DemiBold } wrapMode: Text.NoWrap }
                    }
                    HoverHandler { id: over; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: { tile.go(); if (tile.modelData.chat) page.asked() } }
                }
            }
        }
        // The phone's own apps, each in a window of its own. First the ones that are used the most.
        Column {
            width: parent.width
            spacing: 8
            visible: page.link.apps.length > 0
            Item {
                width: parent.width
                height: 40
                Say { anchors.verticalCenter: parent.verticalCenter; text: "Phone apps"; font { pixelSize: 15; weight: Font.DemiBold } wrapMode: Text.NoWrap }
                Press { anchors { right: parent.right; rightMargin: -12; verticalCenter: parent.verticalCenter } height: 40; plain: true; textSize: 14; label: page.every ? "Fewer" : "All " + page.link.apps.length; onPressed: page.every = !page.every }
            }
            AppGrid {
                width: parent.width
                columns: Math.max(3, Math.floor(width / 86))
                high: 86
                size: 44
                link: page.link
                list: !page.visible ? [] : page.every ? page.link.apps.slice().sort((a, b) => a.name.localeCompare(b.name)) : page.link.apps.slice(0, columns * 2)
            }
        }
    }
    // Something was said, whose answer is in the conversation.
    signal asked()
}
