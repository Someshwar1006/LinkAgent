import QtQuick
import "."

// Text in the widget's own look.
Text {
    color: Style.text
    font.family: Style.font
    font.pixelSize: 16
    // The extra height goes below the letters, so what is one line does without it.
    lineHeight: wrapMode === Text.NoWrap ? 1 : 1.3
    textFormat: Text.PlainText
    wrapMode: Text.Wrap
}
