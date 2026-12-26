import QtQuick
import "."

// The volume of one program, in one line. A click on its name silences it.
Item {
    id: s
    property var p: ({})
    property real value: 0
    signal wanted(string what)
    height: 34
    // The new level stays until the laptop says the same, or the old one would come back for a moment.
    onPChanged: if (!drag.pressed && (!hold.running || Math.abs((p.volume ?? 0) - value) <= 1)) { hold.stop(); value = p.volume ?? 0 }
    Timer { id: hold; interval: 8000; onTriggered: if (drag.pressed) restart(); else s.value = s.p.volume ?? 0 }
    function set(v) { hold.restart(); value = Math.max(0, Math.min(100, Math.round(v))); wanted(p.name + " volume " + value) }
    Say {
        id: name
        width: 108
        anchors.verticalCenter: parent.verticalCenter
        text: s.p.name ?? ""
        color: over.hovered ? Style.text : s.p.muted ? Style.dim : Style.soft
        font { pixelSize: 14; weight: Font.DemiBold }
        wrapMode: Text.NoWrap; elide: Text.ElideRight
        HoverHandler { id: over; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: s.wanted((s.p.muted ? "unmute " : "mute ") + s.p.name) }
    }
    Dots {
        id: dots
        anchors { left: name.right; leftMargin: 8; right: number.left; rightMargin: 10; verticalCenter: parent.verticalCenter }
        columns: 50
        value: s.value
        off: s.p.muted === true
        activeFocusOnTab: true
        Accessible.role: Accessible.Slider
        Accessible.name: "Volume of " + s.p.name
        Keys.onLeftPressed: s.set(s.value - 5)
        Keys.onRightPressed: s.set(s.value + 5)
        Rectangle { anchors { fill: parent; margins: -5 } radius: 10; color: "transparent"; border { width: 2; color: Style.accent } visible: dots.activeFocus }
        MouseArea {
            id: drag
            anchors { fill: parent; topMargin: -10; bottomMargin: -10 }
            preventStealing: true
            cursorShape: Qt.PointingHandCursor
            property int last: -1
            function at(x) { s.value = Math.max(0, Math.min(100, Math.round(x * 100 / width))) }
            onPressed: e => { at(e.x); often.restart() }
            onPositionChanged: e => at(e.x)
            onReleased: { hold.restart(); often.stop(); last = -1; s.wanted(s.p.name + " volume " + s.value) }
            onWheel: e => s.set(s.value + (e.angleDelta.y > 0 ? 2 : -2))
        }
        Timer { id: often; interval: 150; repeat: true; onTriggered: if (drag.last !== s.value) { drag.last = s.value; s.wanted(s.p.name + " volume " + s.value) } }
    }
    Say { id: number; width: 30; anchors { right: parent.right; verticalCenter: parent.verticalCenter } horizontalAlignment: Text.AlignRight; text: s.p.muted && !drag.pressed ? "off" : s.value; color: Style.dim; font { pixelSize: 13; weight: Font.DemiBold } wrapMode: Text.NoWrap }
}
