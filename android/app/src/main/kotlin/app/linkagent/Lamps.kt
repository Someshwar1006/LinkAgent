package app.linkagent

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.sin

/** Whether the laptop's screens, keyboard and mouse are dark, or only the keyboard and the mouse, and how the two are set.
 *  [mouse] is its light out of a hundred, or null without one. Colours are plain numbers; [barColour] null is a rainbow. */
data class Lamps(
    val out: Boolean = false, val dark: Boolean = false, val keyboard: Boolean = false, val mode: Int = 0, val colour: Int? = null, val bright: Int = 0,
    val mouse: Int? = null, val dpi: Int? = null, val asks: Boolean = false,
    val bar: Boolean = true, val barColour: Int? = 0x00FF00, val barStyle: String = "fill", val mouseStays: Boolean = false,
) {
    /** One of the two is plugged in. Without them their page is not there either. */
    val any get() = keyboard || mouse != null || asks
}

/** A small moving picture of a keyboard. */
object Lamp {
    fun keys(x: Int, y: Int, t: Float) = if (x % 2 == 0 && y % 2 == 1) 0.35f + 0.65f * (0.5f + 0.5f * sin(t * 1.1f - x * 0.15f)) else 0f
    /** Keys that fill up from the left, over and over. */
    fun fill(x: Int, y: Int, t: Float, n: Int) = if (x % 2 == 0 && y % 2 == 1) (if (x < (t * 0.16f % 1.15f) * n) 1f else 0.18f) else 0f
}

const val MOUSE_RULE = "sudo cp tools/60-linkagent-mouse.rules /etc/udev/rules.d/"

/** Where the keys of the laptop's keyboard are: from the left edge, and how wide, both in keys. */
private val BOARD: List<List<Pair<Float, Float>>> = run {
    fun keys(from: Float, n: Int) = List(n) { from + it to 1f }
    val side = keys(15.25f, 3)
    listOf(
        keys(0f, 1) + keys(2f, 4) + keys(6.5f, 4) + keys(11f, 4) + side,
        keys(0f, 13) + (13f to 2f) + side + keys(18.5f, 4),
        listOf(0f to 1.5f) + keys(1.5f, 12) + (13.5f to 1.5f) + side + keys(18.5f, 3),
        listOf(0f to 1.75f) + keys(1.75f, 11) + (12.75f to 2.25f) + keys(18.5f, 4),
        listOf(0f to 2.25f) + keys(2.25f, 10) + (12.25f to 2.75f) + (16.25f to 1f) + keys(18.5f, 4),
        listOf(0f to 1.25f, 1.25f to 1.25f, 2.5f to 1.25f, 3.75f to 6.25f, 10f to 1.25f, 11.25f to 1.25f, 12.5f to 1.25f, 13.75f to 1.25f) + side + (18.5f to 2f) + (20.5f to 1f),
    )
}
private const val WIDE = 22.5f

/** The keyboard, each key in what [f] says about its row, its place from 0 to 1 and the time. Null is dark. */
@Composable
private fun Board(m: Modifier = Modifier, f: (Int, Float, Float) -> Color?) {
    val t = ticks()
    Canvas(m.fillMaxWidth().aspectRatio(WIDE / 6.4f)) {
        val now = t.value
        val u = size.width / WIDE
        BOARD.forEachIndexed { r, l ->
            val y = (r + if (r > 0) 0.4f else 0f) * u
            for ((x, w) in l) {
                val c = f(r, (x + w / 2) / WIDE, now)
                val at = Offset(x * u + u * 0.06f, y + u * 0.06f); val big = Size(w * u - u * 0.12f, u * 0.88f)
                if (c != null) drawRoundRect(c.copy(alpha = 0.22f), at - Offset(u * 0.14f, u * 0.14f), Size(big.width + u * 0.28f, big.height + u * 0.28f), CornerRadius(u * 0.34f))
                drawRoundRect(c ?: Ink.unlit, at, big, CornerRadius(u * 0.2f))
            }
        }
    }
}

private fun paint(n: Int) = Color(0xFF000000 or n.toLong())
private fun rainbow(x: Float) = Color.hsv(x * 360f, 0.85f, 1f)

/** Whether the bar is there yet, just as the laptop counts it. */
fun reached(style: String, row: Int, x: Float, p: Float) = when (style) {
    "row" -> row == 0 && x in 0.08f..0.68f && (x - 0.08f) / 0.6f <= p
    "middle" -> abs(x - 0.5f) * 2 <= p
    "rise" -> (5 - row + x) / 6 <= p
    else -> x <= p
}

val PAINT = listOf("red" to 0xFF0000, "orange" to 0xFF5000, "yellow" to 0xFFC800, "green" to 0x00FF00, "cyan" to 0x00FFFF, "blue" to 0x0000FF, "purple" to 0x8C00FF, "pink" to 0xFF0078, "white" to 0xFFFFFF)
val STYLES = listOf("fill" to ("Fill" to "whole keyboard"), "middle" to ("From the middle" to "from the middle"), "rise" to ("Rise" to "from the bottom"), "row" to ("F keys" to "top row"))
val THEMES = listOf(
    "rainbow" to listOf(0xFF0000, 0xFFD000, 0x00FF60, 0x00A0FF, 0x9000FF), "sunset" to listOf(0xFFAA00, 0xFF3C00, 0xFF005A, 0x6E00C8), "ocean" to listOf(0x0014A0, 0x006EFF, 0x00E6D2),
    "aurora" to listOf(0x00FF6E, 0x00DCC8, 0x5A28FF, 0xDC00C8), "forest" to listOf(0x0A5A00, 0x00C828, 0xAAE600), "candy" to listOf(0xFF328C, 0xFF82DC, 0x5AC8FF),
    "lava" to listOf(0x780000, 0xFF1E00, 0xFF8C00, 0xFF1E00, 0x780000), "gamer" to listOf(0x24003C, 0xFF0000, 0x24003C, 0x0096FF),
)
val MOVES = listOf("breathing" to 2, "spectrum" to 4, "flow" to 5, "spin" to 3, "bloom" to 6, "shuttle" to 8, "rain" to 9, "meteor" to 10, "ripple" to 12, "grid" to 14, "tide" to 15)
val SPEEDS = listOf(400, 800, 1600, 3200, 6400)

@Composable
fun LampsPage(t: Talk, v: View, a: Acts) {
    val l = t.laptop.lights ?: Lamps()
    val live = t.here
    val lit = live && !l.out && !l.dark
    LaunchedEffect(live) { if (live) a.quietly("show keyboard and mouse") }
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        Row(Modifier.padding(8.dp, 0.dp, 20.dp, 0.dp)) {
            Head(if (l.keyboard && (l.mouse != null || l.asks)) "Keyboard and mouse" else if (l.keyboard) "Keyboard" else "Mouse", if (l.out) "Lights out is on" else if (l.dark) "Their lights are off" else "Nothing changes unless you tap it") { v.page = Page.MAIN }
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(20.dp, 10.dp, 20.dp, 28.dp), Arrangement.spacedBy(14.dp)) {
            if (!l.any) Part("Nothing plugged in", 0) { T("They show up here as soon as the laptop sees them again.", size = 14f, color = Ink.dim) }
            AnimatedVisibility(l.any && !lit && live, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
                Btn("Lights on", Modifier.fillMaxWidth(), Kind.STRONG, Draw.SUN) { a.quietly("lights on") }
            }
            AnimatedVisibility(l.keyboard, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
                Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    Progress(l, live, a)
                    Colours(l, lit, a)
                }
            }
            AnimatedVisibility(l.mouse != null || l.asks, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) { Mouse(l, live, lit, a) }
        }
    }
}

@Composable
private fun Part(name: String, n: Int, sub: String = "", end: @Composable () -> Unit = {}, body: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.rise(n).fillMaxWidth().background(Ink.card, RoundedCornerShape(24.dp)).border(1.dp, Ink.hair, RoundedCornerShape(24.dp)).padding(18.dp), Arrangement.spacedBy(16.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).padding(end = 12.dp)) { T(name, size = 17f, weight = 650); if (sub.isNotEmpty()) T(sub, size = 13f, color = Ink.dim) }
            end()
        }
        body()
    }

/** What the dark keyboard shows. The picture does what the keys will do. */
@Composable
private fun Progress(l: Lamps, live: Boolean, a: Acts) = Part("Progress in the dark", 0, "In lights out the keys fill up while something runs", { Switch(l.bar, "Progress in the dark") { a.quietly("keyboard progress ${if (it) "on" else "off"}") } }) {
    Board { r, x, now ->
        val p = (now * 0.14f % 1.25f).coerceAtMost(1f)
        if (l.bar && reached(l.barStyle, r, x, p)) l.barColour?.let(::paint) ?: rainbow(x) else null
    }
    AnimatedVisibility(l.bar) {
        Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                for ((id, s) in STYLES) Btn(s.first, kind = if (l.barStyle == id) Kind.STRONG else Kind.SOLID, height = 40.dp, on = live) { a.quietly("keyboard progress ${s.second}") }
            }
            Pots(l.barColour, l.barColour == null, live) { a.quietly("keyboard progress $it") }
        }
    }
}

/** Colours to choose from. [many] says whether the rainbow is chosen, and null leaves it out. */
@Composable
private fun Pots(now: Int?, many: Boolean?, on: Boolean, pick: (String) -> Unit) = Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
    @Composable fun Pot(name: String, chosen: Boolean, b: Brush) {
        val ring by animateColorAsState(if (chosen) Ink.text else Color.Transparent, label = "ring")
        Box(Modifier.size(31.dp).border(2.dp, ring, CircleShape).padding(5.dp).background(b, CircleShape).press(name, CircleShape, on) { pick(name) })
    }
    for ((name, c) in PAINT) Pot(name, c == now, Brush.linearGradient(listOf(lerp(paint(c), Color.White, 0.18f), paint(c))))
    if (many != null) Pot("rainbow", many, Brush.sweepGradient(List(7) { rainbow(it / 6f) }))
}

@Composable
private fun Colours(l: Lamps, lit: Boolean, a: Acts) = Part("Colours and effects", 1, if (lit) "How the keyboard looks every day" else "Switch the lights on to change these") {
    Pots(if (l.mode == 16) l.colour else null, null, lit) { a.quietly("keyboard $it") }
    for (row in THEMES.chunked(4)) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
        for ((name, c) in row) {
            val shape = RoundedCornerShape(16.dp)
            Column(Modifier.weight(1f).press(name, shape, lit) { a.quietly("keyboard $name") }, Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
                Box(Modifier.fillMaxWidth().height(44.dp).background(Brush.horizontalGradient(c.map { paint(it).copy(alpha = if (lit) 1f else 0.35f) }), shape))
                T(name.replaceFirstChar(Char::uppercase), size = 12.5f, color = Ink.soft, lines = 1)
            }
        }
    }
    Btn("Match the wallpaper", Modifier.fillMaxWidth(), Kind.SOLID, Draw.IMAGE, on = lit) { a.quietly("keyboard like my wallpaper") }
    T("Moving", size = 13f, weight = 600, color = Ink.dim)
    Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        for ((m, n) in MOVES) Btn(m.replaceFirstChar(Char::uppercase), kind = if (l.mode == n) Kind.STRONG else Kind.OUTLINE, height = 40.dp, on = lit) { a.quietly("keyboard $m") }
    }
    T("Brightness", size = 13f, weight = 600, color = Ink.dim)
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
        for (n in listOf(25, 50, 75, 100)) Btn(if (n == 100) "Full" else "$n%", Modifier.weight(1f), if (l.bright == n) Kind.STRONG else Kind.SOLID, height = 40.dp, on = lit) { a.quietly("keyboard brightness $n") }
    }
    Btn("My old lights back", Modifier.fillMaxWidth(), Kind.OUTLINE, Draw.AGAIN, on = lit) { a.quietly("keyboard lights normal") }
}

@Composable
private fun Mouse(l: Lamps, live: Boolean, lit: Boolean, a: Acts) = Part("Mouse", 2) {
    if (l.asks) {
        T("Allow it once: run this in LinkAgent's folder on the laptop, then plug the mouse out and in.", size = 14f, color = Ink.dim)
        T(MOUSE_RULE, size = 13f, color = Ink.soft)
        return@Part
    }
    DotSlider("Light", Draw.SUN, l.mouse, if (lit) "" else "off now", off = !lit) { n, last -> if (last && lit) a.quietly("mouse light $n") }
    T("Pointer speed, in dpi", size = 13f, weight = 600, color = Ink.dim)
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
        for (n in SPEEDS) {
            val on = l.dpi == n
            val back by animateColorAsState(if (on) Ink.accent else Ink.button, label = "dpi")
            Box(Modifier.weight(1f).height(40.dp).background(back, RoundedCornerShape(14.dp)).press("$n dpi", RoundedCornerShape(14.dp), live) { a.quietly("mouse dpi $n") }, Alignment.Center) { T("$n", size = 14f, weight = 600, color = if (on) Ink.ink else Ink.text, lines = 1) }
        }
    }
    if (l.dpi != null && l.dpi !in SPEEDS) T("Now ${l.dpi}", size = 13f, color = Ink.dim)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) { T("Stay lit in lights out", size = 15f, weight = 600); T("So that you find it in the dark", size = 13f, color = Ink.dim) }
        Switch(l.mouseStays, "Stay lit in lights out") { a.quietly(if (it) "keep the mouse lit when lights out" else "mouse dark when lights out") }
    }
}
