package app.linkagent

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.pow
import kotlin.math.sign
import kotlin.math.sin
import kotlin.math.sqrt

private const val TURN = (2 * PI).toFloat()

private val CHANCE = java.util.Random(7).let { r -> FloatArray(4096) { r.nextFloat() } }

/** The pictures of the card, each out of the same dots. [level] is how full, far or hot it is, from 0 to 1. */
enum class Pic : Form {
    /** A fire that burns higher the hotter it is. */
    HOT {
        override fun dot(i: Int, t: Float, o: FloatArray) {
            val u = (grain(i) + t * (0.28f + 0.3f * grain(i * 3 + 1))) % 1f
            val side = grain(i * 7 + 2) * 2 - 1
            val wide = 0.62f * (1 - u).pow(0.7f) * (0.35f + 1.5f * sqrt(u + 0.02f)).coerceAtMost(1f)
            o[0] = side * wide + 0.13f * u * sin(t * 3.2f + u * 6f)
            o[1] = 0.92f - u * (1.25f + 0.65f * level)
            o[2] = 1.35f - 0.8f * u; o[3] = (1f - u).pow(0.55f) * (1f - 0.45f * abs(side))
        }
    },
    /** A battery with a small wave on what is left in it. */
    BATTERY {
        override fun dot(i: Int, t: Float, o: FloatArray) {
            if (i < 100) { edge(i / 100f, 1.22f, 0.62f, o); o[2] = 0.95f; o[3] = 0.85f }
            else if (i < 108) { o[0] = 1.33f + (i % 2) * 0.07f; o[1] = ((i - 100) / 2 - 1.5f) * 0.12f; o[2] = 0.95f; o[3] = 0.85f }
            else {
                val k = i - 108; val x = k / 13; val y = k % 13
                val at = x / 23f
                val rim = level + 0.018f * sin(t * 3f + y * 0.7f)
                o[0] = (at * 2 - 1) * 1.08f; o[1] = (y - 6) / 6f * 0.47f; o[2] = 0.9f
                o[3] = if (at <= rim) 0.55f + 0.4f * sin(t * 2.2f - x * 0.45f + y * 0.2f).coerceAtLeast(0f) else 0.09f
            }
        }
    },
    /** A stack of turning discs, lit as high as the drive is full. */
    DRIVE {
        override fun dot(i: Int, t: Float, o: FloatArray) {
            val disc = i / 84; val k = i % 84
            val ring = if (k < 50) 1f else 0.62f
            val a = (if (k < 50) k / 50f else (k - 50) / 34f) * TURN + t * (0.5f + 0.12f * disc)
            val front = (sin(a) + 1) / 2
            o[0] = cos(a) * ring; o[1] = 0.68f - disc * 0.34f + sin(a) * ring * 0.24f
            o[2] = 0.65f + 0.45f * front; o[3] = (0.25f + 0.75f * front) * if (disc < level * 5) 1f else 0.2f
        }
    },
    /** A speech bubble that waits. */
    ASK {
        override fun dot(i: Int, t: Float, o: FloatArray) {
            when {
                i < 220 -> { val w = 1f + 0.075f * (i % 2); edge((i / 2) / 110f, 1.2f * w, 0.62f * w, o, 0.42f); o[1] -= 0.12f; o[2] = 0.85f; o[3] = 0.8f }
                i < 252 -> { val u = (i - 220) / 32f; o[0] = -0.62f - 0.2f * u + (i % 4) * 0.07f * (1 - u); o[1] = 0.56f + 0.34f * u; o[2] = 0.85f; o[3] = 0.8f }
                else -> {
                    val c = (i - 252) % 3; val k = (i - 252) / 3
                    val r = 0.155f * sqrt((k + 0.5f) / 56f); val a = k * 2.4f
                    val up = sin(t * 4.2f - c * 0.85f).coerceAtLeast(0f)
                    o[0] = (c - 1) * 0.52f + cos(a) * r; o[1] = -0.12f - 0.17f * up + sin(a) * r; o[2] = 0.75f; o[3] = 0.55f + 0.45f * up
                }
            }
        }
    },
    /** A window in which something is being written. */
    WINDOW {
        override fun dot(i: Int, t: Float, o: FloatArray) {
            when {
                i < 130 -> { edge(i / 130f, 1.32f, 0.86f, o); o[2] = 0.95f; o[3] = 0.85f }
                i < 165 -> { val k = i - 130; o[0] = -1.24f + k / 34f * 2.48f; o[1] = -0.55f; o[2] = 0.8f; o[3] = 0.6f }
                i < 180 -> { val k = i - 165; val c = k % 3; val a = k / 3 / 5f * TURN; o[0] = -1.14f + c * 0.17f + cos(a) * 0.035f; o[1] = -0.71f + sin(a) * 0.035f; o[2] = 0.9f; o[3] = 1f }
                else -> {
                    val k = i - 180; val row = k / 40; val x = k % 40
                    val long = 22 + (row * 13 + 5) % 17
                    val at = row * 40 + x; val pen = (t * 26f) % 330f
                    o[0] = -1.12f + x / 39f * 2.24f; o[1] = -0.32f + row * 0.2f; o[2] = 0.85f
                    val gap = (x * 5 + row * 3) % 11 == 0
                    o[3] = if (x > long || gap || at > pen) 0.03f else 0.4f + 0.6f * exp(-(pen - at) / 14f)
                }
            }
        }
    },
    /** The face of a clock. [level] is the time on it: 0 is twelve, 0.5 is six. */
    CLOCK {
        override fun dot(i: Int, t: Float, o: FloatArray) {
            fun at(turn: Float, r: Float) { val a = (turn - 0.25f) * TURN; o[0] = cos(a) * r; o[1] = sin(a) * r }
            when {
                i < 150 -> { at(i / 150f, 0.92f); o[2] = 0.9f; val d = (i / 150f - t / 12f).mod(1f); o[3] = 0.4f + 0.6f * exp(-(1 - d) * 7f) }
                i < 186 -> { val k = i - 150; at((k / 3) / 12f, 0.8f - (k % 3) * 0.045f); o[2] = 0.8f; o[3] = if (k / 3 % 3 == 0) 1f else if (k % 3 == 0) 0.6f else 0f }
                i < 246 -> { val k = i - 186; at(level + (k % 2 - 0.5f) * 0.012f, 0.46f * (k / 2) / 30f); o[2] = 1.05f; o[3] = 1f }
                i < 326 -> { val k = i - 246; at((level * 12f).mod(1f) + (k % 2 - 0.5f) * 0.007f, 0.7f * (k / 2) / 40f); o[2] = 0.95f; o[3] = 0.9f }
                i < 340 -> { val k = i - 326; at(k / 14f, 0.05f); o[2] = 1.1f; o[3] = 1f }
                // Dust that turns with the hand of the seconds.
                else -> { val u = grain(i * 5); at((t / 12f - 0.16f * grain(i)).mod(1f), 0.12f + 0.62f * u); o[2] = 0.6f; o[3] = 0.35f * (1 - grain(i)) }
            }
        }
    },
    /** A bell that rings now and then. */
    BELL {
        override fun dot(i: Int, t: Float, o: FloatArray) {
            val beat = t % 3.4f
            val swing = 0.26f * sin(beat * 9f) * exp(-beat * 1.5f)
            val hang = -0.82f
            when {
                i < 320 -> {
                    val row = i / 20; val v = row / 15f; val x = (i % 20) / 19f * 2 - 1
                    val wide = 0.1f + 0.44f * sqrt(1 - (1 - (v * 1.35f).coerceAtMost(1f)).pow(2)) + 0.3f * v.pow(6)
                    o[0] = x * wide; o[1] = -0.7f + 1.2f * v; o[2] = 0.85f
                    o[3] = if (abs(x) > 0.94f || row == 15) 1f else 0.16f + 0.34f * (1 - abs(x + 0.35f)).coerceAtLeast(0f)
                }
                i < 350 -> { val k = i - 320; val r = 0.13f * sqrt((k + 0.5f) / 30f); o[0] = cos(k * 2.4f) * r - swing * 0.5f; o[1] = 0.66f + sin(k * 2.4f) * r; o[2] = 0.85f; o[3] = 1f }
                else -> {
                    val k = i - 350; val side = if (k % 2 == 0) 1 else -1; val ring = k / 2 % 2; val a = (k / 4 / 17f - 0.5f) * 1.1f
                    val r = 0.98f + ring * 0.2f
                    o[0] = side * cos(a) * r; o[1] = -0.1f + sin(a) * r; o[2] = 0.75f
                    o[3] = (exp(-(beat - 0.12f - ring * 0.16f).pow(2) * 9f) + 0.7f * exp(-(beat - 0.85f - ring * 0.16f).pow(2) * 9f)).coerceAtMost(1f)
                    return
                }
            }
            val x = o[0]; val y = o[1] - hang
            o[0] = x * cos(swing) - y * sin(swing); o[1] = hang + x * sin(swing) + y * cos(swing)
        }
    },
    /** A light bulb, for something to try. */
    BULB {
        override fun dot(i: Int, t: Float, o: FloatArray) {
            val glow = 0.72f + 0.28f * sin(t * 1.9f)
            when {
                i < 130 -> {
                    // The glass: most of a circle, and then the neck on both sides.
                    val u = i / 129f * 2 - 1; val b = abs(u); val side = if (u < 0) -1 else 1
                    if (b < 0.82f) { val a = b / 0.82f * 2.45f; o[0] = side * sin(a) * 0.56f; o[1] = -0.26f - cos(a) * 0.56f }
                    else { val k = (b - 0.82f) / 0.18f; o[0] = side * (0.357f - 0.13f * k); o[1] = 0.171f + 0.23f * k }
                    o[2] = 0.9f; o[3] = 0.95f
                }
                i < 190 -> { val k = i - 130; val row = k / 15; o[0] = ((k % 15) / 14f * 2 - 1) * (0.22f - if (row == 3) 0.1f else 0f); o[1] = 0.5f + row * 0.105f; o[2] = 0.85f; o[3] = 0.75f }
                i < 240 -> { val u = (i - 190) / 49f; o[0] = (u * 2 - 1) * 0.24f; o[1] = -0.12f - 0.13f * abs(((u * 3) % 1f) * 2 - 1); o[2] = 0.95f; o[3] = glow }
                i < 320 -> { val k = i - 240; val r = 0.48f * sqrt((k + 0.5f) / 80f); o[0] = cos(k * 2.4f + t * 0.2f) * r; o[1] = -0.26f + sin(k * 2.4f + t * 0.2f) * r; o[2] = 0.6f; o[3] = 0.3f * glow }
                else -> {
                    val k = i - 320; val ray = k % 10; val far = k / 10 / 9f
                    val a = (ray / 9f - 0.5f) * 4.1f
                    val r = 0.76f + 0.3f * far
                    o[0] = sin(a) * r; o[1] = -0.26f - cos(a) * r * 0.86f; o[2] = 0.8f
                    o[3] = (0.15f + 0.85f * sin(t * 2.4f - far * 3f + ray * 0.4f).coerceAtLeast(0f)) * (1 - far * 0.4f)
                }
            }
        }
    },
    /** All is well: a calm little world. */
    CALM { override fun dot(i: Int, t: Float, o: FloatArray) = ball(i, t, o) },
    /** The same one, hard at work. */
    WORK { override fun dot(i: Int, t: Float, o: FloatArray) = ball(i, t, o, true) };

    var level = 0f

    /** Always the same number between 0 and 1 for a dot, and no pattern among them. */
    protected fun grain(i: Int) = CHANCE[i and 4095]

    /** Along the edge of a box with round corners, from 0 to 1 all the way round. */
    protected fun edge(u: Float, w: Float, h: Float, o: FloatArray, soft: Float = 0.2f) {
        // Evenly spread: the long sides get more dots than the short ones.
        val all = 2 * (w + h); var s = u * all * 2 / 2
        val (x, y) = when {
            s < w -> (-w + 2 * s) to -h
            s < w + h -> w to (-h + 2 * (s - w))
            s < 2 * w + h -> (w - 2 * (s - w - h)) to h
            else -> -w to (h - 2 * (s - 2 * w - h))
        }
        // Pulls the corners in.
        val r = soft * h
        val cx = (abs(x) - (w - r)).coerceAtLeast(0f); val cy = (abs(y) - (h - r)).coerceAtLeast(0f)
        if (cx > 0 && cy > 0) { val d = sqrt(cx * cx + cy * cy); o[0] = sign(x) * (w - r + cx / d * r); o[1] = sign(y) * (h - r + cy / d * r) } else { o[0] = x; o[1] = y }
    }
}

/** Something that can be done about it. */
class Deed(val name: String, val icon: String, val act: () -> Unit)

/** One thing about the laptop, with its picture. */
class Matter(val key: String, val pic: Pic, val color: Color, val title: String, val text: String = "", val level: Float = 0f, val deeds: List<Deed> = emptyList())

private val RED = Color(0xFFFF7A6B)
private val AMBER = Color(0xFFFFB87A)
private val MINT = Color(0xFF8FD9C4)
private val GOLD = Color(0xFFF2D27E)
private val SKY = Color(0xFF93B4FF)

/** Worth knowing, and safe to try: nothing here changes or sends anything. */
private val TIPS = listOf(
    "Find a file by what you remember" to "find the pdf I downloaded last week",
    "Catch up in one sentence" to "what did i miss",
    "Your phone's apps, in windows there" to "how do i open my phone apps on the laptop",
    "Forgot a shortcut?" to "how do i take a screenshot",
    "Ask how long it takes" to "is my download done",
    "See what fills the drive" to "show the largest files",
    "It does things by itself" to "what do you do by yourself",
    "Ask what is playing there" to "what is playing",
    "Look at your reminders" to "show my reminders",
)

/** The reminder that rings next: what, when in words, and where the hands of a clock are then. */
class Next(val text: String, val due: Long, val time: String, val face: Float) {
    companion object {
        fun of(c: android.content.Context): Next? = runCatching {
            val r = Reminders.get(c).upcoming().firstOrNull() ?: return null
            val due = r.getLong("due"); val left = due - System.currentTimeMillis() / 1000
            if (left !in 0..7 * 86_400) return null
            of(r.getString("text"), due, left, android.text.format.DateUtils.formatDateTime(c, due * 1000, android.text.format.DateUtils.FORMAT_SHOW_TIME or if (left > 43_200) android.text.format.DateUtils.FORMAT_SHOW_WEEKDAY else 0))
        }.getOrNull()

        fun of(text: String, due: Long, left: Long, at: String): Next {
            val d = java.util.Calendar.getInstance().apply { timeInMillis = due * 1000 }
            return Next(text.replaceFirstChar { it.uppercase() }, due, "$at, in ${if (left < 60) "a moment" else if (left < 86_400) lasting((left / 60).toInt()) else long(left)}", (d.get(java.util.Calendar.HOUR) * 60 + d.get(java.util.Calendar.MINUTE)) / 720f)
        }
    }
}

private fun lasting(min: Int) = when { min < 60 -> "$min min"; min % 60 == 0 -> "${min / 60} h"; else -> "${min / 60} h ${min % 60} min" }

/** What is worth knowing about the laptop right now, the most urgent first. Downloads and renders have a page of their own. */
fun scenes(t: Talk, v: View, a: Acts, next: Next? = null, tip: Int = 0, another: () -> Unit = {}): List<Matter> {
    val m = t.laptop; val x = m.vitals ?: Vitals()
    if (!t.here) return listOf(Matter("away", Pic.CALM, Ink.dim, "Out of reach", "This is how it was when I last heard from it."))
    val talk = { s: String -> { a.say(s); v.tab = Tab.CHAT } }
    val cool = if (x.saver) Deed("Full power", Draw.SPARK) { a.quietly("full power") } else Deed("Cool down", Draw.MOON) { a.quietly("save power") }
    val l = mutableListOf<Matter>()
    t.lines.lastOrNull { it.ask?.open == true && it.picked == null }?.let { q ->
        val ask = q.ask!!
        val deeds = if (ask.options.size > 2) listOf(Deed("Answer", Draw.CHAT) { v.tab = Tab.CHAT })
            else ask.options.mapIndexed { i, o -> Deed(o, Draw.CHECK) { a.pick(ask, i) } } + Deed("Not now", Draw.CLOSE) { a.pick(ask, null) }
        l += Matter("ask ${ask.id}", Pic.ASK, Ink.accent, "Waiting for your answer", q.text, deeds = deeds)
    }
    t.reports.firstOrNull { it.phase == "waiting" }?.let { r ->
        l += Matter("wait ${r.from}", Pic.ASK, Who.colour(r.from), "${r.from} is waiting for you", r.text.ifEmpty { r.task }, deeds = listOf(Deed("Have a look", Draw.NEXT) { v.tab = Tab.DOWNLOADS }))
    }
    val hot = (x.cpu ?: 0) >= 88 || (x.gpu ?: 0) >= 85
    val who = if (x.top.isEmpty()) "" else "${x.top} uses ${x.part}% of the processor."
    if (hot) l += Matter("hot", Pic.HOT, RED, "Running hot, ${x.hot} °C", who.ifEmpty { "Give it some air." }, ((x.hot!! - 70) / 30f).coerceIn(0f, 1f),
        deeds = listOfNotNull(if (x.closes) Deed("Close ${x.top}", Draw.CLOSE, talk("close ${x.top}")) else null, cool))
    if (m.battery != null && m.battery <= 20 && !m.charging) l += Matter("battery", Pic.BATTERY, if (m.battery <= 10) RED else AMBER, "${m.battery}% battery left",
        if (x.lasts != null) "Enough for about ${lasting(x.lasts)} at this pace." else "Plug it in soon.", m.battery / 100f,
        deeds = listOfNotNull(if (x.saver) null else Deed("Save power", Draw.MOON) { a.quietly("save power") }, Deed("Lights out", Draw.SCREEN) { a.quietly("lights out") }))
    if (x.room != null) l += Matter("room", Pic.DRIVE, AMBER, if (x.room < 1) "The drive is full" else "Only ${x.room} GB free", "Large files are the quickest way to more room.", 0.95f, deeds = listOf(Deed("Show the largest", Draw.FOLDER, talk("biggest files"))))
    if (!hot && (x.load ?: 0) >= 70 && who.isNotEmpty()) l += Matter("busy", Pic.WORK, AMBER, "Hard at work, ${x.load}%", who, deeds = listOf(cool))
    val soon = next?.let { it.due - System.currentTimeMillis() / 1000 < 3600 }
    fun remind() { l += Matter("next", Pic.CLOCK, MINT, next!!.text, next.time, next.face, listOf(Deed("All reminders", Draw.CLOCK) { a.more(More.REMINDERS) })) }
    if (soon == true) remind()
    val live = t.way == Way.LOCAL && t.via != Via.BLUE
    val see = Deed("See screen", Draw.SCREEN) { v.page = if (live) Page.LIVE else Page.SCREEN }
    if (m.front.isNotEmpty()) l += Matter("front", Pic.WINDOW, SKY, m.front, "Open on your laptop right now.", deeds = listOf(see, Deed("Lock", Draw.LOCK) { a.quietly("lock") }))
    if (soon == false) remind()
    if (t.unread > 0) t.notices.firstOrNull()?.let { n ->
        val first = listOf(n.app, n.title).filter { it.isNotEmpty() }.distinct().joinToString(": ")
        l += Matter("missed", Pic.BELL, AMBER, if (t.unread == 1) "1 new notification there" else "${t.unread} new notifications there", first,
            deeds = listOf(Deed("Read", Draw.BELL) { v.page = Page.NOTICES }, Deed("Seen", Draw.CHECK) { t.looked() }))
    }
    if (x.saver && !hot) l += Matter("saver", Pic.CALM, MINT, "Saving power", "Slower, but cooler, quieter and longer.", deeds = listOf(cool))
    // The numbers are on the card already, so this only says that there is nothing to do.
    if (l.isEmpty()) l += Matter("calm", Pic.CALM, Ink.accent, "All good", "Nothing needs you right now.", deeds = listOf(see))
    val (what, say) = TIPS[Math.floorMod(tip, TIPS.size)]
    l += Matter("tip", Pic.BULB, GOLD, what, "\u201c$say\u201d", deeds = listOf(Deed("Try it", Draw.CHAT, talk(say)), Deed("Another", Draw.AGAIN, another)))
    return l
}

/** What matters on the laptop right now, in dots, and what can be done about it. A swipe shows the next thing. */
@Composable
fun Now(t: Talk, v: View, a: Acts) {
    val c = androidx.compose.ui.platform.LocalContext.current
    val next by androidx.compose.runtime.produceState<Next?>(null) {
        while (true) { value = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { Next.of(c) }; kotlinx.coroutines.delay(20_000) }
    }
    // Another one every day.
    var tip by androidx.compose.runtime.saveable.rememberSaveable { androidx.compose.runtime.mutableIntStateOf((System.currentTimeMillis() / 86_400_000).toInt()) }
    Scenes(scenes(t, v, a, next, tip) { tip++ }, t.here)
}

@Composable
fun Scenes(l: List<Matter>, live: Boolean = true) {
    var picked by remember { mutableStateOf<String?>(null) }
    // Something more urgent comes to the front by itself.
    LaunchedEffect(l[0].key) { picked = null }
    val at = l.indexOfFirst { it.key == picked }.coerceAtLeast(0)
    val s = l[at]
    val size by rememberUpdatedState(l); val here by rememberUpdatedState(at)
    val level by animateFloatAsState(s.level, spring(0.9f, 60f), label = "level")
    SideEffect { s.pic.level = level }
    val color by animateColorAsState(s.color, tween(900), label = "scene")
    val swipe = Modifier.pointerInput(Unit) {
        var far = 0f
        detectHorizontalDragGestures(onDragStart = { far = 0f }, onDragEnd = {
            if (abs(far) > 40.dp.toPx() && size.size > 1) picked = size[(here + (if (far < 0) 1 else -1) + size.size) % size.size].key
        }) { c, d -> far += d; c.consume() }
    }
    Column(Modifier.fillMaxWidth().then(swipe), Arrangement.spacedBy(14.dp)) {
        Swarm(Modifier.fillMaxWidth().height(172.dp), s.pic, 0.5f, 0.72f, 0, color, if (live) 30 else 10)
        AnimatedContent(s.key, transitionSpec = { (fadeIn(tween(260, 120)) + slideInVertically(tween(320, 90)) { it / 5 }) togetherWith fadeOut(tween(120)) }, label = "words") { key ->
            // While one goes and the other comes, each keeps its own words.
            val keep = remember { mutableStateOf(s) }
            if (key == s.key) keep.value = s
            val x = keep.value
            Column(Modifier.semantics { liveRegion = LiveRegionMode.Polite }, Arrangement.spacedBy(12.dp)) {
                Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    T(x.title, size = 19f, weight = 680, lines = 1)
                    if (x.text.isNotEmpty()) T(x.text, size = 14f, color = Ink.soft, lines = 2)
                }
                if (x.deeds.isNotEmpty()) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                    x.deeds.take(2).forEachIndexed { i, d -> Btn(d.name, Modifier.weight(1f), if (i == 0) Kind.STRONG else Kind.SOLID, d.icon, 46.dp, act = d.act) }
                }
            }
        }
        if (l.size > 1) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(7.dp, Alignment.CenterHorizontally)) {
            for (i in l.indices) {
                val on by animateFloatAsState(if (i == at) 1f else 0f, spring(0.7f, 300f), label = "place")
                Box(Modifier.height(6.dp).width((6 + 14 * on).dp).background(androidx.compose.ui.graphics.lerp(Ink.line, l[i].color, on), CircleShape))
            }
        }
    }
}
