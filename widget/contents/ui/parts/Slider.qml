import QtQuick
import "."

// Drag across the dots, or use the arrow keys.
Column {
    id: s
    property string name
    property string icon
    property real value: 0
    property bool known: true
    property string sub
    property bool dim: false
    property bool warm: false
    property int most: 100
    // What the laptop says. Right after a change that is still the old level, so the new one stays until both agree.
    property real told: 0
    onToldChanged: if (!drag.pressed && (!hold.running || Math.abs(told - value) <= 1 || told <= 5 && value < 5)) { hold.stop(); value = told }
    Timer { id: hold; interval: 8000; onTriggered: if (drag.pressed) restart(); else s.value = s.told }
    signal wanted(int value, bool last)
    spacing: 12
    function set(v, last) { hold.restart(); value = Math.max(0, Math.min(most, Math.round(v))); wanted(value, last) }
    Item {
        width: parent.width
        height: 28
        Row {
            spacing: 12
            anchors.verticalCenter: parent.verticalCenter
            Icon { path: s.icon; visible: path !== ""; anchors.verticalCenter: parent.verticalCenter }
            Say { text: s.name; wrapMode: Text.NoWrap; font.weight: Font.DemiBold; anchors.verticalCenter: parent.verticalCenter }
            Say { text: s.sub; visible: text !== ""; color: Style.dim; font.pixelSize: 13; wrapMode: Text.NoWrap; anchors.verticalCenter: parent.verticalCenter }
        }
        Percent { anchors { right: parent.right; verticalCenter: parent.verticalCenter } visible: s.known; value: s.value; cell: 3.6; color: s.dim ? Style.dim : Style.text }
    }
    Dots {
        id: dots
        width: parent.width
        columns: s.most > 100 ? 30 : 25
        most: s.most
        value: s.known ? s.value : 0
        warm: s.warm
        off: s.dim
        activeFocusOnTab: true
        Accessible.role: Accessible.Slider
        Accessible.name: s.name
        Keys.onLeftPressed: s.set(s.value - 5, true)
        Keys.onRightPressed: s.set(s.value + 5, true)
        Rectangle { anchors { fill: parent; margins: -6 } radius: 12; color: "transparent"; border { width: 2; color: Style.accent } visible: dots.activeFocus }
        MouseArea {
            id: drag
            anchors { fill: parent; topMargin: -8; bottomMargin: -8 }
            preventStealing: true
            cursorShape: Qt.PointingHandCursor
            // Sound and light follow the finger, but not at every pixel.
            onPressed: e => { s.set(e.x * s.most / width, false); often.start() }
            onPositionChanged: e => s.value = Math.max(0, Math.min(s.most, Math.round(e.x * s.most / width)))
            onReleased: { hold.restart(); often.stop(); s.wanted(s.value, true) }
            onCanceled: often.stop()
            // The wheel is for the page. Nobody wants it dark or silent for having scrolled over this.
            onWheel: e => e.accepted = false
        }
        Timer { id: often; property int last: -1; interval: 150; repeat: true; onTriggered: if (last !== s.value) { last = s.value; s.wanted(last, false) } }
    }
}
