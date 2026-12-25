import QtQuick
import "."

// One app of the phone.
Item {
    id: app
    property string name
    property string picture
    // Drawn instead of a picture.
    property string icon
    property real size: 40
    // What to say below while it opens.
    property string busy: ""
    signal pressed()
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: name
    Accessible.onPressAction: pressed()
    Keys.onReturnPressed: pressed()
    Keys.onSpacePressed: pressed()
    Rectangle { anchors { fill: parent; margins: 1 } radius: 16; color: "transparent"; border { width: app.activeFocus ? 2 : 0; color: Style.accent } }
    Column {
        anchors.centerIn: parent
        spacing: 5
        Item {
            anchors.horizontalCenter: parent.horizontalCenter
            width: app.size
            height: app.size
            scale: tap.pressed ? 0.88 : over.hovered ? 1.1 : 1
            Behavior on scale { NumberAnimation { duration: 140; easing.type: Easing.OutCubic } }
            SequentialAnimation on opacity {
                running: app.busy !== ""
                loops: Animation.Infinite
                alwaysRunToEnd: true
                NumberAnimation { to: 0.35; duration: 500; easing.type: Easing.InOutSine }
                NumberAnimation { to: 1; duration: 500; easing.type: Easing.InOutSine }
            }
            Rectangle {
                anchors.fill: parent
                visible: shown.status !== Image.Ready
                radius: width * 0.3
                color: Style.button
                Icon { visible: app.icon !== ""; anchors.centerIn: parent; path: app.icon; color: Style.text; width: parent.width * 0.55; height: width }
                Say { visible: app.icon === ""; anchors.centerIn: parent; text: app.name.charAt(0).toUpperCase(); font { pixelSize: parent.width * 0.45; weight: Font.DemiBold } }
            }
            Image { id: shown; anchors.fill: parent; sourceSize: Qt.size(96, 96); asynchronous: true; mipmap: true; source: app.picture ? "file://" + app.picture : "" }
        }
        Say {
            width: app.width - 6
            horizontalAlignment: Text.AlignHCenter
            text: app.busy || app.name
            font.pixelSize: 11
            color: app.busy ? Style.accent : over.hovered ? Style.text : Style.soft
            wrapMode: Text.NoWrap; elide: Text.ElideRight
        }
    }
    HoverHandler { id: over; cursorShape: Qt.PointingHandCursor }
    TapHandler { id: tap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: app.pressed() }
}
