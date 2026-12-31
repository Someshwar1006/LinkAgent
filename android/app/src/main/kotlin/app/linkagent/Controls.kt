package app.linkagent

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.runtime.mutableStateOf
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.dp
import androidx.compose.animation.expandVertically
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.core.spring
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import kotlin.math.abs

private val WARM = Color(0xFFFFB87A)
private val HOT = Color(0xFFFF7A6B)

/** Calm at 45 degrees, glowing at 90. */
fun heat(c: Int?): Color = when {
    c == null || c <= 55 -> Ink.accent
    c <= 75 -> lerp(Ink.accent, WARM, (c - 55) / 20f)
    else -> lerp(WARM, HOT, ((c - 75) / 15f).coerceAtMost(1f))
}

/** The laptop: how it is, what plays there, and everything that can be done with it. */
@Composable
fun ControlsPage(t: Talk, v: View, a: Acts) = LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(20.dp, 0.dp, 20.dp, 24.dp), verticalArrangement = Arrangement.spacedBy(22.dp)) {
    // What is out of sight does not exist, so it costs nothing.
    val m = t.laptop
    item("head") { Head(m.name.ifEmpty { "Laptop" }, if (t.here) "Changes show there right away." else wayText(t).first) }
    m.vitals?.let { item("body") { Box(Modifier.rise(0)) { Body(t, v, a, it) } } }
    if (m.players.isNotEmpty()) item("plays") { Column(Modifier.rise(1), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Playing(m.players[0], a)
        for (p in m.players.drop(1)) Beside(p, a)
    } }
    val loud = m.players.filter { it.volume != null }
    item("loud") { Column(Modifier.rise(2), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        DotSlider("Volume", Draw.VOLUME, m.volume, if (m.muted) "muted" else if ((m.volume ?: 0) > 100) "boosted" else "", off = m.muted, most = 150) { n, last -> if (!last) a.quietly("volume $n") }
        for (p in loud) SmallSlider(p.name, p.volume!!, p.muted, { a.quietly(if (p.muted) "unmute ${p.name}" else "mute ${p.name}") }) { n, last -> if (!last) a.quietly("${p.name} volume $n") }
    } }
    item("bright") { DotSlider("Brightness", Draw.SUN, m.brightness) { n, last -> if (last) a.quietly("brightness ${n.coerceAtLeast(5)}") } }
    item("tiles") { Tiles(t, v, a) }
    item("deck") { Deck(t, v, a) }
}

/** The laptop's own state, and in the middle what matters most right now. */
@Composable
private fun Body(t: Talk, v: View, a: Acts, x: Vitals) {
    val m = t.laptop
    Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(26.dp)).background(Ink.card).border(1.dp, Ink.hair, RoundedCornerShape(26.dp))) {
        Column(Modifier.fillMaxWidth().padding(20.dp, 18.dp), Arrangement.spacedBy(18.dp)) {
            Row(verticalAlignment = Alignment.Bottom) {
                Column(Modifier.weight(1f), Arrangement.spacedBy(10.dp)) {
                    T("Processor", size = 13f, weight = 600, color = Ink.soft)
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.Bottom) {
                        if (x.cpu != null) { Digits("${x.cpu}", 6.dp); T("°C", size = 18f, weight = 600, color = Ink.soft) } else T("No sensor", weight = 600)
                    }
                }
                if (m.battery != null) Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    T(if (m.charging) "Charging" else "Battery", size = 13f, weight = 600, color = Ink.soft)
                    Percent(m.battery.toFloat(), 6.dp, color = if (m.battery <= 15 && !m.charging) HOT else Ink.text)
                }
            }
            Now(t, v, a)
            Rule()
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Gauge("CPU", x.load?.toFloat() ?: 0f, x.load?.let { "$it%" } ?: "", Ink.accent)
                for ((name, used, of) in listOf(Triple("RAM", x.memory, x.of), Triple("VRAM", x.video, x.videoOf), Triple("Swap", x.swap, x.swapOf)))
                    if (of > 0) Gauge(name, used * 100f / of, "%.1f of %.0f GB".format(used / 1024f, of / 1024f), Ink.accent)
            }
            Health(x)
        }
    }
}

fun long(s: Long) = when { s < 3600 -> "${s / 60} min"; s < 86_400 -> "${s / 3600} h ${s / 60 % 60} min"; else -> "${s / 86_400} days" }

@Composable
private fun Gauge(name: String, value: Float, text: String, color: Color) = Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
    T(name, Modifier.widthIn(min = 48.dp), size = 14f, weight = 600)
    val v by animateFloatAsState(value.coerceIn(0f, 100f), spring(stiffness = 90f), label = "gauge")
    Canvas(Modifier.weight(1f).height(8.dp)) {
        val n = 28
        val cell = size.width / n
        for (i in 0 until n) drawCircle(lerp(Ink.line, color, (v / 100 * n - i).coerceIn(0f, 1f)), cell * 0.33f, Offset((i + 0.5f) * cell, size.height / 2))
    }
    // As wide as the widest, so that the rows end in one line.
    T(text, Modifier.widthIn(min = 88.dp), size = 13.5f, weight = 600, color = Ink.soft, lines = 1)
}

private class Tile(val name: String, val sub: String, val icon: String, val on: Boolean = false, val color: Color = Ink.accent, val act: () -> Unit, val light: (Int, Int, Float) -> Float)

private const val COLS = 21
private const val ROWS = 9

/** The big things, each with a small moving picture of what it does. */
@Composable
private fun Tiles(t: Talk, v: View, a: Acts) {
    val m = t.laptop
    val near = t.way == Way.LOCAL && t.via != Via.BLUE
    val some = t.auto.count { it.on }
    val l = listOf(
        // From far away there are only single pictures.
        Tile("Screen", if (near) "Live, touch works too" else "A picture of it", Draw.SCREEN, color = Ink.accent, act = { v.page = if (near) Page.LIVE else Page.SCREEN }) { x, y, now -> Pics.screen(x, y, now, COLS, ROWS) },
        Tile("Touchpad", "Mouse, keys and slides", Draw.MOUSE, color = Color(0xFFF0A6CA), act = { v.page = Page.PAD }) { x, y, now -> Pics.touch(x, y, now, COLS, ROWS) },
        Tile("Soundbridge", when (Share.way) { Sound.HERE -> "Laptop to phone"; Sound.THERE -> "Phone to laptop"; else -> "Hear one on the other" }, Draw.HEAD, Share.way != Sound.NONE, Color(0xFFFFB87A), { v.page = Page.SOUND }) { x, y, now -> Pics.bars(x, y, now, COLS, ROWS) },
        Tile("Files", "Browse, get, open", Draw.FOLDER, color = Color(0xFF8FD9C4), act = { v.page = Page.FILES }) { x, y, now -> Pics.files(x, y, now, COLS, ROWS) },
        Tile("Quiet", if (m.quiet) "Nothing disturbs you" else "Off", Draw.QUIET, m.quiet, Color(0xFF93B4FF), { a.quietly(if (m.quiet) "do not disturb off" else "do not disturb") }) { x, y, now -> Pics.night(x, y, now, COLS, ROWS) },
        Tile("By itself", if (t.auto.isEmpty()) "What it does unasked" else "$some of ${t.auto.size} on", Draw.SPARK, color = Color(0xFFF2D27E), act = { v.page = Page.AUTO }) { x, y, now -> Pics.sparks(x, y, now, COLS, ROWS) },
    )
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        l.chunked(2).forEachIndexed { i, r -> Row(Modifier.rise(3 + i), horizontalArrangement = Arrangement.spacedBy(12.dp)) { for (x in r) Big(x, Modifier.weight(1f)) } }
        Dark(m.lights, null, 6, a)
        AnimatedVisibility(m.lights?.any == true, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
            val k = m.lights
            Big(Tile(if (k?.keyboard != true) "Mouse" else if (k.mouse != null || k.asks) "Keyboard and mouse" else "Keyboard", "Colours, effects, and progress in the dark", Draw.KEYS, color = Color(0xFF7DE8A0), act = { v.page = Page.LAMPS }) { x, y, now -> Lamp.fill(x, y, now, 45) }, Modifier, 45)
        }
        Big(Tile("Cinema", if (near) "The laptop's videos, played here" else "At home, the laptop's videos play here", Draw.FILM, color = Color(0xFFFF9E9E), act = { v.page = Page.CINEMA }) { x, y, now -> Pics.reel(x, y, now, 45, ROWS) }, Modifier.rise(6), 45)
        Big(Tile("Kernel log", "What dmesg says, problems first", Draw.TERM, color = Color(0xFF9BE08A), act = { v.page = Page.KERNEL }) { x, y, now -> typing(x, y, now) }, Modifier.rise(7), 45)
    }
}

/** Lines that scroll by, one of them a warning. */
private fun typing(x: Int, y: Int, now: Float): Float {
    if (y % 2 == 1) return 0f
    val line = y / 2 + (now * 0.9f).toInt()
    val end = 12 + line * 37 % 26
    val typed = if (y >= ROWS - 1) (now * 0.9f % 1f) * end else end.toFloat()
    return if (x in 2..5) 0.75f else if (x in 7..end && x <= typed && (x + line * 5) % 9 != 0) (if (line % 7 == 3) 0.95f else 0.32f) else 0f
}

/** Lights out. Held down it offers to leave out even what the keyboard tells. [show] is for the drawings. */
@Composable
internal fun Dark(l: Lamps?, show: Boolean?, order: Int, a: Acts) {
    var open by remember { mutableStateOf(show == true) }
    val out = l?.out == true; val total = l?.total == true
    val shut = remember { Animatable(if (total) 1f else 0f) }
    LaunchedEffect(total) { if (total) { shut.snapTo(0f); shut.animateTo(1f, tween(1600, easing = FastOutSlowInEasing)) } else shut.snapTo(0f) }
    val violet = Color(0xFFB9A7F5)
    Column(Modifier.rise(order)) {
        Big(Tile(if (total) "No lights at all" else "Lights out", if (out) "Tap to light everything up" else "Tap for dark, hold for no lights at all", Draw.MOON, out, violet, { open = false; a.quietly(if (out) "lights on" else "lights out") }) { x, y, now ->
            if (total) Pics.last(x, y, now, 45, ROWS, shut.value) else if (out) Pics.night(x, y, now, 45, ROWS) else Lamp.keys(x, y, now)
        }, columns = 45, hold = { open = !open })
        AnimatedVisibility(open, enter = expandVertically(spring(0.72f, 320f)) + fadeIn(), exit = shrinkVertically() + fadeOut()) {
            Row(Modifier.padding(top = 12.dp), Arrangement.spacedBy(12.dp)) {
                Big(Tile("Lights out", "Progress and heat stay", Draw.MOON, out && !total, violet, { open = false; a.quietly("lights out") }) { x, y, now -> Pics.night(x, y, now, COLS, ROWS) }, Modifier.weight(1f).animateEnterExit(slideInHorizontally(spring(0.7f, 300f)) { -it / 2 }, fadeOut()))
                Big(Tile("No lights at all", "Really nothing", Draw.MOON, total, Color(0xFFFFB87A), { open = false; a.quietly("no lights at all") }) { x, y, now -> Pics.lasts(x, y, now, COLS, ROWS) }, Modifier.weight(1f).animateEnterExit(slideInHorizontally(spring(0.7f, 300f)) { it / 2 }, fadeOut()))
            }
        }
    }
}

@Composable
private fun Big(x: Tile, m: Modifier = Modifier, columns: Int = COLS, hold: (() -> Unit)? = null) {
    val on by animateFloatAsState(if (x.on) 1f else 0f, tween(300), label = "on")
    val shape = RoundedCornerShape(24.dp)
    Column(m.background(lerp(Ink.card, Ink.button, on), shape).border(1.dp, lerp(Ink.hair, x.color, on), shape).press(x.name, shape, held = if (hold != null) "More" else null, hold = hold, act = x.act).padding(14.dp, 16.dp, 14.dp, 14.dp), Arrangement.spacedBy(14.dp)) {
        Field(columns, ROWS, color = x.color, unlit = lerp(Ink.unlit, Ink.line, on), light = x.light)
        Column {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) { Icon(x.icon, color = x.color, size = 18.dp); T(x.name, size = 16f, weight = 650, lines = 1) }
            T(x.sub, size = 13f, color = Ink.dim, lines = 1)
        }
    }
}

/** Sound that crosses over. One switch for each direction, and never both, because that would echo. */
@Composable
fun SoundPage(t: Talk, v: View, a: Acts) = Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).statusBarsPadding().navigationBarsPadding().padding(20.dp, 0.dp, 20.dp, 24.dp), Arrangement.spacedBy(20.dp)) {
    val c = LocalContext.current
    LaunchedEffect(t.laptop.headphones) { Share.look(c) }
    val way = Share.way
    Row(Modifier.graphicsLayer { translationX = -14.dp.toPx() }) {
        Head("Soundbridge", when (way) {
            Sound.HERE -> "The laptop plays on ${Share.name.ifEmpty { "this phone" }}."
            Sound.THERE -> "This phone plays on ${t.laptop.headphones.ifEmpty { "the laptop" }}."
            Sound.NONE -> "Carry sound from one to the other."
        }) { v.page = Page.MAIN }
    }
    // The direction stays on screen while the sound fades out.
    var last by remember { mutableIntStateOf(1) }
    if (way != Sound.NONE) last = if (way == Sound.HERE) 1 else -1
    val flow by animateFloatAsState(if (way == Sound.NONE) 0f else 1f, tween(700), label = "flow")
    val color by animateColorAsState(if (last > 0) Ink.accent else WARM, tween(500), label = "color")
    Column(Modifier.fillMaxWidth().background(Ink.card, RoundedCornerShape(28.dp)).border(1.dp, Ink.hair, RoundedCornerShape(28.dp)).padding(16.dp, 24.dp, 16.dp, 16.dp), Arrangement.spacedBy(14.dp)) {
        Bridge(Modifier, last, flow, true, colour = color)
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) { T("Laptop", Modifier.padding(start = 24.dp), size = 13f, weight = 600, color = Ink.soft); T("Phone", Modifier.padding(end = 6.dp), size = 13f, weight = 600, color = Ink.soft) }
    }
    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Max), Arrangement.spacedBy(12.dp)) {
        Direction("Laptop to phone", "Films and music in your headphones", Draw.LAPTOP, Draw.PHONE, way == Sound.HERE, Ink.accent, Modifier.weight(1f).fillMaxHeight()) { a.sound(if (way == Sound.HERE) Sound.NONE else Sound.HERE) }
        Direction("Phone to laptop", "This phone out of the laptop's speakers", Draw.PHONE, Draw.LAPTOP, way == Sound.THERE, WARM, Modifier.weight(1f).fillMaxHeight()) { a.sound(if (way == Sound.THERE) Sound.NONE else Sound.THERE) }
    }
    AnimatedVisibility(way != Sound.NONE, enter = expandVertically(spring(0.8f, 300f)) + fadeIn(), exit = shrinkVertically() + fadeOut()) {
        Column(verticalArrangement = Arrangement.spacedBy(18.dp)) {
            var mix by remember { mutableIntStateOf((Share.gain * 100).toInt()) }
            val here = way != Sound.THERE
            DotSlider("Laptop", Draw.LAPTOP, if (here) mix else t.laptop.volume, most = if (here) 100 else 150) { n, end -> if (!end) { if (here) mix = n; Share.laptopLevel(c, n, a) } }
            DotSlider("Phone", Draw.PHONE, Share.phone.toInt(), warm = true) { n, end -> if (!end) Share.phoneLevel(c, n) }
        }
    }
    Btn("Sound back to this phone", Modifier.fillMaxWidth(), Kind.OUTLINE, Draw.PHONE) { a.soundBack() }
    BlueCard(a)
    Rule()
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) { T("Start with my headphones", size = 15f, weight = 600); T("Laptop to phone, as soon as they connect at home", size = 13f, color = Ink.dim) }
        Switch(Share.auto, "Start with my headphones") { a.share(it) }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) { T("Pause music for calls", size = 15f, weight = 600); T("The laptop goes on when the call is over", size = 13f, color = Ink.dim) }
        Switch(Share.pause, "Pause music for calls") { Share.setPause(c, it) }
    }
    Btn(if (SoundService.on && !Share.toLaptop) "Turn the microphone off" else "Use this phone as a microphone", Modifier.fillMaxWidth(), Kind.OUTLINE, Draw.MIC) { a.mic() }
}

@Composable
private fun Direction(name: String, text: String, from: String, to: String, on: Boolean, color: Color, m: Modifier, act: () -> Unit) {
    val k by animateFloatAsState(if (on) 1f else 0f, spring(0.7f, 260f), label = "way")
    val shape = RoundedCornerShape(24.dp)
    val ink = lerp(Ink.text, Ink.ink, k.coerceIn(0f, 1f))
    val now = ticks(on)
    Column(m.graphicsLayer { scaleX = 1f + 0.015f * k; scaleY = scaleX }.background(lerp(Ink.card, color, k.coerceIn(0f, 1f)), shape).border(1.dp, lerp(Ink.line, color, k.coerceIn(0f, 1f)), shape).press(name + if (on) ", on" else ", off", shape, act = act).padding(16.dp), Arrangement.spacedBy(12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(from, color = ink, size = 26.dp)
            // Dots walk from one to the other while it is on.
            Canvas(Modifier.weight(1f).height(26.dp).padding(horizontal = 6.dp)) {
                for (i in 0 until 5) {
                    val at = ((i + if (on) now.value * 1.6f else 0f) % 5f) / 5f
                    drawCircle(ink.copy(alpha = if (on) (1f - abs(at - 0.5f) * 1.6f).coerceIn(0.1f, 1f) else 0.35f), 2.4.dp.toPx(), Offset(size.width * (at + 0.1f), size.height / 2))
                }
            }
            Icon(to, color = ink, size = 26.dp)
        }
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) { T(name, size = 16f, weight = 650, color = ink); T(if (on) "Playing. Tap to stop." else text, size = 13f, color = lerp(Ink.dim, Ink.ink, k.coerceIn(0f, 1f))) }
    }
}
