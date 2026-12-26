import QtQuick

// The same dotted pictures as in the app. The dots fly from one picture into the next, and it only moves while somebody is here.
Canvas {
    id: c
    // clock, bell, bulb, calm, ask, hot, battery or drive
    property string pic: "calm"
    property real level: 0
    property color color: "#b9a7f5"
    property bool lively: false
    readonly property int n: 420
    readonly property real turn: 2 * Math.PI
    property real time: 1.3
    // How far the dots are on their way to a new picture.
    property real way: 1
    property var was: []
    property var now: []
    onPicChanged: { was = now.slice(); way = was.length ? 0 : 1; if (visible) fly.restart(); else way = 1; beats = 90 }
    onLevelChanged: requestPaint()
    onColorChanged: requestPaint()
    onWidthChanged: requestPaint()
    onWayChanged: requestPaint()
    NumberAnimation { id: fly; target: c; property: "way"; to: 1; duration: 850; easing.type: Easing.InOutCubic }
    // It comes to rest by itself, because a drawing that never ends costs something all the time.
    property int beats: 0
    onLivelyChanged: if (lively) beats = 90
    Timer { interval: 66; repeat: true; running: c.lively && c.visible && c.beats > 0; onTriggered: { c.beats--; c.time += 0.066; c.requestPaint() } }

    function grain(i) { const x = Math.sin((i & 4095) * 12.9898 + 4.1) * 43758.5453; return x - Math.floor(x) }
    function mod(a, b) { return a - b * Math.floor(a / b) }
    // Along the edge of a box with round corners.
    function edge(u, w, h, soft) {
        const s = u * 2 * (w + h)
        let x, y
        if (s < w) { x = -w + 2 * s; y = -h } else if (s < w + h) { x = w; y = -h + 2 * (s - w) }
        else if (s < 2 * w + h) { x = w - 2 * (s - w - h); y = h } else { x = -w; y = h - 2 * (s - 2 * w - h) }
        const r = soft * h, cx = Math.max(0, Math.abs(x) - (w - r)), cy = Math.max(0, Math.abs(y) - (h - r))
        if (cx > 0 && cy > 0) { const d = Math.hypot(cx, cy); x = Math.sign(x) * (w - r + cx / d * r); y = Math.sign(y) * (h - r + cy / d * r) }
        return [x, y]
    }
    // Where a dot is, how big, and how bright.
    function dot(i, t) {
        const sin = Math.sin, cos = Math.cos, exp = Math.exp, sqrt = Math.sqrt, abs = Math.abs
        const on = (k, r) => { const a = (k - 0.25) * turn; return [cos(a) * r, sin(a) * r] }
        if (pic === "clock") {
            if (i < 150) { const p = on(i / 150, 0.92), d = mod(i / 150 - t / 12, 1); return [p[0], p[1], 0.9, 0.4 + 0.6 * exp(-(1 - d) * 7)] }
            if (i < 186) { const k = i - 150, h = Math.floor(k / 3), p = on(h / 12, 0.8 - (k % 3) * 0.045); return [p[0], p[1], 0.8, h % 3 === 0 ? 1 : k % 3 === 0 ? 0.6 : 0] }
            if (i < 246) { const k = i - 186, p = on(level + (k % 2 - 0.5) * 0.012, 0.46 * Math.floor(k / 2) / 30); return [p[0], p[1], 1.05, 1] }
            if (i < 326) { const k = i - 246, p = on(mod(level * 12, 1) + (k % 2 - 0.5) * 0.007, 0.7 * Math.floor(k / 2) / 40); return [p[0], p[1], 0.95, 0.9] }
            if (i < 340) { const p = on((i - 326) / 14, 0.05); return [p[0], p[1], 1.1, 1] }
            const p = on(mod(t / 12 - 0.16 * grain(i), 1), 0.12 + 0.62 * grain(i * 5)); return [p[0], p[1], 0.6, 0.35 * (1 - grain(i))]
        }
        if (pic === "bell") {
            const beat = t % 3.4, swing = 0.26 * sin(beat * 9) * exp(-beat * 1.5), hang = -0.82
            let x, y, a
            if (i < 320) {
                const row = Math.floor(i / 20), v = row / 15, u = (i % 20) / 19 * 2 - 1
                x = u * (0.1 + 0.44 * sqrt(1 - Math.pow(1 - Math.min(1, v * 1.35), 2)) + 0.3 * Math.pow(v, 6)); y = -0.7 + 1.2 * v
                a = abs(u) > 0.94 || row === 15 ? 1 : 0.16 + 0.34 * Math.max(0, 1 - abs(u + 0.35))
            } else if (i < 350) { const k = i - 320, r = 0.13 * sqrt((k + 0.5) / 30); x = cos(k * 2.4) * r - swing * 0.5; y = 0.66 + sin(k * 2.4) * r; a = 1 }
            else {
                const k = i - 350, ring = Math.floor(k / 2) % 2, w = (Math.floor(k / 4) / 17 - 0.5) * 1.1, r = 0.98 + ring * 0.2
                return [(k % 2 ? -1 : 1) * cos(w) * r, -0.1 + sin(w) * r, 0.75, Math.min(1, exp(-Math.pow(beat - 0.12 - ring * 0.16, 2) * 9) + 0.7 * exp(-Math.pow(beat - 0.85 - ring * 0.16, 2) * 9))]
            }
            y -= hang
            return [x * cos(swing) - y * sin(swing), hang + x * sin(swing) + y * cos(swing), 0.85, a]
        }
        if (pic === "bulb") {
            const glow = 0.72 + 0.28 * sin(t * 1.9)
            if (i < 130) {
                const u = i / 129 * 2 - 1, b = abs(u), side = u < 0 ? -1 : 1
                if (b < 0.82) { const a = b / 0.82 * 2.45; return [side * sin(a) * 0.56, -0.26 - cos(a) * 0.56, 0.9, 0.95] }
                const k = (b - 0.82) / 0.18; return [side * (0.357 - 0.13 * k), 0.171 + 0.23 * k, 0.9, 0.95]
            }
            if (i < 190) { const k = i - 130, row = Math.floor(k / 15); return [((k % 15) / 7 - 1) * (row === 3 ? 0.12 : 0.22), 0.5 + row * 0.105, 0.85, 0.75] }
            if (i < 240) { const u = (i - 190) / 49; return [(u * 2 - 1) * 0.24, -0.12 - 0.13 * abs(((u * 3) % 1) * 2 - 1), 0.95, glow] }
            if (i < 320) { const k = i - 240, r = 0.48 * sqrt((k + 0.5) / 80), a = k * 2.4 + t * 0.2; return [cos(a) * r, -0.26 + sin(a) * r, 0.6, 0.3 * glow] }
            const k = i - 320, ray = k % 10, far = Math.floor(k / 10) / 9, a = (ray / 9 - 0.5) * 4.1, r = 0.76 + 0.3 * far
            return [sin(a) * r, -0.26 - cos(a) * r * 0.86, 0.8, (0.15 + 0.85 * Math.max(0, sin(t * 2.4 - far * 3 + ray * 0.4))) * (1 - far * 0.4)]
        }
        if (pic === "hot") {
            const u = mod(grain(i) + t * (0.28 + 0.3 * grain(i * 3 + 1)), 1), side = grain(i * 7 + 2) * 2 - 1
            const wide = 0.62 * Math.pow(1 - u, 0.7) * Math.min(1, 0.35 + 1.5 * sqrt(u + 0.02))
            return [side * wide + 0.13 * u * sin(t * 3.2 + u * 6), 0.92 - u * (1.25 + 0.65 * level), 1.35 - 0.8 * u, Math.pow(1 - u, 0.55) * (1 - 0.45 * abs(side))]
        }
        if (pic === "battery") {
            if (i < 100) { const p = edge(i / 100, 1.22, 0.62, 0.2); return [p[0], p[1], 0.95, 0.85] }
            if (i < 108) return [1.33 + (i % 2) * 0.07, (Math.floor((i - 100) / 2) - 1.5) * 0.12, 0.95, 0.85]
            const k = i - 108, x = Math.floor(k / 13), y = k % 13, at = x / 23
            return [(at * 2 - 1) * 1.08, (y - 6) / 6 * 0.47, 0.9, at <= level + 0.018 * sin(t * 3 + y * 0.7) ? 0.55 + 0.4 * Math.max(0, sin(t * 2.2 - x * 0.45 + y * 0.2)) : 0.09]
        }
        if (pic === "drive") {
            const disc = Math.floor(i / 84), k = i % 84, ring = k < 50 ? 1 : 0.62, a = (k < 50 ? k / 50 : (k - 50) / 34) * turn + t * (0.5 + 0.12 * disc), front = (sin(a) + 1) / 2
            return [cos(a) * ring, 0.68 - disc * 0.34 + sin(a) * ring * 0.24, 0.65 + 0.45 * front, (0.25 + 0.75 * front) * (disc < level * 5 ? 1 : 0.2)]
        }
        if (pic === "ask") {
            if (i < 220) { const w = 1 + 0.075 * (i % 2), p = edge(Math.floor(i / 2) / 110, 1.2 * w, 0.62 * w, 0.42); return [p[0], p[1] - 0.12, 0.85, 0.8] }
            if (i < 252) { const u = (i - 220) / 32; return [-0.62 - 0.2 * u + (i % 4) * 0.07 * (1 - u), 0.56 + 0.34 * u, 0.85, 0.8] }
            const d = (i - 252) % 3, k = Math.floor((i - 252) / 3), r = 0.155 * sqrt((k + 0.5) / 56), up = Math.max(0, sin(t * 4.2 - d * 0.85))
            return [(d - 1) * 0.52 + cos(k * 2.4) * r, -0.12 - 0.17 * up + sin(k * 2.4) * r, 0.75, 0.55 + 0.45 * up]
        }
        const y = 1 - 2 * (i + 0.5) / n, q = sqrt(1 - y * y), a = i * 2.3999632 + t * 0.45, swell = 1 + 0.04 * sin(t * 1.5 + y * 3)
        const x = cos(a) * q * swell, z = sin(a) * q * swell, v = y * swell, z2 = v * 0.41 + z * 0.91, near = 1 / (1.35 - 0.35 * z2), deep = (z2 + 1.2) / 2.4
        return [x * near * 0.82, (v * 0.91 - z * 0.41) * near * 0.82, 0.5 + 0.7 * deep, 0.15 + 0.85 * deep * deep]
    }
    onPaint: {
        const g = getContext("2d")
        g.reset()
        const wide = pic === "battery" || pic === "ask", s = Math.min(width / (wide ? 2.9 : 2.5), height / 2.3), r = s * 0.026
        const l = [], old = way < 1 && was.length === n
        g.fillStyle = Qt.rgba(color.r, color.g, color.b, 1)
        for (let i = 0; i < n; i++) {
            let p = dot(i, time)
            p = [p[0] * s, p[1] * s, p[2] * r, p[3]]
            if (old) {
                // Each has its own path, so that they come as a swarm.
                const o = was[i], k = way, bow = Math.sin(k * Math.PI) * s * 0.35
                p = [o[0] + (p[0] - o[0]) * k + bow * (grain(i) - 0.5), o[1] + (p[1] - o[1]) * k + bow * (grain(i + 9) - 0.5), o[2] + (p[2] - o[2]) * k, o[3] + (p[3] - o[3]) * k]
            }
            l.push(p)
            if (p[3] < 0.03) continue
            g.globalAlpha = Math.min(1, p[3])
            g.beginPath()
            g.arc(width / 2 + p[0], height / 2 + p[1], Math.max(0.5, p[2]), 0, turn)
            g.fill()
        }
        now = l
    }
}
