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
import androidx.compose.foundation.layout.fillMaxSize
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
import kotlinx.coroutines.delay
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.pow
import kotlin.math.sign
import kotlin.math.sin
import kotlin.math.sqrt

private const val TURN = (2 * PI).toFloat()

/** The pictures of the card, each out of the same dots. [level] is how full, far or hot it is, from 0 to 1. */
enum class Pic : Form {
    /** A ring that closes, and dots that are drawn into it. */
    GET {
        override fun dot(i: Int, t: Float, o: FloatArray) {
            if (i < 260) {
                val u = (i / 2) / 130f
                val a = u * TURN - TURN / 4
                val w = 0.93f + (i % 2) * 0.1f
                val head = exp(-((u - level) * 26f).pow(2))
                o[0] = cos(a) * w; o[1] = sin(a) * w
                o[2] = 0.85f + 0.6f * head; o[3] = if (u <= level) 0.7f + 0.3f * sin(t * 2.6f - u * 12f) else 0.13f + 0.8f * head
            } else {
                val u = (grain(i) + t * 0.22f) % 1f
                val a = i * 2.4f + u * 1.6f
                val far = 2.15f - 1.05f * u
                o[0] = cos(a) * far; o[1] = sin(a) * far * 0.62f; o[2] = 0.5f + 0.4f * u; o[3] = 0.75f * sin(u * PI.toFloat())
            }
        }
    },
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
    /** All is well: a calm little world. */
    CALM { override fun dot(i: Int, t: Float, o: FloatArray) = ball(i, t, o) },
    /** The same one, hard at work. */
    WORK { override fun dot(i: Int, t: Float, o: FloatArray) = ball(i, t, o, true) },
    DONE { override fun dot(i: Int, t: Float, o: FloatArray) = tick(i, t, o) };

    var level = 0f

    protected fun grain(i: Int) = ((i * 73) % 421) / 421f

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
class Matter(val key: String, val pic: Pic, val color: Color, val title: String, val text: String = "", val level: Float = 0f, val percent: Int? = null, val deeds: List<Deed> = emptyList())

private val RED = Color(0xFFFF7A6B)
private val AMBER = Color(0xFFFFB87A)
private val MINT = Color(0xFF8FD9C4)
private val SKY = Color(0xFF93B4FF)

private fun lasting(min: Int) = when { min < 60 -> "$min min"; min % 60 == 0 -> "${min / 60} h"; else -> "${min / 60} h ${min % 60} min" }

/** Everything worth knowing about the laptop right now, the most urgent first. [ended] is a download that has just finished. */
fun scenes(t: Talk, v: View, a: Acts, ended: Job? = null): List<Matter> {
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
    if (ended != null) l += Matter("done ${ended.id}", Pic.DONE, MINT, "Finished", ended.name, deeds = listOf(Deed("Send here", Draw.PHONE, talk("send ${ended.name} to my phone"))))
    val running = t.jobs.filter { it.active }
    running.firstOrNull()?.let { j ->
        val still = j.phase == "paused"
        val more = if (running.size > 1) "and ${running.size - 1} more" else null
        l += Matter("get ${j.id}", Pic.GET, if (still) Ink.dim else SKY, j.name, listOfNotNull(if (still) "Paused" else j.time(), if (!still && j.speed > 0) "${Job.size(j.speed)}/s" else null, more).joinToString(", "), (j.percent ?: 0) / 100f, j.percent,
            listOfNotNull(if (j.canPause) Deed(if (still) "Go on" else "Pause", if (still) Draw.PLAY else Draw.PAUSE) { a.job(j.id, if (still) "resume" else "pause") } else null,
                if (t.after.isEmpty()) Deed("Then shut down", Draw.MOON) { a.quietly("shut down when it's done") } else Deed("Keep it on", Draw.SUN) { a.quietly("keep it on") }))
    }
    t.reports.firstOrNull { it.active && it.phase == "running" }?.let { r ->
        l += Matter("work ${r.from} ${r.task}", if (r.percent != null) Pic.GET else Pic.WORK, Who.colour(r.from), r.task.ifEmpty { r.from }, listOf(r.from, r.text).filter { it.isNotEmpty() && it != r.task }.joinToString(": "), (r.percent ?: 0) / 100f, r.percent, listOf(Deed("See all", Draw.NEXT) { v.tab = Tab.DOWNLOADS }))
    }
    if (x.room != null) l += Matter("room", Pic.DRIVE, AMBER, if (x.room < 1) "The drive is full" else "Only ${x.room} GB free", "Large files are the quickest way to more room.", 0.95f, deeds = listOf(Deed("Show the largest", Draw.FOLDER, talk("biggest files"))))
    if (!hot && (x.load ?: 0) >= 70 && who.isNotEmpty()) l += Matter("busy", Pic.WORK, AMBER, "Hard at work, ${x.load}%", who, deeds = listOf(cool))
    val live = t.way == Way.LOCAL && t.via != Via.BLUE
    val see = Deed("Show my screen", Draw.SCREEN) { v.page = if (live) Page.LIVE else Page.SCREEN }
    if (m.front.isNotEmpty()) l += Matter("front", Pic.WINDOW, SKY, m.front, "Open on your laptop right now.", deeds = listOf(see, Deed("Lock", Draw.LOCK) { a.quietly("lock") }))
    val rest = listOfNotNull(x.cpu?.let { "$it °C" }, if (x.up > 0) "on for ${long(x.up)}" else null, if (m.charging && x.lasts != null) "battery full in ${lasting(x.lasts)}" else null)
    l += Matter("calm", Pic.CALM, Ink.accent, if (hot || x.room != null) "The rest is fine" else "All good", rest.joinToString(", ").replaceFirstChar { it.uppercase() }, deeds = if (m.front.isEmpty()) listOf(see) else if (x.saver) listOf(cool) else emptyList())
    return l
}

/** What matters on the laptop right now, in dots, and what can be done about it. A swipe shows the next thing. */
@Composable
fun Now(t: Talk, v: View, a: Acts) {
    // A download that was running a moment ago and is done now gets its tick.
    val was = remember { mutableSetOf<String>() }
    var ended by remember { mutableStateOf<Job?>(null) }
    LaunchedEffect(t.jobs) {
        t.jobs.firstOrNull { it.phase == "done" && it.id in was }?.let { ended = it; was -= it.id }
        for (j in t.jobs) if (j.active) was += j.id
    }
    LaunchedEffect(ended) { if (ended != null) { delay(20_000); ended = null } }
    Scenes(scenes(t, v, a, ended), t.here)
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
        Box(Modifier.fillMaxWidth().height(172.dp), Alignment.Center) {
            Swarm(Modifier.fillMaxSize(), s.pic, 0.5f, 0.72f, if (s.pic == Pic.DONE) 1 else 0, color, if (live) 30 else 10)
            if (s.percent != null) Percent(s.percent.toFloat(), 5.dp)
        }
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
