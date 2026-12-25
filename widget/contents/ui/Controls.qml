import QtQuick
import "."

// Music, volume, brightness and a few buttons.
Flickable {
    id: page
    property var link
    readonly property var l: link.laptop
    contentHeight: col.implicitHeight + 40
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    onVisibleChanged: if (visible && link.up) link.loadApps()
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
        Rectangle {
            width: parent.width
            height: 92
            radius: 22
            color: Style.card
            visible: !!page.l.song
            Column {
                anchors { left: parent.left; leftMargin: 18; right: keys.left; rightMargin: 12; verticalCenter: parent.verticalCenter }
                Say { width: parent.width; text: page.l.song ?? ""; font.weight: Font.DemiBold; maximumLineCount: 2; elide: Text.ElideRight; lineHeight: 1.15 }
                Say { text: page.l.playing ? "Playing on the laptop" : "Paused"; color: Style.dim; font.pixelSize: 13 }
            }
            Row {
                id: keys
                anchors { right: parent.right; rightMargin: 16; verticalCenter: parent.verticalCenter }
                spacing: 6
                Press { hint: "Previous"; icon: "M16 5v12L7 11ZM6 5v12"; radius: 22; onPressed: page.link.run("previous song") }
                Press { hint: page.l.playing ? "Pause" : "Play"; icon: page.l.playing ? "M8 5v12M14 5v12" : "M7 4.500v13l10-6.500Z"; radius: 22; strong: true; onPressed: page.link.run(page.l.playing ? "pause" : "play") }
                Press { hint: "Next"; icon: "M6 5v12l9-6ZM16 5v12"; radius: 22; onPressed: page.link.run("next song") }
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
        Slider {
            id: vol
            width: parent.width
            name: "Volume"
            sub: page.l.muted ? "muted" : ""
            dim: page.l.muted === true
            known: page.l.volume != null
            icon: "M3 8.500v5h3.500L11 17.500v-13L6.500 8.500ZM14 8a4.500 4.500 0 0 1 0 6M16.500 5.500a8 8 0 0 1 0 11"
            onWanted: (v, last) => page.link.run("volume " + v)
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
                    { name: "Lock", chat: "lock", icon: "M5 10h12v9H5ZM7.500 10V7a3.500 3.500 0 0 1 7 0v3" },
                    { name: "Sleep", chat: "sleep", icon: "M18.500 13A8 8 0 0 1 9 3.500a8 8 0 1 0 9.500 9.500Z" }
                ]
                Rectangle {
                    id: tile
                    required property var modelData
                    readonly property bool unmute: modelData.name === "Mute" && page.l.muted === true
                    width: (tiles.width - 20) / 3
                    height: 78
                    radius: 18
                    color: over.hovered ? Style.button : Style.field
                    activeFocusOnTab: true
                    border { width: activeFocus ? 2 : 0; color: Style.accent }
                    Accessible.role: Accessible.Button
                    Accessible.name: title.text
                    function go() { if (modelData.chat) page.link.say(modelData.chat); else page.link.run(unmute ? "unmute" : modelData.say) }
                    Keys.onReturnPressed: go()
                    Keys.onSpacePressed: go()
                    Column {
                        anchors.centerIn: parent
                        spacing: 8
                        Icon { path: tile.modelData.icon; color: Style.accent; anchors.horizontalCenter: parent.horizontalCenter }
                        Say { id: title; text: tile.unmute ? "Unmute" : tile.modelData.name; font { pixelSize: 14; weight: Font.DemiBold } wrapMode: Text.NoWrap }
                    }
                    HoverHandler { id: over; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: { tile.go(); if (tile.modelData.chat) page.asked() } }
                }
            }
        }
        // The phone's own apps, each in a window of its own.
        Column {
            width: parent.width
            spacing: 14
            visible: page.link.apps.length > 0
            Say { text: "Phone apps"; font { pixelSize: 15; weight: Font.DemiBold } }
            Grid {
                id: apps
                width: parent.width
                columns: Math.max(3, Math.floor(width / 92))
                rowSpacing: 14
                Repeater {
                    model: page.visible ? page.link.apps : []
                    Item {
                        id: app
                        required property var modelData
                        width: apps.width / apps.columns
                        height: 78
                        activeFocusOnTab: true
                        Accessible.role: Accessible.Button
                        Accessible.name: modelData.name
                        Keys.onReturnPressed: page.link.openApp(modelData.package)
                        Rectangle { anchors { fill: parent; margins: 1 } radius: 16; color: on.hovered ? Style.field : "transparent"; border { width: app.activeFocus ? 2 : 0; color: Style.accent } }
                        Column {
                            anchors.centerIn: parent
                            spacing: 6
                            Image { anchors.horizontalCenter: parent.horizontalCenter; width: 42; height: 42; sourceSize: Qt.size(84, 84); asynchronous: true; source: app.modelData.icon ? "file://" + app.modelData.icon : "" }
                            Say { width: app.width - 10; horizontalAlignment: Text.AlignHCenter; text: app.modelData.name; font.pixelSize: 12; color: Style.soft; wrapMode: Text.NoWrap; elide: Text.ElideRight }
                        }
                        HoverHandler { id: on; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: page.link.openApp(app.modelData.package) }
                    }
                }
            }
        }
    }
    // Something was said, whose answer is in the conversation.
    signal asked()
}
