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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PointMode
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlin.math.PI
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
 * drifts apart while the laptop is away. [done] changes with each finished thing.
 */
@Composable
fun Core(m: Modifier, mood: Mood = Mood.IDLE, done: Any? = null, dots: Int = 260) {
    val t = ticks()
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
    val accent = Ink.accent
    Canvas(m) {
        val now = t.value
        spin[0] += (now - spin[1]).coerceIn(0f, 0.2f) * (0.42f + 2.4f * think); spin[1] = now
        val radius = size.minDimension * 0.36f
        val (sy, cy) = sin(spin[0]) to cos(spin[0])
        val lean = 0.42f + 0.16f * sin(now * 0.5f)
        val (sl, cl) = sin(lean) to cos(lean)
        val lit = Array(HUES * DEEP) { ArrayList<Offset>() }
        for (i in 0 until dots) {
            val x = ball[i * 3]; val y = ball[i * 3 + 1]; val z = ball[i * 3 + 2]
            val swell = 1f + 0.045f * sin(now * 1.5f + y * 3f) + 0.2f * think * sin(y * 6.5f - now * 7f) + 0.3f * joy.value * sin(i * 1.7f).let { it * it }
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
            lit[hue * DEEP + deep] += Offset(center.x + x1 * near * radius, center.y + y2 * near * radius)
        }
        val dot = radius * 2.6f / sqrt(dots.toFloat())
        for (d in 0 until DEEP) for (h in 0 until HUES) {
            val l = lit[h * DEEP + d]
            if (l.isEmpty()) continue
            val k = h / (HUES - 1f)
            val warm = if (k < 0.5f) lerp(accent, ROSE, k * 2) else lerp(ROSE, GOLD, k * 2 - 1)
            val depth = (d + 1f) / DEEP
            drawPoints(l, PointMode.Points, lerp(warm, Ink.dim, 0.75f * away).copy(alpha = (0.16f + 0.84f * depth * depth) * (1f - 0.45f * away)), dot * (0.42f + 0.5f * depth), StrokeCap.Round)
        }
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
        val lit = Array(4) { l -> Array(3) { ArrayList<Offset>() } }
        for (j in 0 until rows) {
            val d = j / (rows - 1f)
            val base = size.height * (0.2f + 0.78f * d.pow(1.55f))
            val spread = size.width * (0.82f + 0.62f * d)
            for (i in 0 until cols) {
                val x = i / (cols - 1f) - 0.5f
                val wave = sin(i * 0.38f + now * 0.9f + j * 0.35f) * 0.5f + sin(i * 0.17f - now * 0.6f + j * 0.62f) * 0.5f
                val up = wave * size.height * (0.035f + 0.15f * high) * (0.4f + d)
                val h = ((wave + 1f) / 2f).coerceIn(0f, 0.999f)
                lit[(h * 4).toInt()][(d * 2.99f).toInt()] += Offset(center.x + x * spread, base - up)
            }
        }
        for (h in 0 until 4) for (d in 0 until 3) lit[h][d].let { l ->
            if (l.isNotEmpty()) drawPoints(l, PointMode.Points, lerp(Ink.line, color, 0.2f + h * 0.27f).copy(alpha = 0.35f + 0.22f * d + 0.05f * h), (1.7f + 1.2f * d + 0.35f * h).dp.toPx(), StrokeCap.Round)
        }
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
        val lit = Array(5) { ArrayList<Offset>() }
        for (k in 3..10) {
            val n = k * 6
            for (i in 0 until n) {
                val a = (i / n.toFloat() * 2 * PI).toFloat()
                // Two lights stand still above it, a third turns along with the song.
                val shine = cos((a - 0.8f) * 2).coerceAtLeast(0f).pow(12) * 0.5f + cos(a - turn[0]).coerceAtLeast(0f).pow(22) * (0.3f + 0.5f * speed) * (0.5f + 0.05f * k)
                val beat = 0.18f * speed * (0.5f + 0.5f * sin(t.value * 6f + k * 1.3f))
                val b = a + turn[0] * 0.25f
                lit[((0.1f + shine + beat).coerceIn(0f, 0.999f) * 5).toInt()] += Offset(center.x + cos(b) * r * k / 10.6f, center.y + sin(b) * r * k / 10.6f)
            }
        }
        for (i in 0 until 5) if (lit[i].isNotEmpty()) drawPoints(lit[i], PointMode.Points, lerp(Ink.unlit, Ink.shade(i / 4f, true), if (i == 0) 0f else 0.25f + 0.18f * i), r * (0.045f + 0.011f * i), StrokeCap.Round)
        drawCircle(color, r * 0.2f)
        drawCircle(Ink.back, r * 0.045f)
    }
}

/** The parts of a page come up one after the other. [n] is its place in the row. */
@Composable
fun Modifier.rise(n: Int): Modifier {
    val x = remember { Animatable(0f) }
    LaunchedEffect(Unit) { delay(n.coerceAtMost(8) * 45L); x.animateTo(1f, spring(0.78f, 260f)) }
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
