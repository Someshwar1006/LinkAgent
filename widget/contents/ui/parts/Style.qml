pragma Singleton
import QtQuick

QtObject {
    readonly property color text: "#f2f5f8"
    readonly property color soft: "#c9cfe0"
    readonly property color dim: "#a9b0c6"
    readonly property color glass: "#eb0c0f1d"
    // Where it lies over other cards, which must not shine through.
    // The small card, as light as the other cards on a desktop.
    readonly property color thin: "#b8101226"
    readonly property color deep: "#fc0c0f1d"
    readonly property color edge: "#1fffffff"
    readonly property color hair: "#14ffffff"
    readonly property color card: "#191d33"
    readonly property color field: "#1d2138"
    readonly property color button: "#262b4a"
    readonly property color unlit: "#2b3052"
    readonly property color bubble: "#2d2956"
    readonly property color line: "#3a3f66"
    readonly property color accent: "#b9a7f5"
    readonly property color ink: "#14112a"
    readonly property color good: "#8ee3b0"
    readonly property color bad: "#ffb3a1"
    readonly property string font: Qt.fontFamilies().includes("Inter") ? "Inter" : Qt.fontFamilies().includes("Adwaita Sans") ? "Adwaita Sans" : Qt.application.font.family
}
