import QtQuick
import "."

// Some of the phone's apps side by side, with a last place for all the others if "more" is set.
Grid {
    id: grid
    property Link link
    property var list: []
    property bool more: false
    property real size: 40
    property real high: 72
    signal all()
    readonly property real wide: width / columns
    Repeater {
        model: grid.list
        AppIcon {
            required property var modelData
            width: grid.wide
            height: grid.high
            size: grid.size
            name: modelData.name
            picture: modelData.icon ?? ""
            busy: grid.link.busyWith(modelData.package)
            onPressed: grid.link.openApp(modelData.package)
        }
    }
    AppIcon { visible: grid.more; width: grid.wide; height: grid.high; size: grid.size; name: "All apps"; icon: "M6 4.500a1.500 1.500 0 1 0 .010 0M16 4.500a1.500 1.500 0 1 0 .010 0M6 14.500a1.500 1.500 0 1 0 .010 0M16 14.500a1.500 1.500 0 1 0 .010 0"; onPressed: grid.all() }
}
