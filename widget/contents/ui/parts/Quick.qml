import QtQuick
import QtQuick.Window
import org.kde.layershell as Shell
import "."

// The conversation above all windows, for a key: press it, type, and press it again or Esc.
Window {
    id: quick
    property var core
    property double shut: 0
    width: 500
    height: Math.min(680, Screen.height - 160)
    color: "transparent"
    flags: Qt.FramelessWindowHint
    title: "LinkAgent"
    Shell.Window.scope: "linkagent"
    Shell.Window.layer: Shell.Window.LayerOverlay
    Shell.Window.anchors: Shell.Window.AnchorNone
    Shell.Window.keyboardInteractivity: Shell.Window.KeyboardInteractivityOnDemand
    Shell.Window.wantsToBeOnActiveScreen: true

    function toggle() {
        if (visible) return hide()
        // The key takes the focus away first, which already closed it.
        if (Date.now() - shut < 250) return
        show()
        requestActivate()
        body.view = "chat"
        body.focusInput()
    }
    function away() { if (visible) { shut = Date.now(); hide() } }
    // It leaves when something else is used. What was half written is still there the next time.
    property bool used: false
    onVisibleChanged: used = false
    onActiveChanged: if (active) used = true
    Timer { interval: 150; running: quick.visible && quick.used && !quick.active && !body.picking; onTriggered: quick.away() }

    Rectangle {
        anchors.fill: parent
        radius: 32
        color: Style.deep
        border { width: 1; color: Style.edge }
        opacity: quick.visible ? 1 : 0
        scale: quick.visible ? 1 : 0.96
        Behavior on opacity { NumberAnimation { duration: 140 } }
        Behavior on scale { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
        Chat {
            id: body
            anchors.fill: parent
            link: quick.core.link
            popup: true
            onClosed: quick.away()
            onStartWanted: quick.core.start()
        }
    }
}
