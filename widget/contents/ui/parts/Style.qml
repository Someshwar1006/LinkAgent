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
    // Whoever writes has a colour of their own, the same as in the app.
    readonly property color pc: "#7fd3e6"
    function who(name) {
        const n = (name ?? "").toLowerCase()
        const known = { claude: "#f0925f", gemini: "#8ab4ff", codex: "#7fd6b5", chatgpt: "#7fd6b5", copilot: "#d58bf0", laptop: "#7fd3e6" }
        for (const k in known) if (n.startsWith(k)) return known[k]
        const more = ["#f0a6ca", "#f2d27e", "#93b4ff", "#9be08a", "#ff9e9e", "#6fe0d2", "#d6b3ff"]
        let h = 0
        for (let i = 0; i < n.length; i++) h = (Math.imul(31, h) + n.charCodeAt(i)) | 0
        return more[(h & 0x7fffffff) % more.length]
    }
    function mix(a, b, k) { return Qt.tint(a, Qt.alpha(b, k)) }
    readonly property string font: Qt.fontFamilies().includes("Inter") ? "Inter" : Qt.fontFamilies().includes("Adwaita Sans") ? "Adwaita Sans" : Qt.application.font.family
}
