import QtQuick
import QtQuick.Layouts
import Qt.labs.folderlistmodel
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid

// Only the frame. What it shows is in the newest folder beside this file ("v" and a time, or "parts" as it comes), so a new
// version appears at once: KDE keeps files it has read until the next login, but it has never read those of a new folder.
PlasmoidItem {
    id: root
    property string at
    function part(name) { return at ? Qt.resolvedUrl(at + "/" + name) : "" }
    FolderListModel {
        id: all
        folder: Qt.resolvedUrl(".")
        showFiles: false
        nameFilters: ["v*", "parts"]
        sortReversed: true
        onStatusChanged: root.pick()
        onCountChanged: root.pick()
    }
    function pick() { const n = all.status === FolderListModel.Ready && all.count ? all.get(0, "fileName") : ""; if (n && n !== at) at = n }

    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    toolTipMainText: "LinkAgent"
    toolTipSubText: core.item?.summary ?? ""
    // On the desktop it always shows itself. In a panel it is an icon that opens it. KDE lets a switch size win over the
    // preferred view, so the desktop has none.
    readonly property bool desktop: Plasmoid.formFactor === PlasmaCore.Types.Planar
    preferredRepresentation: desktop ? fullRepresentation : null
    switchWidth: desktop ? 0 : 300
    switchHeight: desktop ? 0 : 360
    // A "hide the widgets" button sets "hidden" on the cards of this desktop. This one goes and comes with the others.
    readonly property bool gone: Plasmoid.configuration.hidden === true
        || (desktop && (Plasmoid.containment?.applets ?? []).some(a => a && a.pluginName !== Plasmoid.pluginName && a.configuration?.hidden === true))
    Loader { id: core; source: root.part("Core.qml") }
    fullRepresentation: Item {
        opacity: root.gone ? 0 : 1
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: 400; easing.type: Easing.InOutQuad } }
        Layout.minimumWidth: root.desktop ? 280 : 340
        Layout.minimumHeight: root.desktop ? 180 : 420
        Layout.preferredWidth: root.desktop ? 416 : 480
        Layout.preferredHeight: root.desktop ? 368 : 760
        Loader {
            id: face
            anchors.fill: parent
            source: core.item ? root.part("Face.qml") : ""
            onLoaded: item.core = Qt.binding(() => core.item)
        }
        Connections { target: Plasmoid; function onActivated() { face.item?.focusInput() } }
    }
}
