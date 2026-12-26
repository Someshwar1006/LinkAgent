package app.linkagent

import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

/** What the companion is doing. */
enum class Mood { IDLE, THINK, AWAY }

private val ROSE = Color(0xFFF0A6CA)
private val GOLD = Color(0xFFFFC98A)
private const val HUES = 5
private const val DEEP = 4

/**
 * LinkAgent itself: a small world of dots that turns. It ripples while it thinks, jumps for joy when something is done, and
 * drifts apart while the laptop is away. [done] changes with each finished thing. It swells with a [voice] from 0 to 1, and
 * with [touch] a finger can spin it and push its dots aside.
 */
@Composable
fun Core(m: Modifier, mood: Mood = Mood.IDLE, done: Any? = null, dots: Int = 260, touch: Boolean = false, voice: () -> Float = { 0f }) {
    val think by animateFloatAsState(if (mood == Mood.THINK) 1f else 0f, tween(500), label = "think")
    val away by animateFloatAsState(if (mood == Mood.AWAY) 1f else 0f, tween(1100, easing = FastOutSlowInEasing), label = "away")
    val joy = remember { Animatable(0f) }
    val first = remember { booleanArrayOf(true) }
    LaunchedEffect(done) {
        if (first[0]) { first[0] = false; return@LaunchedEffect }
        joy.snapTo(1f); joy.animateTo(0f, spring(0.28f, 90f))
    }
    // Spread evenly over a ball, like the seeds of a sunflower.
    val ball = remember(dots) {
        FloatArray(dots * 3).also {
            for (i in 0 until dots) {
                val y = 1f - 2f * (i + 0.5f) / dots
                val r = sqrt(1f - y * y)
                val a = i * 2.3999632f
                it[i * 3] = cos(a) * r; it[i * 3 + 1] = y; it[i * 3 + 2] = sin(a) * r
            }
        }
    }
    val spin = remember { floatArrayOf(0f, 0f) }
    // How fast a finger left it turning, how loud it is right now, and how far it turned since the last tick.
    val push = remember { floatArrayOf(0f, 0f, 0f) }
    var finger by remember { mutableStateOf(Offset.Unspecified) }
    var held by remember { mutableStateOf(false) }
    val press by animateFloatAsState(if (held) 1f else 0f, spring(0.45f, 260f), label = "press")
    val c = LocalContext.current
    val hand = if (!touch) Modifier else Modifier.pointerInput(Unit) {
        awaitEachGesture {
            val d = awaitFirstDown(false)
            finger = d.position; held = true; Feel.tick(c)
            drag(d.id) {
                val far = it.position - finger
                push[0] = (far.x / size.width * 26f).coerceIn(-14f, 14f)
                push[2] += abs(far.x) + abs(far.y)
                if (push[2] > size.width * 0.09f) { push[2] = 0f; Feel.tick(c) }
                finger = it.position; it.consume()
            }
            held = false
        }
    }
    val busy by androidx.compose.runtime.rememberUpdatedState(mood == Mood.THINK || held)
    // The small one in the corner needs fewer pictures than the big one, and both need all of them only while they do something.
    val t = ticks { if (busy || joy.isRunning || abs(push[0]) > 0.2f || push[1] > 0.02f || voice() > 0.02f) 60 else if (touch) 30 else 15 }
    val accent = Ink.accent
    Canvas(m.then(hand)) {
        val now = t.value
        spin[0] += (now - spin[1]).coerceIn(0f, 0.2f) * (0.42f + 2.4f * think + push[0]); spin[1] = now
        push[0] *= 0.955f
        // Up at once, down slowly, as the eye expects of a voice.
        val said = voice().coerceIn(0f, 1f)
        push[1] += (said - push[1]) * if (said > push[1]) 0.45f else 0.12f
        val loud = push[1]
        val radius = size.minDimension * (0.34f + 0.05f * loud)
        val (sy, cy) = sin(spin[0]) to cos(spin[0])
        val lean = 0.42f + 0.16f * sin(now * 0.5f)
        val (sl, cl) = sin(lean) to cos(lean)
        val dot = radius * 2.6f / sqrt(dots.toFloat())
        val dimmed = (away * 8).toInt() / 8f
        val inks = Grain.set("core", accent, dimmed) {
            List(HUES * DEEP) {
                val k = (it / DEEP) / (HUES - 1f)
                val warm = if (k < 0.5f) lerp(accent, ROSE, k * 2) else lerp(ROSE, GOLD, k * 2 - 1)
                val depth = (it % DEEP + 1f) / DEEP
                lerp(warm, Ink.dim, 0.75f * dimmed).copy(alpha = (0.16f + 0.84f * depth * depth) * (1f - 0.45f * dimmed))
            }
        }
        Grain.begin()
        for (i in 0 until dots) {
            val x = ball[i * 3]; val y = ball[i * 3 + 1]; val z = ball[i * 3 + 2]
            val swell = 1f + 0.045f * sin(now * 1.5f + y * 3f) + 0.2f * think * sin(y * 6.5f - now * 7f) + loud * 0.34f * sin(y * 5f + now * 9f) * sin(i * 0.9f + now * 6f) + 0.3f * joy.value * sin(i * 1.7f).let { it * it }
            // Each dot has its own way to drift.
            val far = away * (0.18f + 0.5f * ((i * 73) % 100) / 100f)
            val x1 = (x * cy + z * sy) * (swell + far)
            val z1 = (z * cy - x * sy) * (swell + far)
            val y1 = y * (swell + far) + away * 0.07f * sin(now * 0.8f + i)
            val y2 = y1 * cl - z1 * sl
            val z2 = y1 * sl + z1 * cl
            val near = 1f / (1.35f - 0.35f * z2.coerceIn(-1.4f, 1.4f))
            val deep = (((z2 + 1f) / 2f).coerceIn(0f, 0.999f) * DEEP).toInt()
            val hue = (((y2 + 1f) / 2f).coerceIn(0f, 0.999f) * HUES).toInt()
            var ax = center.x + x1 * near * radius
            var ay = center.y + y2 * near * radius
            if (press > 0.01f && finger != Offset.Unspecified) {
                val ox = ax - finger.x; val oy = ay - finger.y
                val gap = sqrt(ox * ox + oy * oy).coerceAtLeast(1f)
                val room = radius * 0.62f
                if (gap < room) { val far1 = (room - gap) * 0.75f * press / gap; ax += ox * far1; ay += oy * far1 }
            }
            Grain.add(ax, ay, dot * (0.42f + 0.5f * (deep + 1f) / DEEP), inks[hue * DEEP + deep])
        }
        Grain.end(this)
    }
}

/** A sea of dots seen from above its shore. The busier the laptop, the higher the waves; the hotter, the warmer they glow. */
@Composable
fun Sea(m: Modifier, busy: Float, color: Color, on: Boolean = true) {
    val t = ticks(on)
    val high by animateFloatAsState(busy.coerceIn(0f, 1f), spring(stiffness = 30f), label = "sea")
    Canvas(m) {
        val now = t.value
        val rows = 15; val cols = 36
        val inks = Grain.set("sea", color) { List(12) { lerp(Ink.line, color, 0.2f + it / 3 * 0.27f).copy(alpha = 0.35f + 0.22f * (it % 3) + 0.05f * (it / 3)) } }
        val one = 1.dp.toPx()
        Grain.begin()
        for (j in 0 until rows) {
            val d = j / (rows - 1f)
            val base = size.height * (0.2f + 0.78f * d.pow(1.55f))
            val spread = size.width * (0.82f + 0.62f * d)
            for (i in 0 until cols) {
                val x = i / (cols - 1f) - 0.5f
                val wave = sin(i * 0.38f + now * 0.9f + j * 0.35f) * 0.5f + sin(i * 0.17f - now * 0.6f + j * 0.62f) * 0.5f
                val up = wave * size.height * (0.035f + 0.15f * high) * (0.4f + d)
                val h = ((wave + 1f) / 2f).coerceIn(0f, 0.999f)
                val hi = (h * 4).toInt(); val di = (d * 2.99f).toInt()
                Grain.add(center.x + x * spread, base - up, (1.7f + 1.2f * di + 0.35f * hi) * one, inks[hi * 3 + di])
            }
        }
        Grain.end(this)
    }
}

/** A record made of dots. It takes a moment to get going, and to stop. */
@Composable
fun Vinyl(m: Modifier, plays: Boolean, color: Color = Ink.accent) {
    val speed by animateFloatAsState(if (plays) 1f else 0f, tween(1300, easing = FastOutSlowInEasing), label = "speed")
    val t = ticks(plays || speed > 0.01f)
    val turn = remember { floatArrayOf(0f, 0f) }
    Canvas(m) {
        turn[0] += (t.value - turn[1]).coerceIn(0f, 0.2f) * speed * 1.7f; turn[1] = t.value
        val r = size.minDimension / 2
        val inks = Grain.set("vinyl") { List(5) { lerp(Ink.unlit, Ink.shade(it / 4f, true), if (it == 0) 0f else 0.25f + 0.18f * it) } }
        Grain.begin()
        for (k in 3..10) {
            val n = k * 6
            for (i in 0 until n) {
                val a = (i / n.toFloat() * 2 * PI).toFloat()
                // Two lights stand still above it, a third turns along with the song.
                val shine = cos((a - 0.8f) * 2).coerceAtLeast(0f).pow(12) * 0.5f + cos(a - turn[0]).coerceAtLeast(0f).pow(22) * (0.3f + 0.5f * speed) * (0.5f + 0.05f * k)
                val beat = 0.18f * speed * (0.5f + 0.5f * sin(t.value * 6f + k * 1.3f))
                val b = a + turn[0] * 0.25f
                val i5 = ((0.1f + shine + beat).coerceIn(0f, 0.999f) * 5).toInt()
                Grain.add(center.x + cos(b) * r * k / 10.6f, center.y + sin(b) * r * k / 10.6f, r * (0.045f + 0.011f * i5), inks[i5])
            }
        }
        Grain.end(this)
        drawCircle(color, r * 0.2f)
        drawCircle(Ink.back, r * 0.045f)
    }
}

/** The parts of a page come up one after the other. [n] is its place in the row. */
@Composable
fun Modifier.rise(n: Int): Modifier {
    // Only the first time. What scrolls back into sight is there already.
    val been = androidx.compose.runtime.saveable.rememberSaveable { androidx.compose.runtime.mutableStateOf(false) }
    val x = remember { Animatable(if (been.value) 1f else 0f) }
    LaunchedEffect(Unit) { if (!been.value) { been.value = true; delay(n.coerceAtMost(8) * 45L); x.animateTo(1f, spring(0.78f, 260f)) } }
    return graphicsLayer { val k = x.value; alpha = k.coerceIn(0f, 1f); translationY = (1 - k) * 34.dp.toPx(); scaleX = 0.96f + 0.04f * k; scaleY = scaleX }
}

/** Dots that fly off when [n] goes up: something has been done. */
@Composable
fun Modifier.burst(n: Int, color: Color = Ink.accent): Modifier {
    val x = remember { Animatable(1f) }
    LaunchedEffect(n) { if (n > 0) { x.snapTo(0f); x.animateTo(1f, tween(620, easing = FastOutSlowInEasing)) } }
    return drawWithContent {
        drawContent()
        val k = x.value
        if (k < 1f) for (i in 0 until 14) {
            val a = (i / 14f * 2 * PI).toFloat()
            val far = size.minDimension * (0.5f + (0.26f + 0.16f * (i % 2)) * k)
            drawCircle(lerp(color, GOLD, i % 3 / 2f), (3.2f - 2.6f * k).dp.toPx(), center + Offset(cos(a) * far, sin(a) * far), alpha = 1f - k * k)
        }
    }
}

/** How the phone is held, from -1 to 1 each way, following slowly. Zero without such a sensor. */
@Composable
fun tilt(): State<Offset> {
    val c = LocalContext.current
    val at = remember { mutableStateOf(Offset.Zero) }
    DisposableEffect(Unit) {
        val s = c.getSystemService(SensorManager::class.java)
        val hear = object : SensorEventListener {
            private var rest: Offset? = null
            override fun onSensorChanged(e: SensorEvent) {
                val o = Offset(e.values[0], e.values[1]) / 9.8f
                // However it is usually held is the middle.
                val r = rest?.let { it + (o - it) * 0.01f } ?: o
                rest = r
                val to = Offset(((o.x - r.x) * 2.4f).coerceIn(-1f, 1f), ((o.y - r.y) * 2.4f).coerceIn(-1f, 1f))
                val next = at.value + (to - at.value) * 0.12f
                if (hypot(next.x - at.value.x, next.y - at.value.y) > 0.002f) at.value = next
            }
            override fun onAccuracyChanged(s: Sensor?, a: Int) {}
        }
        s?.getDefaultSensor(Sensor.TYPE_GRAVITY)?.let { s.registerListener(hear, it, SensorManager.SENSOR_DELAY_UI) }
        onDispose { s?.unregisterListener(hear) }
    }
    return at
}
