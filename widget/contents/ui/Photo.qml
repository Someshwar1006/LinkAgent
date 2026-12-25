import QtQuick
import org.kde.kirigami.primitives as Kirigami
import "."

// A picture from the phone. Click to open it, or drag it into any window.
Item {
    id: photo
    required property string modelData
    readonly property url file: "file://" + modelData.split("/").map(encodeURIComponent).join("/")
    width: 96
    height: 96
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: "Photo " + modelData.split("/").pop()
    Keys.onReturnPressed: Qt.openUrlExternally(file)
    Rectangle { anchors.fill: parent; radius: 18; color: Style.field }
    Kirigami.ShadowedImage {
        id: picture
        anchors.fill: parent
        radius: 18
        color: "transparent"
        border { width: photo.activeFocus ? 2 : 0; color: Style.accent }
        source: photo.file
        sourceSize: Qt.size(288, 288)
        fillMode: Image.PreserveAspectCrop
        opacity: over.hovered ? 0.85 : 1
    }
    // Rendered once, when the drag begins.
    Drag.active: drag.active
    Drag.dragType: Drag.Automatic
    Drag.supportedActions: Qt.CopyAction
    Drag.mimeData: ({ "text/uri-list": String(photo.file) })
    DragHandler {
        id: drag
        target: null
        onActiveChanged: if (active) picture.grabToImage(r => { photo.Drag.imageSource = r.url }, Qt.size(96, 96))
    }
    HoverHandler { id: over; cursorShape: Qt.PointingHandCursor }
    TapHandler { onTapped: Qt.openUrlExternally(photo.file) }
}
