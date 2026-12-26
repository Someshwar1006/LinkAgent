import QtQuick
import "."

// One line of the conversation.
Item {
    id: line
    required property string json
    required property int index
    property var link
    readonly property var l: JSON.parse(json)
    readonly property bool working: l.state === "working"
    implicitHeight: (l.me ? mine.implicitHeight : theirs.implicitHeight + 2 * theirs.y)
    function clock(at) {
        const d = new Date(at * 1000), today = new Date().toDateString() === d.toDateString()
        const t = d.toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
        return today ? t : d.toLocaleDateString(Qt.locale(), "d MMM") + ", " + t
    }
    // What was written on this laptop has the laptop's colour, a phone's the colour of its name.
    readonly property color hue: Style.who(l.me && !l.from ? "Laptop" : l.from)
    readonly property bool agent: !l.me && !!l.from
    TextEdit { id: board; visible: false; textFormat: TextEdit.PlainText }
    function copy() { board.text = l.text; board.selectAll(); board.copy(); board.text = ""; copied.restart() }
    HoverHandler { id: over }
    // Shown while the mouse is over a message.
    Rectangle {
        id: copier
        z: 2
        visible: opacity > 0
        opacity: line.l.text && !line.working && (over.hovered || copied.running) ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: 140 } }
        x: line.l.me ? line.width - bubble.width - width - 8 : line.width - width - 8
        y: line.l.me ? 6 : line.agent ? 8 : -6
        width: tag.implicitWidth + 20
        height: 26
        radius: 13
        color: press.containsMouse ? Style.line : Style.button
        Timer { id: copied; interval: 1200 }
        Say { id: tag; anchors.centerIn: parent; text: copied.running ? "Copied" : "Copy"; color: copied.running ? Style.good : Style.soft; font.pixelSize: 12; wrapMode: Text.NoWrap }
        MouseArea { id: press; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: line.copy(); Accessible.role: Accessible.Button; Accessible.name: "Copy this message"; Accessible.onPressAction: line.copy() }
    }
    // New ones slide in, once.
    property real shift: 0
    opacity: 1
    transform: Translate { y: line.shift }
    Component.onCompleted: if (Date.now() / 1000 - l.at < 4) appear.start()
    ParallelAnimation {
        id: appear
        NumberAnimation { target: line; property: "opacity"; from: 0; to: 1; duration: 220 }
        NumberAnimation { target: line; property: "shift"; from: 12; to: 0; duration: 260; easing.type: Easing.OutCubic }
    }

    Column {
        id: mine
        visible: line.l.me
        anchors.right: parent.right
        spacing: 4
        Rectangle {
            id: bubble
            anchors.right: parent.right
            width: Math.min(said.implicitWidth, line.width * 0.78 - 32) + 32
            height: said.height + 20
            radius: 20
            bottomRightRadius: 6
            color: Style.mix(Style.card, line.hue, 0.27)
            Say { id: said; x: 16; y: 13; width: bubble.width - 32; text: line.l.me ? line.l.text : "" }
        }
        Row {
            anchors.right: parent.right
            spacing: 6
            Icon { path: "M1.5 6.5 5 10l6.5-8M8.5 9.5 9 10l6.5-8"; box: 18; height: 18; y: 3; stroke: 1.7; color: line.hue }
            Say {
                text: (line.l.from && line.l.from !== "Laptop" ? "From " + line.l.from + ", " : "Seen ") + line.clock(line.l.at)
                color: Style.dim
                font.pixelSize: 12
                wrapMode: Text.NoWrap
            }
        }
    }

    // Behind a program's message, in its colour.
    Rectangle {
        visible: line.agent
        anchors { fill: theirs; margins: -12 }
        radius: 20
        topLeftRadius: 6
        color: Style.mix(Style.card, line.hue, 0.13)
        border { width: 1; color: Style.mix(Style.card, line.hue, 0.38) }
    }
    Column {
        id: theirs
        visible: !line.l.me
        x: line.agent ? 12 : 0
        y: line.agent ? 12 : 0
        width: line.width - 2 * x
        spacing: 12
        // A program that writes here, such as Claude.
        Row {
            visible: line.agent
            spacing: 8
            Rectangle { width: 10; height: 10; radius: 5; color: line.hue; anchors.verticalCenter: parent.verticalCenter }
            Say { text: line.l.from ?? ""; color: line.hue; font { pixelSize: 14; weight: Font.DemiBold } wrapMode: Text.NoWrap }
            Say { text: line.clock(line.l.at); color: Style.dim; font.pixelSize: 12; wrapMode: Text.NoWrap; anchors.verticalCenter: parent.verticalCenter }
        }
        Row {
            visible: line.working && line.l.card?.t !== "steps"
            spacing: 12
            Item {
                width: 44
                height: 20
                anchors.verticalCenter: parent.verticalCenter
                Repeater {
                    model: 4
                    Item {
                        id: pair
                        required property int index
                        x: index * 12
                        opacity: 0.3
                        Rectangle { x: 1; y: 1; width: 6; height: 6; radius: 3; color: Style.accent }
                        Rectangle { x: 1; y: 13; width: 6; height: 6; radius: 3; color: Style.accent }
                        SequentialAnimation on opacity {
                            running: line.working && line.visible
                            loops: Animation.Infinite
                            PauseAnimation { duration: pair.index * 150 }
                            NumberAnimation { to: 1; duration: 400 }
                            NumberAnimation { to: 0.3; duration: 400 }
                            PauseAnimation { duration: 450 - pair.index * 150 }
                        }
                    }
                }
            }
            Say { text: line.working ? line.l.text : ""; color: Style.soft; wrapMode: Text.NoWrap; anchors.verticalCenter: parent.verticalCenter }
        }
        Item {
            visible: !line.working && line.l.text !== ""
            width: parent.width
            height: Math.max(answer.height, side.visible ? side.height : 0)
            // A single button fits beside the text.
            readonly property var one: (line.l.buttons ?? []).length === 1 ? line.l.buttons[0] : null
            Say {
                id: answer
                width: parent.width - (side.visible ? side.width + 12 : 0)
                anchors { verticalCenter: parent.verticalCenter; verticalCenterOffset: 2 }
                text: line.working ? "" : line.l.text
                color: line.l.state === "failed" ? Style.bad : Style.text
            }
            Press {
                id: side
                visible: parent.one !== null
                anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                outlined: true
                label: parent.one?.label ?? ""
                onPressed: line.link.say(parent.one.say)
            }
        }
        // Questions.
        Rectangle {
            visible: line.l.ask != null
            width: parent.width
            height: options.implicitHeight + 32
            radius: 22
            color: Style.card
            Grid {
                id: options
                readonly property var list: (line.l.ask?.options ?? []).concat(["Not now"])
                x: 16
                y: 16
                width: parent.width - 32
                columns: list.length === 2 ? 2 : 1
                spacing: 10
                Repeater {
                    model: options.list
                    Press {
                        required property string modelData
                        required property int index
                        width: (options.width - (options.columns - 1) * options.spacing) / options.columns
                        label: modelData
                        strong: index === 0
                        onPressed: line.link.pick(line.l.ask.id, index === options.list.length - 1 ? -1 : index)
                    }
                }
            }
        }
        Steps { visible: line.l.card?.t === "steps"; width: parent.width; list: visible ? line.l.card.list : [] }
        Say { visible: !!line.l.picked; text: line.l.picked ?? ""; color: Style.accent; font { pixelSize: 14; weight: Font.DemiBold } }
        Repeater {
            model: line.l.card?.t === "jobs" ? line.link.jobs.filter(j => line.l.card.ids.includes(j.id)) : []
            JobCard { required property var modelData; width: theirs.width; job: modelData; link: line.link }
        }
        Image {
            id: shot
            visible: line.l.card?.t === "picture" && status === Image.Ready
            width: parent.width
            height: visible ? width * implicitHeight / Math.max(1, implicitWidth) : 0
            source: line.l.card?.t === "picture" ? "file://" + line.link.pictures + "/" + line.l.card.name : ""
            sourceSize.width: 900
            asynchronous: true
            Accessible.name: (line.l.from ? "Picture from " + line.l.from : "Picture of the screen") + ". Press to open it."
            Rectangle { anchors.fill: parent; color: "transparent"; border { width: 1; color: Style.edge } }
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: Qt.openUrlExternally(shot.source) }
        }
        Row {
            visible: (line.l.buttons ?? []).length > 1
            spacing: 10
            Repeater {
                model: visible ? line.l.buttons : []
                Press { required property var modelData; outlined: true; label: modelData.label; onPressed: line.link.say(modelData.say) }
            }
        }
    }
}
