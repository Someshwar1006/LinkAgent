import QtQuick
import org.kde.plasma.plasma5support as P5Support
import "."

// The part that is there once, whether anything is shown or not.
Item {
    id: core
    visible: false
    property alias link: wire
    readonly property string summary: wire.running.length ? wire.running[0].name + ", " + (wire.running[0].percent ?? 0) + "%" : wire.up ? "Ready" : "Not running"
    Link { id: wire }
    // KDE's own downloads and copies. Only one widget looks after them.
    property bool desk: true
    Loader { active: core.desk; sourceComponent: Desk { link: wire } }
    P5Support.DataSource {
        id: exec
        engine: "executable"
        onNewData: source => disconnectSource(source)
    }
    function start() {
        exec.connectSource('L=$(command -v linkagent || { ls "$HOME"/LinkAgent/bin/linkagent || ls /run/media/"$USER"/*/LinkAgent/bin/linkagent; } 2>/dev/null | head -n1); [ -n "$L" ] && "$L" start </dev/null >/dev/null 2>&1 # ' + Date.now())
    }
}
