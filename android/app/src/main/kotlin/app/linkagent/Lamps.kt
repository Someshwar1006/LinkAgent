package app.linkagent

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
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
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.abs
import kotlin.math.sin

/** Whether the laptop's screens, keyboard and mouse are dark, or only the keyboard and the mouse, and how the two are set.
 *  [mouse] is its light out of a hundred, or null without one. Colours are plain numbers; [barColour] null is a rainbow. */
data class Lamps(
    val out: Boolean = false, val dark: Boolean = false, val keyboard: Boolean = false, val mode: Int = 0, val colour: Int? = null, val bright: Int = 0,
    val mouse: Int? = null, val dpi: Int? = null, val asks: Boolean = false,
    val bar: Boolean = true, val barColour: Int? = 0x00FF00, val barStyle: String = "fill", val mouseStays: Boolean = false,
    val heat: Boolean = false, val limits: List<Int> = emptyList(), val signals: List<Sign> = emptyList(), val mouseTells: Boolean = false, val glow: Int = 0, val keys: String = "",
) {
    /** The colour of the key at this place. */
    fun at(slot: Int) = keys.takeIf { it.length >= slot * 6 + 6 }?.substring(slot * 6, slot * 6 + 6)?.toIntOrNull(16)

    /** One of the two is plugged in. Without them their page is not there either. */
    val any get() = keyboard || mouse != null || asks
}

/** One thing the dark keyboard can tell. */
data class Sign(val what: String, val on: Boolean, val colour: Int)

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
/** Where the number pad begins, and what is before it. */
private const val PAD = 18.4f
private const val MAIN = 18.25f / WIDE

/** For each key above, the number that the keyboard itself has for it, and what is written on it. */
private val COLUMNS = listOf((0..15).toList(), (0..20).toList(), (0..19).toList(), (0..11) + 13 + (17..20), listOf(0) + (2..11) + 13 + 15 + (17..20), listOf(0, 1, 2, 6) + (10..16) + 18 + 19)
private val LABELS = listOf(
    "esc F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 prt scr pau", "` 1 2 3 4 5 6 7 8 9 0 - = \u232B ins hom pg\u2191 num / * \u2212", "tab Q W E R T Y U I O P [ ] \\ del end pg\u2193 7 8 9",
    "caps A S D F G H J K L ; ' enter 4 5 6 +", "shift Z X C V B N M , . / shift \u2191 1 2 3 ent", "ctrl win alt space alt fn \u2261 ctrl \u2190 \u2193 \u2192 0 .",
).map { it.split(' ') }

private class Cap(val slot: Int, val label: String, val x: Float, val row: Int, val wide: Float)
private val CAPS = BOARD.flatMapIndexed { r, l -> l.mapIndexed { i, (x, w) -> Cap(r * 21 + COLUMNS[r][i], LABELS[r][i], x, r, w) } }

/** From blue over purple to red, as the laptop does it. */
private fun warm(x: Float) = Color(kotlin.math.sqrt(x), 0f, kotlin.math.sqrt(1 - x))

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
                    Painting(l, lit, a)
                    Colours(l, lit, a)
                    Progress(l, live, a)
                    Heat(l, live, a)
                    Signs(l, live, a)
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
private fun Progress(l: Lamps, live: Boolean, a: Acts) = Part("Progress in the dark", 2, "In lights out the keys fill up while something runs", { Switch(l.bar, "Progress in the dark") { a.quietly("keyboard progress ${if (it) "on" else "off"}") } }) {
    Board { r, x, now ->
        val p = (now * 0.14f % 1.25f).coerceAtMost(1f)
        val numbers = x * WIDE > PAD && r > 0
        val at = if (l.heat) (x / MAIN).coerceAtMost(1f) else x
        if (l.heat && numbers) warm(0.4f + 0.4f * sin(now * 0.5f))
        else if (l.bar && reached(l.barStyle, r, at, p)) l.barColour?.let(::paint) ?: rainbow(at) else null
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

/** The keys to paint with a finger. What is painted shows at once; the laptop hears of it when the finger is lifted. */
@Composable
private fun Painting(l: Lamps, lit: Boolean, a: Acts) = Part("Paint your keys", 0, if (lit) "Slide over the keys. What you paint appears on the real ones" else "Switch the lights on to paint") {
    var hue by remember { mutableFloatStateOf(0.6f) }
    var pale by remember { mutableFloatStateOf(0f) }
    var fixed by remember { mutableStateOf<Int?>(null) }
    var side by remember { mutableStateOf(false) }
    val mine = remember(l.keys) { mutableStateMapOf<Int, Int>() }
    val brush = fixed ?: (Color.hsv(hue * 360f, 1f - pale, 1f).toArgb() and 0xFFFFFF)
    fun send(slots: Collection<Int>) { if (slots.isNotEmpty()) a.quietly("paint keys ${slots.sorted().joinToString(" ")} #%06x".format(brush)) }
    fun fill(slots: Collection<Int>) { slots.forEach { mine[it] = brush }; send(slots) }
    val now by rememberUpdatedState(brush)
    val done by rememberUpdatedState<(Collection<Int>) -> Unit> { send(it) }

    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
        Btn("Letters", Modifier.weight(1f), if (!side) Kind.STRONG else Kind.SOLID, height = 40.dp) { side = false }
        Btn("Right side", Modifier.weight(1f), if (side) Kind.STRONG else Kind.SOLID, height = 40.dp) { side = true }
    }
    AnimatedContent(side, transitionSpec = { (slideInHorizontally { if (targetState) it / 3 else -it / 3 } + fadeIn()) togetherWith (slideOutHorizontally { if (targetState) -it / 3 else it / 3 } + fadeOut()) }, label = "keys") { right ->
        val caps = remember(right) { CAPS.filter { (it.x >= 15.2f) == right } }
        val from = if (right) 15.25f else 0f; val wide = if (right) WIDE - 15.25f else 15f
        val tall = if (right) 0.62f else 1.28f
        val ink = rememberTextMeasurer(120)
        Canvas(Modifier.fillMaxWidth().aspectRatio(wide / (6.4f * tall)).pointerInput(right, lit) {
            if (!lit) return@pointerInput
            awaitEachGesture {
                val touched = LinkedHashSet<Int>()
                fun at(p: Offset) {
                    val u = size.width / wide
                    val c = caps.find { p.x >= (it.x - from) * u && p.x < (it.x - from + it.wide) * u && p.y >= (it.row + if (it.row > 0) 0.4f else 0f) * u * tall && p.y < (it.row + 1 + if (it.row > 0) 0.4f else 0f) * u * tall } ?: return
                    if (touched.add(c.slot)) mine[c.slot] = now
                }
                // The page must not scroll away under the painting finger.
                val first = awaitFirstDown(); first.consume(); at(first.position)
                while (true) {
                    val e = awaitPointerEvent()
                    e.changes.forEach { if (it.pressed) at(it.position); it.consume() }
                    if (e.changes.none { it.pressed }) break
                }
                done(touched)
            }
        }) {
            val u = size.width / wide; val h = u * tall
            for (k in caps) {
                val c = mine[k.slot] ?: if (l.mode == 16) l.at(k.slot) else null
                val on = lit && c != null && c != 0
                val key = if (on) paint(c!!) else Ink.unlit
                val o = Offset((k.x - from) * u + u * 0.05f, (k.row + if (k.row > 0) 0.4f else 0f) * h + h * 0.05f); val s = Size((k.wide - 0.1f) * u, h * 0.9f)
                if (on) drawRoundRect(key.copy(alpha = 0.25f), o - Offset(u * 0.1f, u * 0.1f), Size(s.width + u * 0.2f, s.height + u * 0.2f), CornerRadius(u * 0.3f))
                drawRoundRect(key, o, s, CornerRadius(u * 0.2f))
                val t = ink.measure(k.label, TextStyle(if (on && key.luminance() > 0.35f) Ink.ink else Ink.text, if (right) 13.sp else if (k.label.length > 2) 7.5.sp else 10.sp, FontWeight(600), fontFamily = Face), maxLines = 1, softWrap = false)
                drawText(t, topLeft = Offset(o.x + (s.width - t.size.width) / 2, o.y + (s.height - t.size.height) / 2))
            }
        }
    }
    Slide("Colour", hue, List(13) { Color.hsv(it * 30f % 360f, 1f, 1f) }) { hue = it; fixed = null }
    Slide("Paler", pale, listOf(Color.hsv(hue * 360f, 1f, 1f), Color.White)) { pale = it; fixed = null }
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        val shown by animateColorAsState(if (brush == 0) Ink.unlit else paint(brush), label = "brush")
        Box(Modifier.size(40.dp).background(shown, CircleShape).border(2.dp, Ink.text, CircleShape))
        Btn("Eraser", Modifier.weight(1f), if (fixed == 0) Kind.STRONG else Kind.SOLID, height = 40.dp, on = lit) { fixed = if (fixed == 0) null else 0 }
        Btn("All keys", Modifier.weight(1f), height = 40.dp, on = lit) { fill(CAPS.map { it.slot }) }
    }
    Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        for ((name, l2) in GROUPS) Btn(name, kind = Kind.OUTLINE, height = 40.dp, on = lit) { fill(l2) }
    }
}

private val GROUPS = listOf("WASD" to listOf(44, 64, 65, 66), "Arrows" to listOf(99, 119, 120, 121), "F keys" to (1..12).toList(), "Numbers" to (22..31).toList(), "Number pad" to CAPS.filter { it.x > PAD && it.row > 0 }.map { it.slot }, "Space" to listOf(111))

/** A bar of colours to choose one from. */
@Composable
private fun Slide(name: String, at: Float, colours: List<Color>, set: (Float) -> Unit) {
    val put by rememberUpdatedState(set)
    Canvas(Modifier.fillMaxWidth().height(34.dp).semantics { contentDescription = name }.pointerInput(Unit) {
        awaitEachGesture {
            fun go(p: Offset) = put(((p.x - size.height / 2f) / (size.width - size.height)).coerceIn(0f, 1f))
            val first = awaitFirstDown(); first.consume(); go(first.position)
            while (true) {
                val e = awaitPointerEvent()
                e.changes.forEach { if (it.pressed) go(it.position); it.consume() }
                if (e.changes.none { it.pressed }) break
            }
        }
    }) {
        val r = size.height / 2
        drawRoundRect(Brush.horizontalGradient(colours, r, size.width - r), Offset(0f, r * 0.4f), Size(size.width, r * 1.2f), CornerRadius(r))
        val x = r + at * (size.width - 2 * r)
        drawCircle(Ink.back, r, Offset(x, r)); drawCircle(Ink.text, r * 0.86f, Offset(x, r))
        val i = at * (colours.size - 1)
        drawCircle(lerp(colours[i.toInt()], colours[(i.toInt() + 1).coerceAtMost(colours.size - 1)], i % 1f), r * 0.62f, Offset(x, r))
    }
}

private val PARTS = listOf(Triple("Graphics card", "gpu", " °C"), Triple("SSD", "ssd", " °C"), Triple("Memory", "ram", "%"))

/** The number pad as a thermometer. */
@Composable
private fun Heat(l: Lamps, live: Boolean, a: Acts) = Part("Heat on the number pad", 3, "In lights out: blue is cool, purple is warm, pure red is over a limit", { Switch(l.heat, "Heat on the number pad") { a.quietly("keyboard heat ${if (it) "on" else "off"}") } }) {
    Box(Modifier.fillMaxWidth().height(14.dp).background(Brush.horizontalGradient(List(6) { warm(it / 5f) }), CircleShape))
    AnimatedVisibility(l.heat) {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            PARTS.forEachIndexed { i, (name, id, unit) ->
                val n = l.limits.getOrNull(i) ?: return@forEachIndexed
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    T(name, Modifier.weight(1f), size = 15f)
                    Btn("\u2212", Modifier.width(48.dp), height = 40.dp, on = live && n > 40) { a.quietly("keyboard heat limit $id ${n - 1}") }
                    T("$n$unit", Modifier.width(58.dp), size = 15f, weight = 600, align = TextAlign.Center, lines = 1)
                    Btn("+", Modifier.width(48.dp), height = 40.dp, on = live && n < 110) { a.quietly("keyboard heat limit $id ${n + 1}") }
                }
            }
        }
    }
}

private val SIGNS = mapOf("call" to "Your phone rings", "failed" to "Something failed", "claude" to "Claude or an agent writes", "message" to "Somebody messaged you", "done" to "Something finished")

/** What else the dark keyboard tells, all keys in one colour. */
@Composable
private fun Signs(l: Lamps, live: Boolean, a: Acts) = Part("Signals in the dark", 4, "In lights out all keys glow in one colour. The upper ones win") {
    var open by remember { mutableStateOf("") }
    for (s in l.signals) {
        val name = SIGNS[s.what] ?: continue
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                val glow by animateFloatAsState(if (s.on) 1f else 0.35f, label = "sign")
                Box(Modifier.size(34.dp).border(2.dp, if (open == s.what) Ink.text else Ink.line, CircleShape).padding(5.dp).background(paint(s.colour).copy(alpha = glow), CircleShape).press("Colour for $name", CircleShape, live) { open = if (open == s.what) "" else s.what })
                T(name, Modifier.weight(1f), size = 15f, color = if (s.on) Ink.text else Ink.dim)
                Switch(s.on, name) { a.quietly("keyboard signal ${s.what} ${if (it) "on" else "off"}") }
            }
            AnimatedVisibility(open == s.what) { Pots(s.colour, null, live) { a.quietly("keyboard signal ${s.what} $it") } }
        }
    }
    if (l.mouse != null) Row(verticalAlignment = Alignment.CenterVertically) {
        T("The mouse glows with them", Modifier.weight(1f).padding(end = 12.dp), size = 15f)
        Switch(l.mouseTells, "The mouse glows with them") { a.quietly("keyboard signal mouse ${if (it) "on" else "off"}") }
    }
    T("How bright in the dark", size = 13f, weight = 600, color = Ink.dim)
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
        for (n in listOf(25, 50, 75, 100)) Btn(if (n == 100) "Full" else "$n%", Modifier.weight(1f), if (l.glow == n) Kind.STRONG else Kind.SOLID, height = 40.dp, on = live) { a.quietly("keyboard signal brightness $n") }
    }
    Btn("Show me", Modifier.fillMaxWidth(), Kind.STRONG, Draw.KEYS, on = live && !l.dark) { a.quietly("show keyboard signals") }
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
private fun Mouse(l: Lamps, live: Boolean, lit: Boolean, a: Acts) = Part("Mouse", 5) {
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
