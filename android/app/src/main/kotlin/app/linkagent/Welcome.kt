package app.linkagent

import androidx.activity.compose.BackHandler
import androidx.compose.animation.*
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.sin
import kotlin.math.sqrt

/** The first minutes with the app, in order. */
enum class Act { HELLO, SAY, BOTH, YOURS, CODE, JOINED, ALLOW }

/** What the dots can be. */
private enum class Shape : Form {
    BALL, VOICE, BOTH, LOCK, CODE, SEEK, TICK;
    override fun dot(i: Int, t: Float, o: FloatArray) = Cloud.dot(this, i, t, o)
}

/** Something the dots of a [Swarm] can be: where dot [i] is at a time, in a square from -1 to 1, then its size and light. */
interface Form { fun dot(i: Int, t: Float, o: FloatArray) }

fun ball(i: Int, t: Float, o: FloatArray, works: Boolean = false) = Cloud.dot(if (works) Shape.SEEK else Shape.BALL, i, t, o)
fun tick(i: Int, t: Float, o: FloatArray) = Cloud.dot(Shape.TICK, i, t, o)

private const val N = 420
private const val TAU = (2 * PI).toFloat()

/** One dot of a shape, in a square from -1 to 1. Written into [o]: place, size and light. */
private object Cloud {
    /** A code as a phone's camera sees it: three squares in the corners, and grains between them. */
    private val code = FloatArray(N * 3).also {
        var n = 0
        fun put(x: Int, y: Int) { if (n < N) { it[n * 3] = (x - 11) / 13f; it[n * 3 + 1] = (y - 11) / 13f; it[n * 3 + 2] = 1f; n++ } }
        for (y in 0 until 23) for (x in 0 until 23) {
            val cx = if (x < 8) x else if (x > 14) 22 - x else -1
            val cy = if (y < 8) y else if (y > 14) 22 - y else -1
            val corner = cx >= 0 && cy >= 0 && !(x > 14 && y > 14)
            if (corner) { if (cx < 7 && cy < 7 && (cx == 0 || cy == 0 || cx == 6 || cy == 6 || cx in 2..4 && cy in 2..4)) put(x, y) }
            else if ((x * 7919 + y * 104729 + x * y * 31) % 5 < 3) put(x, y)
        }
        for (i in n until N) { it[i * 3] = sin(i * 1.7f) * 0.8f; it[i * 3 + 1] = cos(i * 2.3f) * 0.8f }
    }

    fun dot(s: Shape, i: Int, t: Float, o: FloatArray) {
        val r = ((i * 73) % 101) / 101f
        when (s) {
            Shape.BALL, Shape.SEEK -> {
                val y = 1f - 2f * (i + 0.5f) / N
                val q = sqrt(1f - y * y)
                val a = i * 2.3999632f + t * if (s == Shape.SEEK) 2.6f else 0.45f
                val swell = 1f + 0.04f * sin(t * 1.5f + y * 3f) + if (s == Shape.SEEK) 0.2f * sin(y * 6.5f - t * 7f) else 0f
                val x = cos(a) * q * swell; val z = sin(a) * q * swell; val v = y * swell
                val y2 = v * 0.91f - z * 0.41f; val z2 = v * 0.41f + z * 0.91f
                val near = 1f / (1.35f - 0.35f * z2)
                o[0] = x * near * 0.82f; o[1] = y2 * near * 0.82f
                val deep = (z2 + 1.2f) / 2.4f
                o[2] = 0.5f + 0.7f * deep; o[3] = 0.15f + 0.85f * deep * deep
            }
            // A voice: columns that rise and fall as somebody speaks.
            Shape.VOICE -> {
                val c = i / 15; val k = i % 15 - 7
                val far = abs(c - 13.5f) / 14f
                val talk = 0.5f + 0.5f * sin(t * 1.1f)
                val h = 0.1f + (1f - far * far) * (0.35f + 0.5f * talk) * abs(sin(t * 3.1f + c * 0.9f) * 0.6f + sin(t * 4.7f - c * 0.47f) * 0.4f)
                o[0] = (c - 13.5f) / 14f * 1.05f; o[1] = k / 7f * h
                o[2] = 0.95f; o[3] = 1f - 0.65f * abs(k) / 7f
            }
            Shape.BOTH -> when {
                i < 160 -> {
                    val x = i % 16; val y = i / 16
                    val edge = x == 0 || y == 0 || x == 15 || y == 9
                    o[0] = -1.08f + x / 15f * 1.12f; o[1] = -0.5f + y / 9f * 0.7f; o[2] = if (edge) 1f else 0.7f
                    o[3] = if (edge) 0.95f else 0.14f + 0.5f * exp(-((x - (t * 5f + y * 1.7f) % 24f).let { it * it }) / 5f)
                }
                i < 200 -> { val k = i - 160; o[0] = -1.2f + (k % 20) / 19f * 1.36f; o[1] = 0.32f + k / 20 * 0.07f; o[2] = 0.95f; o[3] = 0.9f }
                i < 300 -> {
                    val x = (i - 200) % 7; val y = ((i - 200) / 7).coerceAtMost(13)
                    val edge = x == 0 || y == 0 || x == 6 || y == 13
                    o[0] = 0.62f + x / 6f * 0.46f; o[1] = -0.46f + y / 13f * 0.94f; o[2] = if (edge) 1f else 0.7f
                    o[3] = if (edge) 0.95f else 0.14f + 0.5f * exp(-((y - (t * 4f + x) % 20f).let { it * it }) / 4f)
                }
                // Light runs over from one to the other, both ways.
                else -> {
                    val there = i % 2 == 0
                    val u = ((i - 300) * 0.618034f + t * 0.24f) % 1f
                    val v = if (there) u else 1f - u
                    val high = (if (there) -1f else 1f) * (0.62f + 0.16f * (r - 0.5f))
                    o[0] = -0.5f + v * 1.35f; o[1] = -0.05f + high * sin(v * PI.toFloat())
                    o[2] = 0.55f + 0.6f * r; o[3] = sin(u * PI.toFloat())
                }
            }
            Shape.LOCK -> when {
                i < 200 -> {
                    val x = i % 20; val y = i / 20
                    val hole = abs(x - 9.5f) < 1.6f && y in 3..6
                    o[0] = (x - 9.5f) / 9.5f * 0.56f; o[1] = 0.02f + y / 9f * 0.66f
                    o[2] = 1f; o[3] = if (hole) 0.08f else 0.55f + 0.4f * sin(t * 1.4f - x * 0.3f - y * 0.2f).coerceAtLeast(0f)
                }
                i < 290 -> {
                    val k = i - 200; val u = (k / 3) / 29f; val w = 0.34f + (k % 3) * 0.055f
                    // Closes with a click when it comes into view, and rests closed.
                    val straight = 0.22f
                    if (u < straight) { o[0] = -w; o[1] = 0.02f - u / straight * 0.2f }
                    else if (u > 1 - straight) { o[0] = w; o[1] = 0.02f - (1 - u) / straight * 0.2f }
                    else { val a = PI.toFloat() * (1f + (u - straight) / (1 - 2 * straight)); o[0] = cos(a) * w; o[1] = -0.18f + sin(a) * w }
                    o[2] = 0.95f; o[3] = 0.95f
                }
                else -> {
                    val k = i - 290; val ring = k % 2
                    val a = k / 130f * TAU + t * (if (ring == 0) 0.25f else -0.18f)
                    o[0] = cos(a) * (1f + 0.1f * ring); o[1] = 0.1f + sin(a) * (1f + 0.1f * ring); o[2] = 0.6f
                    o[3] = 0.2f + 0.7f * cos(a - t * 1.3f).coerceAtLeast(0f).let { it * it * it * it }
                }
            }
            Shape.CODE -> {
                o[0] = code[i * 3]; o[1] = code[i * 3 + 1]; o[2] = 1.05f
                // A line of light looks it over.
                val line = sin(t * 1.5f) * 1.05f
                o[3] = code[i * 3 + 2] * (0.38f + 0.62f * exp(-((o[1] - line) * (o[1] - line)) / 0.035f))
            }
            Shape.TICK -> if (i < 260) {
                val a = (i / 2) / 130f * TAU; val w = 0.94f + (i % 2) * 0.09f + 0.025f * sin(t * 3f + a * 4f)
                o[0] = cos(a) * w; o[1] = sin(a) * w; o[2] = 0.8f; o[3] = 0.4f + 0.6f * (0.5f + 0.5f * sin(a * 2 - t * 2.4f))
            } else {
                val k = i - 260; val u = (k / 4) / 39f; val w = (k % 4 - 1.5f) * 0.062f
                val bend = 0.34f
                // Down to the corner, then up.
                if (u < bend) { val v = u / bend; o[0] = -0.46f + 0.32f * v + w * 0.7f; o[1] = 0.04f + 0.32f * v - w * 0.7f }
                else { val v = (u - bend) / (1 - bend); o[0] = -0.14f + 0.62f * v + w * 0.7f; o[1] = 0.36f - 0.66f * v + w * 0.7f }
                o[2] = 1.05f; o[3] = 1f
            }
        }
    }
}

/** Dots that make a picture, of one [tint] or in all colours. They fly from one shape into the next, each at its own moment and on a small bow. */
@Composable
fun Swarm(m: Modifier, shape: Form, high: Float, wide: Float, joy: Int, tint: Color? = null, fps: Int = 60) {
    val part = remember { Animatable(0f) }
    val t = ticks { if (part.isRunning) 60 else fps }
    // Where each dot is right now, so that a new shape can begin from anywhere.
    val at = remember { FloatArray(N * 4).also { for (i in 0 until N) { val a = i * 2.4f; val far = 1.8f + (i * 37 % 100) / 60f; it[i * 4] = cos(a) * far; it[i * 4 + 1] = sin(a) * far * 1.4f; it[i * 4 + 2] = 0.5f } } }
    val from = remember { FloatArray(N * 4) }
    val burst = remember { Animatable(0f) }
    var now by remember { mutableStateOf(shape) }
    LaunchedEffect(shape) {
        at.copyInto(from); part.snapTo(0f); now = shape
        part.animateTo(1f, tween(1250, easing = LinearEasing))
    }
    LaunchedEffect(joy) { if (joy > 0) { burst.snapTo(1f); burst.animateTo(0f, spring(0.3f, 70f)) } }
    val y by animateFloatAsState(high, spring(0.85f, 90f), label = "high")
    val w by animateFloatAsState(wide, spring(0.8f, 90f), label = "wide")
    val o = remember { FloatArray(4) }
    val accent = Ink.accent
    Canvas(m) {
        val time = t.value; val p = part.value; val k = burst.value
        val r = minOf(size.width, size.height * 0.62f) * w
        val inks = if (tint != null) Grain.set("tint", tint) { List(40) { val h = it / 8 / 4f; lerp(lerp(tint, Color.White, 0.22f), tint, h).copy(alpha = 0.08f + 0.92f * (it % 8) / 7f) } } else Grain.set("swarm", accent) { List(40) { val h = it / 8 / 4f; (if (h < 0.5f) lerp(accent, Color(0xFFF0A6CA), h * 2) else lerp(Color(0xFFF0A6CA), Color(0xFFFFC98A), h * 2 - 1)).copy(alpha = 0.08f + 0.92f * (it % 8) / 7f) } }
        val one = r * 0.052f
        Grain.begin()
        for (i in 0 until N) {
            now.dot(i, time, o)
            val j = i * 4
            if (p < 1f) {
                val late = (i * 61 % 97) / 97f * 0.42f
                val u = ((p - late) / 0.58f).coerceIn(0f, 1f)
                val e = u * u * u * (u * (u * 6 - 15) + 10)
                val dx = o[0] - from[j]; val dy = o[1] - from[j + 1]
                val bow = sin(u * PI.toFloat()) * 0.34f * if (i % 3 == 0) -1f else 1f
                o[0] = from[j] + dx * e - dy * bow; o[1] = from[j + 1] + dy * e + dx * bow
                o[2] = from[j + 2] + (o[2] - from[j + 2]) * e; o[3] = from[j + 3] + (o[3] - from[j + 3]) * e
            }
            at[j] = o[0]; at[j + 1] = o[1]; at[j + 2] = o[2]; at[j + 3] = o[3]
            val out = 1f + k * (0.25f + 0.9f * ((i * 73) % 101) / 101f)
            val hue = (((o[1] + 1f) / 2f).coerceIn(0f, 0.999f) * 5).toInt()
            val lit = (o[3].coerceIn(0f, 1f) * 7f + 0.5f).toInt()
            if (o[3] > 0.02f) Grain.add(size.width / 2 + o[0] * r * out, size.height * y + o[1] * r * out, one * o[2], inks[hue * 8 + lit])
        }
        Grain.end(this)
    }
}

private class Words(val title: String, val text: String)

private fun words(a: Act, laptop: String) = when (a) {
    Act.HELLO -> Words("Hello, I'm LinkAgent", "I make your laptop and this phone feel like one.")
    Act.SAY -> Words("Just say it", "\u201cLights out.\u201d \u201cSend that PDF to my phone.\u201d Write it the way you talk. Typos are fine.")
    Act.BOTH -> Words("Two devices, one flow", "Files, calls, music, screen and clipboard move between them, at home and away.")
    Act.YOURS -> Words("Only yours", "What travels between them is encrypted, and only your own devices can open it.")
    Act.CODE -> Words("Bring them together", "On the laptop, open a terminal in the LinkAgent folder and run this. Then scan the code. Both need the same Wi-Fi.")
    Act.JOINED -> Words("You're connected", if (laptop.isEmpty()) "Your laptop knows this phone now." else "$laptop knows this phone now.")
    Act.ALLOW -> Words("Make it yours", "Switch on what you like. Everything can wait, and it is all in Settings later.")
}

/** The first start: a story told by dots, the pairing, and what this phone has to allow. */
@Composable
fun WelcomePage(v: View, a: Acts, start: Act = if (v.name.isEmpty()) Act.HELLO else Act.CODE) = Box(Modifier.fillMaxSize().background(Ink.back)) {
    val c = LocalContext.current
    var act by rememberSaveable { mutableStateOf(start) }
    var joy by remember { mutableIntStateOf(0) }
    val asking = v.pairing.isNotEmpty() && !v.pairBad
    fun go(to: Act) { act = to; Feel.tick(c) }
    fun next() { if (act < Act.CODE) go(Act.entries[act.ordinal + 1]) }
    fun back() { if (act in Act.SAY..Act.CODE) go(Act.entries[act.ordinal - 1]) }
    BackHandler(act in Act.SAY..Act.CODE && !v.paired) { back() }
    // The laptop said yes.
    LaunchedEffect(v.welcome) {
        if (v.welcome && act != Act.ALLOW) {
            act = Act.JOINED; delay(950); joy++; Feel.done(c); delay(2300)
            if (v.steps.any { it != Step.NEW }) act = Act.ALLOW else a.begin()
        }
    }
    val shake = remember { Animatable(0f) }
    LaunchedEffect(v.pairing, v.pairBad) { if (v.pairBad && v.pairing.isNotEmpty()) { Feel.fail(c); shake.snapTo(1f); shake.animateTo(0f, spring(0.18f, 900f)) } }
    val shape = when (act) {
        Act.HELLO, Act.ALLOW -> Shape.BALL
        Act.SAY -> Shape.VOICE
        Act.BOTH -> Shape.BOTH
        Act.YOURS -> Shape.LOCK
        Act.CODE -> if (asking) Shape.SEEK else Shape.CODE
        Act.JOINED -> Shape.TICK
    }
    Swarm(
        Modifier.fillMaxSize().graphicsLayer { translationX = shake.value * 22.dp.toPx() }.pointerInput(Unit) {
            var far = 0f
            detectHorizontalDragGestures(onDragStart = { far = 0f }, onDragEnd = { if (far < -60.dp.toPx()) next() else if (far > 60.dp.toPx()) back() }) { _, x -> far += x }
        },
        shape, if (act == Act.ALLOW) 0.13f else if (act == Act.JOINED) 0.38f else 0.33f, when (act) { Act.ALLOW -> 0.17f; Act.CODE -> 0.34f; Act.JOINED -> 0.3f; else -> 0.38f }, joy,
    )
    if (act < Act.CODE) Row(Modifier.align(Alignment.TopCenter).statusBarsPadding().fillMaxWidth().padding(24.dp, 10.dp, 12.dp, 0.dp), verticalAlignment = Alignment.CenterVertically) {
        for (x in Act.entries.take(4)) {
            val long by animateDpAsState(if (x == act) 26.dp else 7.dp, spring(0.6f, 400f), label = "long")
            Box(Modifier.padding(end = 6.dp).size(long, 7.dp).background(if (x <= act) Ink.accent else Ink.line, CircleShape))
        }
        Spacer(Modifier.weight(1f))
        Btn("Skip", kind = Kind.PLAIN, height = 48.dp) { go(Act.CODE) }
    }
    Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().widthIn(max = 560.dp).navigationBarsPadding().padding(24.dp, 0.dp, 24.dp, 20.dp), Arrangement.spacedBy(20.dp)) {
        AnimatedContent(act, transitionSpec = {
            val way = if (targetState > initialState) 1 else -1
            (fadeIn(tween(420, 220)) + slideInHorizontally(spring(0.86f, 200f)) { way * it / 4 }) togetherWith (fadeOut(tween(160)) + slideOutHorizontally(tween(240)) { -way * it / 5 }) using SizeTransform(false)
        }, label = "words") { x ->
            val w = words(x, v.name)
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                T(w.title, Modifier.rise(2).semantics { heading() }, size = 34f, weight = 650)
                T(w.text, Modifier.rise(4), size = 17f, color = Ink.soft)
                if (x == Act.CODE) Box(Modifier.rise(5).fillMaxWidth().background(Ink.card, RoundedCornerShape(16.dp)).padding(16.dp, 13.dp)) { T("./linkagent pair", size = 16f, weight = 600, color = Ink.accent) }
                if (x == Act.CODE && v.pairing.isNotEmpty()) T(v.pairing, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, color = if (v.pairBad) Ink.bad else Ink.accent, weight = 500)
                if (x == Act.ALLOW) Allows(v, a)
            }
        }
        when (act) {
            Act.HELLO -> Btn("Let's begin", Modifier.fillMaxWidth(), Kind.STRONG, height = 56.dp) { next() }
            Act.SAY, Act.BOTH, Act.YOURS -> Btn("Next", Modifier.fillMaxWidth(), Kind.STRONG, height = 56.dp) { next() }
            Act.CODE -> {
                Btn(if (asking) "Connecting" else "Scan the code", Modifier.fillMaxWidth(), Kind.STRONG, height = 56.dp, on = !asking) { a.scan() }
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Btn("Type it instead", Modifier.weight(1f), height = 52.dp, on = !asking) { a.paste() }
                    if (v.name.isNotEmpty()) Btn("Keep ${v.name}", Modifier.weight(1f), height = 52.dp) { v.paired = true; v.page = Page.MAIN }
                }
            }
            Act.JOINED -> Spacer(Modifier.height(56.dp))
            Act.ALLOW -> Btn("Open LinkAgent", Modifier.fillMaxWidth(), Kind.STRONG, height = 56.dp) { Feel.thunk(c); a.begin() }
        }
    }
}

/** What only the user can allow. A row gets its tick as soon as Android says so. */
@Composable
private fun Allows(v: View, a: Acts) {
    // Those that are done stay in the list, with their tick.
    val all = remember { v.steps.filter { it != Step.NEW } }
    Column(Modifier.heightIn(max = 430.dp).verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        all.forEachIndexed { i, s ->
            val done = s !in v.steps
            val on by animateFloatAsState(if (done) 1f else 0f, spring(0.6f, 260f), label = "on")
            val round = RoundedCornerShape(20.dp)
            Row(Modifier.rise(3 + i).fillMaxWidth().background(lerp(Ink.card, Ink.button, on.coerceIn(0f, 1f)), round).press(s.title + if (done) ", on" else "", round, !done) { a.step(s) }.padding(14.dp, 12.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                Box(Modifier.size(40.dp).burst(if (done) 1 else 0, Ink.good).background(lerp(Ink.button, Ink.good, on.coerceIn(0f, 1f)), CircleShape), Alignment.Center) {
                    Icon(if (done) Draw.CHECK else s.icon, Modifier.graphicsLayer { scaleX = 1f + 0.25f * sin(on * PI.toFloat()); scaleY = scaleX }, if (done) Ink.ink else Ink.accent, 20.dp)
                }
                Column(Modifier.weight(1f)) { T(s.title, size = 15.5f, weight = 600); T(if (done) "On" else s.text, size = 13f, color = Ink.dim, lines = 2) }
            }
        }
        T("LinkAgent never asks for accessibility, because payment apps such as Google Pay block it.", Modifier.padding(4.dp, 4.dp), size = 13f, color = Ink.dim)
    }
}
