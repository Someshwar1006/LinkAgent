package app.linkagent

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.sin

/**
 * Everything that moves in this app is made of the wallpaper's dots. A picture is a small function: how bright is the dot in
 * this column and row at this moment. Moves [fps] times a second, since every picture costs battery, and only while it is on the screen.
 */
@Composable
fun ticks(on: Boolean = true, fps: () -> Int = { 30 }): State<Float> {
    val t = remember { mutableFloatStateOf(0.6f) }
    LaunchedEffect(on) {
        if (!on) return@LaunchedEffect
        var last = 0L
        while (true) {
            val n = fps()
            // Asking for the next picture only when it is due lets the screen rest in between.
            // All of them wait for the same beat, so that ten moving pictures still make the screen draw once and not ten times.
            if (n < 60) { val beat = 1000L / n; kotlinx.coroutines.delay(beat - android.os.SystemClock.uptimeMillis() % beat) }
            withFrameNanos { now ->
                // Coming back after a while goes on from where it was.
                if (last != 0L) t.floatValue += ((now - last) / 1e9f).coerceAtMost(0.1f)
                last = now
            }
        }
    }
    return t
}

/** Draws a field of dots, all in one go. */
fun DrawScope.field(cols: Int, rows: Int, unlit: Color, ink: (Float) -> Color, at: Offset = Offset.Zero, wide: Float = size.width, light: (Int, Int) -> Float) {
    val cell = wide / cols
    val inks = Grain.scale(unlit, ink)
    Grain.begin()
    for (y in 0 until rows) for (x in 0 until cols) {
        val v = light(x, y)
        // Below zero there is no dot at all.
        if (v < 0f) continue
        val k = v.coerceAtMost(1f)
        Grain.add(at.x + (x + 0.5f) * cell, at.y + (y + 0.5f) * cell, cell * (0.44f + 0.34f * k), inks[(k * Grain.STEPS + 0.5f).toInt()])
    }
    Grain.end(this)
}

@Composable
fun Field(cols: Int, rows: Int, m: Modifier = Modifier, on: Boolean = true, color: Color = Ink.accent, unlit: Color = Ink.unlit, light: (Int, Int, Float) -> Float) {
    val t = ticks(on)
    Canvas(m.fillMaxWidth().aspectRatio(cols / rows.toFloat())) { val now = t.value; field(cols, rows, unlit, { color }) { x, y -> light(x, y, now) } }
}

private fun bump(d: Float, width: Float) = exp(-(d * d) / (width * width))

/** The small moving pictures of the control tiles. [n] columns and [m] rows. */
object Pics {
    /** A strip of film that runs through, with a beam of light in its pictures. */
    fun reel(x: Int, y: Int, t: Float, n: Int, m: Int): Float {
        val run = x + t * 3f
        if (y == 0 || y == m - 1) return if (run.toInt() % 3 == 0) 0.75f else 0.12f
        if (y == 1 || y == m - 2) return 0f
        if (run.toInt() % 11 == 0) return 0f
        val beam = sin(run * 0.22f + y * 0.35f + t * 0.6f)
        return (0.3f + 0.45f * beam).coerceIn(0.08f, 0.8f)
    }

    /** A window with lines of text that keep coming. */
    fun screen(x: Int, y: Int, t: Float, n: Int, m: Int): Float {
        if (y == m - 1) return if (x in n / 2 - 2..n / 2 + 1) 0.7f else -1f
        if (x == 0 || y == 0 || x == n - 1 || y == m - 2) return 0.7f
        val line = y + (t * 1.6f).toInt()
        val long = 3 + (line * 7919 % (n - 5)).let { abs(it) }
        val typed = if (y == m - 3) (t * 1.6f % 1f) * (n - 3) else 99f
        return if (x in 2..long && x - 2 < typed && line % 4 != 0) 0.55f else 0f
    }

    /** A finger that draws circles, and the ripples it makes. */
    fun touch(x: Int, y: Int, t: Float, n: Int, m: Int): Float {
        val px = n / 2f - 0.5f + cos(t * 1.1f) * n * 0.3f
        val py = m / 2f - 0.5f + sin(t * 1.7f) * m * 0.28f
        val d = hypot(x - px, y - py)
        return (bump(d, 1.1f) + 0.55f * bump(d - (t * 3.2f) % 7f, 0.8f) * (1f - (t * 3.2f % 7f) / 7f)).coerceIn(0f, 1f)
    }

    /** Bars that dance. */
    fun bars(x: Int, y: Int, t: Float, n: Int, m: Int, loud: Float = 1f): Float {
        val h = (0.5f + 0.5f * sin(t * (2.1f + x % 5 * 0.37f) + x * 1.7f)) * (0.55f + 0.45f * sin(t * 1.3f + x * 0.5f)) * loud
        val top = m - 1 - h * (m - 1)
        return if (y >= top) 0.35f + 0.65f * (1f - (y - top) / m) else 0f
    }

    /** Files that fall into a tray. */
    fun files(x: Int, y: Int, t: Float, n: Int, m: Int): Float {
        if (y == m - 1) return if (x in 1..n - 2) 0.7f else 0f
        val seed = (x * 5381 + 17) % 11
        val at = (t * (1.8f + seed % 3 * 0.5f) + seed * 1.3f) % (m + 3f)
        return if (x % 3 == 1) bump(y - at, 0.8f) else if (x % 3 == 2) 0.6f * bump(y - at, 0.8f) else 0f
    }

    /** How hot it is: a glowing coal whose light rises. */
    fun heat(x: Int, y: Int, t: Float, n: Int, m: Int, hot: Float): Float {
        val wave = sin(x * 0.9f + t * 1.4f) * 0.5f + sin(x * 0.43f - t * 0.9f) * 0.5f
        val top = m * (1f - hot) + wave * (0.6f + hot)
        return if (y >= top) (0.3f + 0.7f * (y - top) / m).coerceIn(0f, 1f) else 0f
    }

    /** A radar that turns. */
    fun radar(x: Int, y: Int, t: Float, n: Int, m: Int): Float {
        val dx = x - (n - 1) / 2f; val dy = y - (m - 1) / 2f
        val d = hypot(dx, dy)
        val r = (m - 1) / 2f
        if (d > r + 0.4f) return -1f
        val a = (kotlin.math.atan2(dy, dx) / (2 * PI).toFloat() + 1f) % 1f
        val behind = ((t * 0.35f % 1f) - a + 1f) % 1f
        return (1f - behind * 3f).coerceAtLeast(if (abs(d - r) < 0.5f) 0.35f else 0f)
    }

    /** A night sky that breathes. */
    fun night(x: Int, y: Int, t: Float, n: Int, m: Int): Float {
        val moon = hypot(x - n * 0.72f, y - m * 0.42f)
        val hole = hypot(x - n * 0.72f - m * 0.2f, y - m * 0.34f)
        if (moon < m * 0.33f && hole > m * 0.29f) return 0.9f
        val seed = (x * 73 + y * 151) % 23
        return if (seed == 3) (0.5f + 0.5f * sin(t * 1.7f + x)) * 0.8f else 0f
    }

    /** All light shrinks to one point and goes out, as on an old television. [shut] goes from 0, lit, to 1. */
    fun last(x: Int, y: Int, t: Float, n: Int, m: Int, shut: Float): Float {
        val d = hypot((x - (n - 1) / 2f) / (n / 2f), (y - (m - 1) / 2f) / (m / 2f) * 0.55f)
        // What is left: one ember that breathes.
        if (shut >= 1f) return if (d < 0.6f / n) 0.3f + 0.2f * sin(t * 1.3f) else 0f
        val edge = (1f - shut) * 1.25f
        val inside = if (d < edge) 0.35f + 0.2f * sin(t * 2f + x * 0.5f - y * 0.4f) else 0f
        return (inside + bump(d - edge, 0.09f) * (0.4f + 0.6f * shut)).coerceIn(0f, 1f)
    }

    /** The same again and again, with a pause in the dark. */
    fun lasts(x: Int, y: Int, t: Float, n: Int, m: Int): Float {
        val s = (t % 4.2f) / 2.2f
        return last(x, y, t, n, m, if (s >= 1f) 1f else s * s)
    }

    /** Sparks that wander, for what happens by itself. */
    fun sparks(x: Int, y: Int, t: Float, n: Int, m: Int): Float {
        var v = 0f
        for (k in 0..2) v += bump(hypot(x - n / 2f - cos(t * (0.7f + k * 0.3f) + k * 2.1f) * n * 0.36f, y - m / 2f - sin(t * (1.1f + k * 0.2f) + k) * m * 0.34f), 0.9f)
        return v.coerceAtMost(1f)
    }
}

/** A laptop made of dots, 19 by 12. Its screen shows [inside]. */
internal fun laptopAt(x: Int, y: Int, inside: Float): Float = when {
    y == 11 -> 0.9f
    y == 10 -> if (x in 1..17) 0.35f else -1f
    x !in 2..16 -> -1f
    x == 2 || x == 16 || y == 0 || y == 9 -> 0.9f
    else -> inside
}

/** A phone made of dots, 9 by 15. */
private fun phoneAt(x: Int, y: Int, inside: Float): Float = when {
    (x == 0 || x == 8) && (y == 0 || y == 14) -> -1f
    x == 0 || x == 8 || y == 0 || y == 14 -> 0.9f
    y == 1 && x in 3..5 -> 0.6f
    else -> inside
}

/**
 * The laptop and the phone, and what goes from one to the other. [way] is 1 for laptop to phone, -1 for the other
 * direction and 0 for both. [flow] fades it in and out. [sound] makes it a wave instead of single messages.
 */
@Composable
fun Bridge(m: Modifier, way: Int, flow: Float, sound: Boolean, tempo: Float = 1f, colour: Color = Ink.accent, warm: Color = Color(0xFFFFB87A)) {
    val t = ticks()
    val cols = 56
    val rows = 17
    Canvas(m.fillMaxWidth().aspectRatio(cols / rows.toFloat())) {
        val now = t.value * tempo
        val out = way >= 0
        val back = way <= 0
        field(cols, rows, Ink.unlit, { colour }) { x, y ->
            val lx = x; val ly = y - 3
            val px = x - 46; val py = y - 1
            when {
                lx in 0..18 && ly in 0..11 -> laptopAt(lx, ly, if (sound && ly in 1..8 && lx in 3..15) (if (out || flow == 0f) Pics.bars(lx - 3, ly - 1, now, 13, 8, 0.25f + 0.75f * flow) else arrived(lx, ly, now, flow)) else blink(lx, ly, now) * 0.6f)
                px in 0..8 && py in 0..14 -> phoneAt(px, py, if (sound && py in 3..12 && px in 1..7) (if (back || flow == 0f) Pics.bars(px + 4, py - 3, now * 1.1f, 7, 10, 0.25f + 0.75f * flow) else arrived(px + 3, py, now, flow)) else blink(px + 40, py, now) * 0.6f)
                x in 20..44 && y in 3..13 -> {
                    val k = (x - 20) / 24f
                    if (sound) {
                        val run = if (out) k * 5f - now * 5f else k * 5f + now * 5f
                        val high = sin(run) * (1.6f + 1.9f * sin(now * 1.9f + k * 3f)) * sin(k * PI.toFloat()).coerceAtLeast(0.25f)
                        val v = bump(y - 8 - high, 0.95f) + 0.45f * bump(y - 8 + high * 0.6f, 0.8f)
                        if (v * flow < 0.12f) (if (y == 8) 0.0f else -1f) else v * flow
                    } else {
                        var v = 0f
                        if (out) for (i in 0..1) v += bump(k - (now * 0.42f + i * 0.5f) % 1f, 0.07f) * bump(y - 7f, 0.6f)
                        if (back) for (i in 0..1) v += bump(1f - k - (now * 0.42f + 0.25f + i * 0.5f) % 1f, 0.07f) * bump(y - 9f, 0.6f)
                        if (y == 7 || y == 9) (v * flow).coerceIn(0f, 1f) else -1f
                    }
                }
                else -> -1f
            }
        }
        if (flow <= 0.05f && !sound) {
            // The line is broken in the middle.
            val cell = size.width / cols
            for (i in -1..1) drawCircle(warm.copy(alpha = 0.5f + 0.5f * sin(now * 3f)), cell * 0.55f, Offset((32.5f + i * 1.6f) * cell, (8.5f + i * 1.6f) * cell))
            for (i in -1..1) drawCircle(warm.copy(alpha = 0.5f + 0.5f * sin(now * 3f)), cell * 0.55f, Offset((32.5f - i * 1.6f) * cell, (8.5f + i * 1.6f) * cell))
        }
    }
}

/** Rings that open where the sound comes in. */
private fun arrived(x: Int, y: Int, t: Float, flow: Float): Float {
    val d = hypot(x - 7f, y - 7f)
    return (bump(d - (t * 4f) % 9f, 0.9f) * 0.9f + 0.25f * bump(d, 1.4f)) * flow
}

/** A few lights that go on and off, as on something that is at work. */
private fun blink(x: Int, y: Int, t: Float): Float {
    val seed = (x * 31 + y * 57) % 13
    return if (seed < 2) (0.5f + 0.5f * sin(t * 1.4f + seed * 2f + x)).coerceIn(0f, 1f) else 0f
}

/** Dots that run around while something is being done, and close to a tick when it is. */
@Composable
fun Ring(m: Modifier, busy: Boolean, color: Color = Ink.accent) {
    val t = ticks(busy)
    Canvas(m) {
        val n = 16
        val r = size.minDimension / 2 * 0.82f
        for (i in 0 until n) {
            val a = (i / n.toFloat() * 2 * PI).toFloat()
            val k = if (busy) ((i / n.toFloat() - t.value * 0.9f) % 1f + 1f) % 1f else 1f
            drawCircle(color.copy(alpha = 0.2f + 0.8f * k), size.minDimension * 0.045f, center + Offset(cos(a) * r, sin(a) * r))
        }
    }
}

/** A curve through the last values, one column of dots each. */
@Composable
fun Trace(values: List<Float>, m: Modifier, color: Color = Ink.accent, cols: Int = 40, rows: Int = 8) = Canvas(m.fillMaxWidth().aspectRatio(cols / rows.toFloat())) {
    val l = values.takeLast(cols)
    val top = (l.maxOrNull() ?: 1f).coerceAtLeast(1f)
    field(cols, rows, Ink.unlit, { color }) { x, y ->
        val v = l.getOrNull(x - (cols - l.size)) ?: return@field 0f
        val h = rows - 1 - v / top * (rows - 1)
        if (abs(y - h) < 0.5f) 1f else if (y > h) 0.3f else 0f
    }
}
