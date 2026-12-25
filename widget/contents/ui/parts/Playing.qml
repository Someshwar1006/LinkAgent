import QtQuick
import "."

// One program that plays something, with its own buttons.
Rectangle {
    id: card
    property var p: ({})
    property bool big: false
    signal wanted(string what)
    height: big ? 92 : 60
    radius: big ? 22 : 18
    color: big ? Style.card : Style.field
    Column {
        anchors { left: parent.left; leftMargin: 18; right: keys.left; rightMargin: 12; verticalCenter: parent.verticalCenter }
        Say { width: parent.width; text: (card.p.name ?? "") + (card.p.playing ? "" : ", paused"); color: Style.accent; font { pixelSize: 13; weight: Font.DemiBold } wrapMode: Text.NoWrap; elide: Text.ElideRight }
        Say { width: parent.width; text: card.p.title || "Playing on the laptop"; font { weight: Font.DemiBold; pixelSize: card.big ? 16 : 14 } maximumLineCount: card.big ? 2 : 1; wrapMode: card.big ? Text.Wrap : Text.NoWrap; elide: Text.ElideRight; lineHeight: 1.15 }
    }
    Row {
        id: keys
        anchors { right: parent.right; rightMargin: card.big ? 16 : 10; verticalCenter: parent.verticalCenter }
        spacing: 6
        Press { visible: card.big && !!card.p.skips; hint: "Previous on " + card.p.name; icon: "M16 5v12L7 11ZM6 5v12"; radius: 22; onPressed: card.wanted("previous " + card.p.name) }
        Press { hint: (card.p.playing ? "Pause " : "Play ") + card.p.name; icon: card.p.playing ? "M8 5v12M14 5v12" : "M7 4.500v13l10-6.500Z"; radius: 22; strong: card.big; onPressed: card.wanted((card.p.playing ? "pause " : "play ") + card.p.name) }
        Press { visible: !!card.p.skips; hint: "Next on " + card.p.name; icon: "M6 5v12l9-6ZM16 5v12"; radius: 22; onPressed: card.wanted("next " + card.p.name) }
    }
}
