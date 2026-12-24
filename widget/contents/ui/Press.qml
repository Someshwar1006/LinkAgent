import QtQuick
import "."

// Everything that can be pressed: text, an icon, or both.
Rectangle {
    id: b
    property string label
    property string icon
    property string hint: label
    property bool strong: false
    property bool outlined: false
    property bool plain: false
    property color inkColor: strong ? Style.ink : plain ? Style.soft : Style.text
    property real textSize: 15
    property real pad: 16
    signal pressed()
    implicitHeight: 44
    implicitWidth: label ? row.implicitWidth + 2 * pad : 44
    radius: 14
    color: strong ? Style.accent : outlined || plain ? "transparent" : Style.button
    border.width: outlined ? 1 : 0
    border.color: Style.line
    opacity: enabled ? 1 : 0.45
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: hint
    Accessible.onPressAction: pressed()
    Keys.onReturnPressed: pressed()
    Keys.onSpacePressed: pressed()
    Rectangle {
        anchors.fill: parent
        radius: parent.radius
        color: "#ffffff"
        opacity: tap.pressed ? 0.16 : over.hovered ? 0.08 : 0
        Behavior on opacity { NumberAnimation { duration: 120 } }
    }
    Rectangle {
        anchors { fill: parent; margins: -4 }
        radius: parent.radius + 4
        color: "transparent"
        border { width: 2; color: Style.accent }
        visible: b.activeFocus
    }
    Row {
        id: row
        anchors.centerIn: parent
        spacing: 8
        Icon {
            visible: b.icon !== ""
            path: b.icon
            color: b.inkColor
            anchors.verticalCenter: parent.verticalCenter
        }
        Say {
            visible: b.label !== ""
            text: b.label
            color: b.inkColor
            font { pixelSize: b.textSize; weight: Font.DemiBold }
            wrapMode: Text.NoWrap
            anchors.verticalCenter: parent.verticalCenter
        }
    }
    HoverHandler { id: over; cursorShape: Qt.PointingHandCursor }
    TapHandler { id: tap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: b.pressed() }
}
