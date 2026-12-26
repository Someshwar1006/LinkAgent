package app.linkagent

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.sin

/** Whoever writes in the conversation has a colour of their own, the same everywhere. */
object Who {
    val PC = Color(0xFF7FD3E6)
    private val known = listOf("claude" to Color(0xFFF0925F), "gemini" to Color(0xFF8AB4FF), "codex" to Color(0xFF7FD6B5), "chatgpt" to Color(0xFF7FD6B5), "copilot" to Color(0xFFD58BF0), "laptop" to PC)
    private val more = listOf(0xFFF0A6CA, 0xFFF2D27E, 0xFF93B4FF, 0xFF9BE08A, 0xFFFF9E9E, 0xFF6FE0D2, 0xFFD6B3FF)
    fun colour(name: String): Color = if (name.isEmpty()) Ink.accent else known.firstOrNull { name.lowercase().startsWith(it.first) }?.second ?: Color(more[(name.lowercase().hashCode() and 0x7fffffff) % more.size])
}

/** The sign of a program that writes here: a burst of dots that opens when it has something to say. */
@Composable
fun Mark(color: Color, m: Modifier = Modifier, live: Boolean = false) {
    val open = remember { Animatable(if (live) 0f else 1f) }
    LaunchedEffect(Unit) { open.animateTo(1f, spring(0.5f, 120f)) }
    Canvas(m) {
        val k = open.value
        val r = size.minDimension / 2
        for (i in 0 until 10) {
            val a = (i / 10f * 2 * PI).toFloat() + (1 - k) * 2.4f
            for (d in 1..3) drawCircle(color.copy(alpha = (0.4f + 0.2f * d).coerceAtMost(1f)), r * (0.14f - 0.02f * d) * k.coerceAtLeast(0f), center + Offset(cos(a), sin(a)) * (r * 0.29f * d * k * (if (i % 2 == 0) 1f else 0.84f)))
        }
        drawCircle(color, r * 0.15f)
    }
}

/** Tells whether any of it can be seen, so that nothing moves for nobody. */
fun Modifier.seen(set: (Boolean) -> Unit): Modifier = onGloballyPositioned { set(it.boundsInWindow().height > 1f) }

private fun glow(d: Float, width: Float) = exp(-(d * d) / (width * width))

/** Small pictures of nine by nine dots. */
private object Glyph {
    val LOCK = of("..#####..", "..#...#..", "..#...#..", ".#######.", ".#######.", ".###.###.", ".###.###.", ".#######.", ".........")
    val MOON = of("...###...", "..##.....", ".##......", ".##......", ".##....#.", ".###..##.", "..#####..", "...###...", ".........")
    val MUTE = of(".........", "...#.....", "..##.#.#.", "####..#..", "####..#..", "..##.#.#.", "...#.....", ".........", ".........")
    val LOUD = of(".........", "...#...#.", "..##.#..#", "####..#.#", "####..#.#", "..##.#..#", "...#...#.", ".........", ".........")
    val BELL = of("....#....", "...###...", "..#####..", "..#####..", "..#####..", ".#######.", ".........", "....#....", ".........")
    val CLIP = of("...###...", ".###.###.", ".#.....#.", ".#.###.#.", ".#.....#.", ".#.###.#.", ".#.....#.", ".#######.", ".........")
    val FIND = of("..###....", ".#...#...", ".#...#...", ".#...#...", "..###....", ".....#...", "......#..", ".......#.", ".........")
    val SUN = of("....#....", ".#.....#.", "...###...", "..#####..", "#.#####.#", "..#####..", "...###...", ".#.....#.", "....#....")
    val TURN = of("....####.", "....#..#.", "..#.#..#.", "..##...#.", "####...#.", "..##...#.", "..#.#..#.", "....#..#.", "....####.")
    val SPOT = of("..#####..", ".#.....#.", "#..###..#", "..#...#..", "....#....", "...###...", "....#....", ".........", ".........")
    val GAME = of("..#...#..", "...#.#...", "..#####..", ".##.#.##.", "#########", "#.#####.#", "#.#...#.#", "...#.#...", ".........")
    val TICK = of(".........", ".......#.", "......##.", ".#...##..", ".##.##...", "..###....", "...#.....", ".........", ".........")
    val CHIP = of("..#.#.#..", ".#######.", ".#.....#.", "##.###.##", ".#.###.#.", "##.###.##", ".#.....#.", ".#######.", "..#.#.#..")
    private fun of(vararg l: String) = BooleanArray(81) { l[it / 9][it % 9] == '#' }
}

private class Quick(val name: String, val glyph: BooleanArray, val color: Color, val act: () -> Unit)

/** What takes one tap. A light runs over all of it, and what is touched sends out a ring and turns into a tick. */
@Composable
fun Deck(t: Talk, v: View, a: Acts) {
    val m = t.laptop
    fun say(s: String) = { a.say(s); v.tab = Tab.CHAT }
    val l = listOf(
        Quick("Lock", Glyph.LOCK, Color(0xFFB9A7F5)) { a.quietly("lock") }, Quick("Sleep", Glyph.MOON, Color(0xFF93B4FF), say("sleep")),
        Quick(if (m.muted) "Unmute" else "Mute", if (m.muted) Glyph.LOUD else Glyph.MUTE, Color(0xFF7FD3E6)) { a.quietly(if (m.muted) "unmute" else "mute") },
        Quick("Ring it", Glyph.BELL, Color(0xFFF2D27E), say("ring my laptop")), Quick("Clipboard", Glyph.CLIP, Color(0xFF8FD9C4)) { a.more(More.CLIP_GET) },
        Quick("Find a file", Glyph.FIND, Color(0xFFF0A6CA)) { a.more(More.FIND_FILE) }, Quick("My day", Glyph.SUN, Color(0xFFFFB87A), say("morning brief")),
        Quick("Go on here", Glyph.TURN, Color(0xFFB9A7F5), say("continue on my phone")), Quick("Hotspot", Glyph.SPOT, Color(0xFF7FD3E6), say("hotspot on")),
        Quick("Games", Glyph.GAME, Color(0xFF9BE08A), say("list games")), Quick("Reminders", Glyph.TICK, Color(0xFFF0A6CA)) { a.more(More.REMINDERS) },
        Quick("Memory", Glyph.CHIP, Color(0xFFF2D27E), say("whats using memory")),
    )
    var seen by remember { mutableStateOf(true) }
    val now = ticks(seen) { 20 }
    Column(Modifier.seen { seen = it }, Arrangement.spacedBy(10.dp)) {
        l.chunked(3).forEachIndexed { y, r -> Row(Modifier.rise(4 + y), Arrangement.spacedBy(10.dp)) { r.forEachIndexed { x, q -> Key(q, x, y, now, Modifier.weight(1f)) } } }
    }
}

@Composable
private fun Key(q: Quick, col: Int, row: Int, now: State<Float>, m: Modifier) {
    val c = LocalContext.current
    var hit by remember { mutableIntStateOf(0) }
    val ring = remember { Animatable(1f) }
    val tick = remember { Animatable(0f) }
    LaunchedEffect(hit) { if (hit > 0) { ring.snapTo(0f); ring.animateTo(1f, tween(650, easing = FastOutSlowInEasing)) } }
    LaunchedEffect(hit) { if (hit > 0) { tick.animateTo(1f, tween(260, 90)); kotlinx.coroutines.delay(800); tick.animateTo(0f, tween(320)) } }
    val shape = RoundedCornerShape(22.dp)
    Column(
        m.background(Brush.verticalGradient(listOf(lerp(Ink.card, q.color, 0.13f), Ink.card)), shape).border(1.dp, lerp(Ink.hair, q.color, 0.22f), shape)
            .press(q.name, shape) { hit++; Feel.thunk(c); q.act() }.padding(6.dp, 10.dp, 6.dp, 11.dp),
        Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally,
    ) {
        Canvas(Modifier.fillMaxWidth().aspectRatio(15f / 11f)) {
            val t = now.value
            val k = ring.value; val ok = tick.value
            val ink = lerp(q.color, Ink.good, ok)
            field(15, 11, lerp(Ink.unlit, q.color, 0.06f), { ink }) { x, y ->
                val gx = x - 3; val gy = y - 1
                val on = gx in 0..8 && gy in 0..8
                val shape0 = if (on && q.glyph[gy * 9 + gx]) 1f else 0f
                val shape1 = if (on && Glyph.TICK[gy * 9 + gx]) 1f else 0f
                // The light comes from the top left and crosses all keys.
                val at = (x + col * 15) + (y + row * 11) * 0.9f
                val wave = glow(at - (t * 17f) % 130f, 5f)
                val lit = shape0 * (1 - ok) + shape1 * ok
                val burst = if (k < 1f) glow(hypot(x - 7f, y - 5f) - k * 11f, 1.2f) * (1f - k) else 0f
                (lit * (0.72f + 0.28f * wave) + (1f - lit) * 0.24f * wave + burst).coerceIn(0f, 1f)
            }
        }
        T(q.name, size = 13f, weight = 600, color = Ink.soft, lines = 1)
    }
}

/** Where the page ends: the hills at this hour, and the numbers that say how the laptop is doing. */
@Composable
fun Horizon(x: Vitals) {
    val l = listOfNotNull(
        x.gpu?.let { Triple("$it", "°C", "Graphics") }, x.drive?.let { Triple("$it", "°C", "Drive") }, x.fans.maxOrNull()?.takeIf { it > 0 }?.let { Triple("${it / 100}", "00 rpm", "Fans") },
        x.up.takeIf { it > 0 }?.let { if (it < 3600) Triple("${it / 60}", "min", "Switched on") else if (it < 172_800) Triple("${it / 3600}", "hours", "Switched on") else Triple("${it / 86_400}", "days", "Switched on") },
    )
    if (l.isEmpty()) return
    val shape = RoundedCornerShape(26.dp)
    Box(Modifier.rise(7).fillMaxWidth().height(158.dp).clip(shape).border(1.dp, Ink.hair, shape)) {
        Landscape(R.drawable.scene_wide, Modifier.fillMaxSize(), clear = true)
        if (Wall.pic == null) Stars(Modifier.fillMaxSize())
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Ink.back.copy(alpha = 0.25f), Ink.back.copy(alpha = 0.86f)))))
        Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().padding(20.dp, 18.dp), Arrangement.SpaceBetween, Alignment.Bottom) {
            for ((n, unit, name) in l) Column(verticalArrangement = Arrangement.spacedBy(7.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.Bottom) { Digits(n, 3.6.dp); T(unit, size = 12f, weight = 600, color = Ink.soft, lines = 1) }
                T(name, size = 12.5f, weight = 600, color = Ink.soft, lines = 1)
            }
        }
    }
}

private class Splash(val x: Float, val at: Float)

/**
 * What comes down from the internet is water that falls into a pool, and the pool is as full as the download is far.
 * A finger makes waves. [fast] is 0 for no rain and 1 for a lot of it.
 */
@Composable
fun Pool(part: Float, fast: Float, color: Color, m: Modifier = Modifier, cols: Int = 41, rows: Int = 17) {
    var seen by remember { mutableStateOf(true) }
    val now = ticks(seen) { 30 }
    val full by animateFloatAsState(part.coerceIn(0f, 1f), spring(0.7f, 40f), label = "full")
    val rain by animateFloatAsState(fast, tween(900), label = "rain")
    val ink by animateColorAsState(color, tween(600), label = "water")
    val waves = remember { ArrayList<Splash>() }
    val c = LocalContext.current
    Canvas(m.fillMaxWidth().aspectRatio(cols / rows.toFloat()).seen { seen = it }.pointerInput(Unit) {
        detectTapGestures(onPress = { waves += Splash(it.x / size.width * cols, now.value); while (waves.size > 5) waves.removeAt(0); Feel.tick(c) })
    }) {
        val t = now.value
        // Never quite empty and never quite full, so that there is always something to see.
        val level = (rows - 2f) - full * (rows - 4.5f)
        val top = FloatArray(cols) { x ->
            var y = level + sin(x * 0.42f + t * 1.9f) * 0.55f + sin(x * 0.19f - t * 1.2f) * 0.6f
            for (w in waves) {
                val age = t - w.at
                if (age in 0f..3.2f) { val d = abs(x - w.x); y -= 3.4f * exp(-age * 1.5f) * exp(-d * 0.1f) * cos(d * 0.75f - age * 7.5f) }
            }
            y
        }
        field(cols, rows, Ink.unlit, { ink }) { x, y ->
            val deep = y - top[x]
            if (deep >= 0f) {
                val shine = 0.5f + 0.5f * sin(x * 0.7f + y * 0.9f - t * 1.5f)
                (if (deep < 1f) 1f else 0.42f + 0.22f * shine - 0.012f * deep).coerceIn(0.2f, 1f)
            } else if (rain > 0.02f && (x * 7) % 3 == 0) {
                val seed = (x * 5381 + 17) % 13
                val fall = (t * (5f + seed % 4 * 1.7f) * (0.5f + 0.7f * rain) + seed * 2.7f) % (rows + 9f - 9f * rain * 0.6f)
                val d = fall - y
                if (d in 0f..3f) (1f - d / 3.4f) * (0.45f + 0.55f * rain) else 0f
            } else 0f
        }
    }
}

/** The picture and the colour of a kind of file. */
fun kindOf(name: String): Pair<String, Color> = when (name.substringAfterLast('.', "").lowercase()) {
    "mp4", "mkv", "webm", "mov", "avi" -> Draw.FILM to Color(0xFFF0A6CA)
    "mp3", "flac", "ogg", "m4a", "wav", "opus" -> Draw.NOTE to Color(0xFFFFB87A)
    "jpg", "jpeg", "png", "webp", "gif", "heic", "svg" -> Draw.IMAGE to Color(0xFF9BE08A)
    "zip", "gz", "xz", "zst", "7z", "rar", "tar" -> Draw.FOLDER to Color(0xFFF2D27E)
    "iso", "img", "appimage", "deb", "rpm", "exe", "apk" -> Draw.APPS to Color(0xFF93B4FF)
    else -> Draw.FILE to Color(0xFF8FD9C4)
}

/** The new version on its way: it pours from the laptop into the phone, whirls while it is put in place, and ends as a tick. */
@Composable
fun Parcel(stage: Update.Stage, part: Float, m: Modifier = Modifier) {
    val cols = 41; val rows = 44
    val now = ticks { 40 }
    val full by animateFloatAsState(if (stage == Update.Stage.GETTING) part else if (stage == Update.Stage.READY || stage == Update.Stage.FAILED) 0f else 1f, spring(0.9f, 45f), label = "full")
    val flow by animateFloatAsState(if (stage == Update.Stage.GETTING) 1f else 0f, tween(500), label = "flow")
    val spin by animateFloatAsState(if (stage == Update.Stage.INSTALLING || stage == Update.Stage.ASKING) 1f else 0f, tween(700), label = "spin")
    val done by animateFloatAsState(if (stage == Update.Stage.DONE) 1f else 0f, tween(900, 200), label = "done")
    val ink by animateColorAsState(when (stage) { Update.Stage.DONE -> Ink.good; Update.Stage.FAILED -> Color(0xFFFFB87A); else -> Ink.accent }, tween(600), label = "ink")
    Canvas(m.fillMaxWidth().aspectRatio(cols / rows.toFloat())) {
        val t = now.value
        field(cols, rows, Ink.unlit, { ink }) { x, y ->
            val lx = x - 11; val px = x - 12; val py = y - 19
            when {
                lx in 0..18 && y in 0..11 -> laptopAt(lx, y, (0.25f + 0.55f * flow) * (0.5f + 0.5f * sin(y * 1.1f - t * 4f + lx * 0.3f)))
                px in 0..16 && py in 0..24 -> {
                    val edge = px == 0 || px == 16 || py == 0 || py == 24
                    val corner = (px == 0 || px == 16) && (py == 0 || py == 24)
                    if (corner) -1f else if (edge) 0.95f else {
                        val high = 24f - full * 24f + sin(px * 0.8f + t * 3f) * 0.8f * (1f - spin)
                        val water = if (py >= high) 0.45f + 0.25f * sin(px * 0.6f + py * 0.7f - t * 2.4f) else 0f
                        val dx = px - 8f; val dy = py - 12f; val far = hypot(dx, dy)
                        val turn = ((atan2(dy, dx) / (2 * PI).toFloat() + t * 0.55f - far * 0.055f) % 1f + 1f) % 1f
                        val whirl = (abs((turn * 3f) % 1f - 0.5f) * 2f).let { it * it } * (1.05f - far / 22f)
                        // The tick is drawn from left to right.
                        val tick = maxOf(line(px, py, 4f, 12.5f, 7f, 15.5f), line(px, py, 7f, 15.5f, 12.5f, 8.5f)) * (if (px < 3 + 11 * done) 1f else 0f)
                        val wave = glow(far - done * 20f, 2f) * (1f - done)
                        ((water * (1f - spin) + whirl * spin) * (1f - done) + tick + wave * (if (done > 0f) 1f else 0f)).coerceIn(0f, 1f)
                    }
                }
                y in 13..18 && abs(x - 20) <= 5 && flow > 0.05f -> {
                    val seed = (x * 31 + 7) % 5
                    val at = (t * (9f + seed * 1.6f) + seed * 2.3f) % 8f + 12f
                    glow(y - at, 1f) * flow * (if ((x + 1) % 2 == 0) 1f else 0.55f)
                }
                else -> {
                    // Sparks around the phone when it is done.
                    if (done <= 0.02f || done >= 0.99f) -1f else {
                        val d = hypot(x - 20f, (y - 31f) * 0.8f)
                        val v = glow(d - 8f - done * 17f, 1.4f) * (1f - done) * (if ((x * 7 + y * 13) % 4 == 0) 1f else 0.2f)
                        if (v < 0.06f) -1f else v
                    }
                }
            }
        }
    }
}

/** How near a dot is to a line. */
private fun line(x: Int, y: Int, ax: Float, ay: Float, bx: Float, by: Float): Float {
    val k = (((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax) * (bx - ax) + (by - ay) * (by - ay))).coerceIn(0f, 1f)
    return glow(hypot(x - ax - k * (bx - ax), y - ay - k * (by - ay)), 0.95f).let { if (it > 0.3f) it else 0f }
}
