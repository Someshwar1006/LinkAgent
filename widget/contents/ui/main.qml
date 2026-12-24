import QtQuick
import QtQuick.Layouts
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.kde.plasma.plasma5support as P5Support

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    toolTipMainText: "LinkAgent"
    toolTipSubText: link.running.length ? link.running[0].name + ", " + (link.running[0].percent ?? 0) + "%" : link.up ? "Ready" : "Not running"
    Link { id: link }
    Desk { link: link }
    P5Support.DataSource {
        id: exec
        engine: "executable"
        onNewData: source => disconnectSource(source)
    }
    function start() {
        exec.connectSource('L=$(command -v linkagent || ls /run/media/"$USER"/*/LinkAgent/bin/linkagent "$HOME"/LinkAgent/bin/linkagent 2>/dev/null | head -n1); [ -n "$L" ] && "$L" start </dev/null >/dev/null 2>&1 # ' + Date.now())
    }
    switchWidth: 300
    switchHeight: 360
    fullRepresentation: Item {
        Layout.minimumWidth: 340
        Layout.minimumHeight: 420
        Layout.preferredWidth: 480
        Layout.preferredHeight: 760
        Chat { id: chat; anchors.fill: parent; link: link; onStartWanted: root.start() }
        Connections { target: Plasmoid; function onActivated() { chat.focusInput() } }
    }
}
