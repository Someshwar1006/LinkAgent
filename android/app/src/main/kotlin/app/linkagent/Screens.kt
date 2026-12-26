package app.linkagent

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import java.text.DateFormat
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** What the screens can ask for. MainActivity does it; pictures for the design use one that does nothing. */
interface Acts {
    fun say(text: String) {}
    /** A command whose answer nobody has to read. */
    fun quietly(text: String) {}
    fun pick(q: Question, n: Int?) {}
    fun job(id: String, act: String) {}
    fun speak() {}
    fun add() {}
    fun more(what: More) {}
    fun load(name: String, size: Long): ImageBitmap? = null
    /** What the laptop shows right now. Takes a moment. Nothing if nobody sees the app. */
    fun look(): Shot? = null
    /** Sideways and without Android's own bars, for the laptop's screen. */
    fun wide(on: Boolean) {}
    fun turn() {}
    fun scan() {}
    /** The live screen, or only the mouse and the keyboard. Opened and closed by the page that shows it. */
    fun remote(picture: Boolean): Remote? = null
    fun paste() {}
    fun mic() {}
    fun share(on: Boolean) {}
    fun step(s: Step) {}
    /** What is in a folder of the laptop, or what is wrong. */
    fun folder(path: String, then: (Shelf?, String) -> Unit) {}
    fun getFolder(s: Shelf) {}
    /** Asks what to do with a file of the laptop. */
    fun file(i: Item) {}
    fun open(m: Move) {}
    /** Plays a video of the laptop here, or lends it to another player on this phone. */
    fun watch(i: Item) {}
    fun lend(i: Item) {}
    fun again(m: Move) {}
    /** Gets the new version of this app from the laptop, or shows Android's question about it. */
    fun update() {}
    /** Sends the laptop's sound here, this phone's sound there, or ends both. */
    fun sound(way: Sound) {}
    /** Asks the laptop and measures how long the answer takes, in milliseconds. */
    suspend fun ping(): Int? = null
    /** Looks for the laptop anew, by every way there is. */
    suspend fun reconnect(): Boolean = true
}

enum class Tab(val label: String, val icon: String) { CHAT("Chat", Draw.CHAT), CONTROLS("Laptop", Draw.SLIDERS), DOWNLOADS("Activity", Draw.DOWN), LINK("Link", Draw.LINK) }
enum class Page { MAIN, SETTINGS, SOUND, PAIR, SCREEN, NOTICES, LIVE, PAD, AUTO, FILES, VOICE, UPDATE, NEWS, HELP, CINEMA, LAMPS }
enum class More { REMINDERS, SOUND, CALLS, ALARMS, NOTES, PHONES, PAIR, CLEAR, FORGET, AI, CLIP_SEND, CLIP_GET, FILE, FIND_FILE, LOCK, DESK, WALLPAPER, WINDOWS, LINK, FILE_SEND, FOLDER_SEND }

/** A question in this app's own look. */
class Ask(val title: String, val text: String = "", val options: List<Pair<String, () -> Unit>>, val strong: Boolean = true, val no: String? = "Cancel", val field: String? = null, val typed: (String) -> Unit = {}, val gone: () -> Unit = {})

/** What is on the screen, apart from what the laptop says. */
class View {
    var page by mutableStateOf(Page.MAIN)
    var tab by mutableStateOf(Tab.CHAT)
    var draft by mutableStateOf(TextFieldValue())
    var type by mutableStateOf(false)
    val asks = androidx.compose.runtime.mutableStateListOf<Ask>()
    var pairing by mutableStateOf("")
    var pairBad by mutableStateOf(false)
    var paired by mutableStateOf(false)
    var name by mutableStateOf("")
    var switches by mutableStateOf<Map<More, Boolean>>(emptyMap())
    var locked by mutableStateOf(false)
    var full by mutableStateOf<Shot?>(null)
    /** The video that plays, and those that were found last. */
    var film by mutableStateOf<Item?>(null)
    var films: List<Item>? = null
    /** Where the files page was last. */
    var folder = ""
    /** Goes up to begin again. */
    var tries by mutableStateOf(0)
    /** What the volume keys do while slides are shown: true is the next one. */
    var slides: ((Boolean) -> Unit)? = null
    /** Counts how often somebody came back after a while. The conversation then starts at its end. */
    var back by mutableStateOf(0)
    /** What the user still has to allow, and whether that was put off. */
    var steps by mutableStateOf<List<Step>>(emptyList())
    var later by mutableStateOf(false)
    /** Something was copied on this phone that the laptop does not have. */
    var copied by mutableStateOf(false)
    /** Where the finger was, and where the open page came from. */
    var spot = androidx.compose.ui.graphics.TransformOrigin.Center
    var from = androidx.compose.ui.graphics.TransformOrigin.Center
}

@Composable
fun App(t: Talk, v: View, a: Acts) = Box(Modifier.fillMaxSize().background(Ink.back).pointerInput(Unit) {
    // Where the last finger came down: what it opens grows from there.
    awaitEachGesture { val d = awaitFirstDown(false, androidx.compose.ui.input.pointer.PointerEventPass.Initial); v.spot = androidx.compose.ui.graphics.TransformOrigin(d.position.x / size.width, d.position.y / size.height) }
}) {
    val main = rememberSaveableStateHolder()
    AnimatedContent(if (v.locked) null else if (!v.paired) Page.PAIR else v.page, transitionSpec = {
        // Pages grow out of what was touched, and go back into it.
        val back = targetState == Page.MAIN
        val move = androidx.compose.animation.core.spring<Float>(0.86f, 300f)
        if (!back) v.from = v.spot
        if (back) (fadeIn(tween(240)) + scaleIn(move, 1.08f, v.from)) togetherWith (fadeOut(tween(200)) + scaleOut(tween(280), 0.3f, v.from))
        else (fadeIn(tween(200)) + scaleIn(move, 0.3f, v.from)) togetherWith (fadeOut(tween(260)) + scaleOut(tween(300), 1.08f, v.from))
    }, label = "page") { p ->
        when (p) {
            null -> Locked(a)
            Page.PAIR -> PairPage(v, a)
            Page.SETTINGS -> SettingsPage(v, a)
            Page.SOUND -> SoundPage(t, v, a)
            Page.SCREEN -> ScreenPage(v, a)
            Page.NOTICES -> NoticesPage(t, v, a)
            Page.AUTO -> AutoPage(t, v, a)
            Page.FILES -> FilesPage(v, a)
            Page.UPDATE -> UpdatePage(v, a)
            Page.NEWS -> NewsPage(v)
            Page.HELP -> HelpPage(v)
            Page.CINEMA -> CinemaPage(t, v, a)
            Page.LAMPS -> LampsPage(t, v, a)
            Page.VOICE -> { val c = androidx.compose.ui.platform.LocalContext.current; VoicePage(t, v, a, remember { Hearing(c.applicationContext) }) }
            Page.LIVE -> androidx.compose.runtime.key(v.tries) { LivePage(v, a) }
            Page.PAD -> androidx.compose.runtime.key(v.tries) { PadPage(v, a) }
            // It is where it was when a page over it closes.
            Page.MAIN -> main.SaveableStateProvider("main") { Main(t, v, a) }
        }
    }
    BackHandler(v.film != null || v.full != null || v.asks.isNotEmpty() || (v.paired && (v.page != Page.MAIN || v.tab != Tab.CHAT))) {
        when {
            v.film != null -> v.film = null
            v.full != null -> v.full = null
            v.asks.isNotEmpty() -> v.asks.removeAt(v.asks.lastIndex).gone()
            v.page == Page.NEWS || v.page == Page.HELP -> v.page = Page.SETTINGS
            v.page != Page.MAIN -> v.page = Page.MAIN
            else -> v.tab = Tab.CHAT
        }
    }
    Sheet(v)
    v.full?.let { Full(it) { v.full = null } }
    v.film?.let { FilmPage(it, a) { v.film = null } }
}

@Composable
private fun Main(t: Talk, v: View, a: Acts) = Column(Modifier.fillMaxSize()) {
    Box(Modifier.weight(1f)) {
        val tabs = rememberSaveableStateHolder()
        AnimatedContent(v.tab, transitionSpec = {
            val way = if (targetState > initialState) 1 else -1
            val move = androidx.compose.animation.core.spring<androidx.compose.ui.unit.IntOffset>(0.86f, 420f)
            (fadeIn(tween(220)) + slideInHorizontally(move) { way * it / 5 } + scaleIn(tween(260), 0.97f)) togetherWith (fadeOut(tween(120)) + slideOutHorizontally(move) { -way * it / 6 } + scaleOut(tween(160), 0.98f))
        }, label = "tab") {
            tabs.SaveableStateProvider(it) {
                when (it) {
                    Tab.CHAT -> ChatPage(t, v, a)
                    Tab.CONTROLS -> ControlsPage(t, v, a)
                    Tab.DOWNLOADS -> DownloadsPage(t, v, a)
                    Tab.LINK -> LinkPage(t, v, a)
                }
            }
        }
    }
    val typing = WindowInsets.ime.getBottom(androidx.compose.ui.platform.LocalDensity.current) > 0
    if (!typing) Dock(t, v)
}

/** The four pages. A lit field of dots glides to the one that is open. */
@Composable
private fun Dock(t: Talk, v: View) = BoxWithConstraints(Modifier.fillMaxWidth().background(Ink.back).navigationBarsPadding().padding(16.dp, 4.dp, 16.dp, 8.dp).height(62.dp).background(Ink.card, RoundedCornerShape(31.dp)).border(1.dp, Ink.hair, RoundedCornerShape(31.dp))) {
    val one = maxWidth / Tab.entries.size
    // Its front runs ahead and its back follows, like a drop.
    val last = remember { intArrayOf(v.tab.ordinal, 1) }
    if (last[0] != v.tab.ordinal) { last[1] = if (v.tab.ordinal > last[0]) 1 else -1; last[0] = v.tab.ordinal }
    val fast = androidx.compose.animation.core.spring<androidx.compose.ui.unit.Dp>(0.74f, 620f)
    val slow = androidx.compose.animation.core.spring<androidx.compose.ui.unit.Dp>(0.8f, 210f)
    val left by animateDpAsState(one * v.tab.ordinal, if (last[1] > 0) slow else fast, label = "left")
    val right by animateDpAsState(one * (v.tab.ordinal + 1), if (last[1] > 0) fast else slow, label = "right")
    Box(Modifier.offset(left + 5.dp, 5.dp).size((right - left - 10.dp).coerceAtLeast(20.dp), 52.dp).background(Brush.horizontalGradient(listOf(Ink.button, androidx.compose.ui.graphics.lerp(Ink.button, Ink.accent, 0.22f))), RoundedCornerShape(26.dp)))
    Row(Modifier.fillMaxSize()) {
        for (x in Tab.entries) {
            val on = x == v.tab
            val ink by animateColorAsState(if (on) Ink.accent else Ink.dim, label = "ink")
            val up by animateFloatAsState(if (on) 1f else 0f, androidx.compose.animation.core.spring(0.5f, 500f), label = "up")
            Column(Modifier.weight(1f).fillMaxSize().press(x.label, RoundedCornerShape(31.dp)) { v.tab = x }, Arrangement.spacedBy(2.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                Box(Modifier.graphicsLayer { translationY = -1.5.dp.toPx() * up; scaleX = 1f + 0.08f * up; scaleY = scaleX }) {
                    Icon(x.icon, color = ink)
                    val spot = when (x) { Tab.DOWNLOADS -> if (t.jobs.any { it.active }) Ink.accent else t.reports.firstOrNull { it.active }?.let { Who.colour(it.from) }; Tab.LINK -> if (t.way == null) null else if (t.here) Ink.good else Ink.bad; else -> null }
                    if (spot != null) Box(Modifier.align(Alignment.TopEnd).size(7.dp).background(spot, CircleShape))
                }
                T(x.label, size = 12f, weight = 600, color = ink, lines = 1)
            }
        }
    }
}

/** Title and artist, which the laptop sends as one text. */
fun song(s: String): Pair<String, String> = s.split(" by ", " - ", limit = 2).let { it[0].trim() to it.getOrElse(1) { "" }.trim() }

fun wayText(t: Talk): Pair<String, Color> = when (t.way) {
    null -> "Looking for the laptop" to Ink.dim
    Way.LOCAL -> when (t.via) { Via.CABLE -> "Connected by cable"; Via.BLUE -> "Connected over Bluetooth"; else -> "Connected, same Wi-Fi" } to Ink.good
    Way.RELAY -> "Connected over the internet" to Ink.good
    Way.ASLEEP -> "The laptop is asleep" to Ink.dim
    Way.OFFLINE -> "Laptop off or offline" to Ink.bad
    Way.NO_RELAY -> "The laptop is not near" to Ink.bad
    Way.NO_NETWORK -> "This phone has no connection" to Ink.bad
    Way.REFUSED -> "The laptop no longer knows this phone" to Ink.bad
}

fun clock(at: Long): String {
    val d = Date(at * 1000)
    val day = SimpleDateFormat("yyyyMMdd", Locale.US)
    val t = DateFormat.getTimeInstance(DateFormat.SHORT).format(d)
    return if (day.format(d) == day.format(Date())) t else SimpleDateFormat("d MMM", Locale.getDefault()).format(d) + ", " + t
}

@Composable
fun Head(title: String, sub: String?, back: (() -> Unit)? = null) = Row(Modifier.fillMaxWidth().padding(top = 14.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
    if (back != null) Round(Draw.BACK, "Back", Modifier.padding(end = 4.dp), back = Color.Transparent, act = back)
    Column {
        T(title, Modifier.semantics { heading() }, size = 28f, weight = 650)
        if (sub != null) T(sub, size = 14f, color = Ink.dim)
    }
}

@Composable
fun Rule() = Box(Modifier.fillMaxWidth().height(1.dp).background(Ink.hair))

/** What programs on the laptop announced. It stays in the app and never rings. */
@Composable
private fun NoticesPage(t: Talk, v: View, a: Acts) = Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
    val list = t.notices
    LaunchedEffect(list.firstOrNull()?.rev) { t.looked() }
    Row(Modifier.fillMaxWidth().padding(8.dp, 0.dp, 20.dp, 0.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { Head("Notifications", "From the laptop. They only show here.") { v.page = Page.MAIN } }
        if (list.isNotEmpty()) Btn("Clear", kind = Kind.OUTLINE, height = 40.dp) { t.clearNotices(); a.quietly("clear laptop notifications") }
    }
    if (list.isEmpty()) Column(Modifier.weight(1f).fillMaxWidth().padding(32.dp), Arrangement.spacedBy(10.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        Core(Modifier.size(150.dp), if (t.here) Mood.IDLE else Mood.AWAY)
        T("Nothing new", size = 22f, weight = 650, align = TextAlign.Center)
        T("When a program on the laptop announces something, you can read it here.", color = Ink.dim, align = TextAlign.Center)
    } else LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = androidx.compose.foundation.layout.PaddingValues(20.dp, 10.dp, 20.dp, 24.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        items(list, { it.id }) { n ->
            Column(Modifier.fillMaxWidth().animateItem().background(Ink.card, RoundedCornerShape(20.dp)).padding(16.dp, 12.dp), Arrangement.spacedBy(3.dp)) {
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                    T(n.app, Modifier.weight(1f), size = 13f, weight = 600, color = Ink.accent, lines = 1)
                    T(clock(n.at), size = 13f, color = Ink.dim, lines = 1)
                }
                if (n.title.isNotEmpty()) T(n.title, size = 16f, weight = 600, lines = 2)
                if (n.text.isNotEmpty()) SelectionContainer { T(n.text, size = 15f, color = Ink.soft, lines = 6) }
            }
        }
    }
}

/** How a part is told on the phone: picture, name and what it does. One that this app does not know yet speaks for itself. */
private fun part(p: Auto) = when (p.name) {
    "power" -> Triple(Draw.SUN, "Power cuts", "Dims the laptop, tells how long it lasts, sleeps in time")
    "data" -> Triple(Draw.SPOT, "Save mobile data", "Big downloads wait while the laptop uses your hotspot")
    "codes" -> Triple(Draw.KEYS, "One-time codes", "From your messages, ready to paste on the laptop")
    "battery" -> Triple(Draw.PHONE, "Phone battery", "The laptop tells you when this phone is low or full")
    "games" -> Triple(Draw.GAMES, "Quiet games", "No notifications on the laptop while you play")
    "clipboard" -> Triple(Draw.CLIP, "Copy there, paste here", "What you copy on the laptop waits on this phone")
    "notices" -> Triple(Draw.BELL, "Laptop notifications", "Only inside this app, behind the bell")
    "brief" -> Triple(Draw.CLOCK, "Morning overview", "Bills, parcels and reminders at a glance")
    "nudges" -> Triple(Draw.CHAT, "Waiting for you", "Reminds you of people you have not answered")
    "summaries" -> Triple(Draw.SPARK, "Short versions", "Long chats in a sentence, made on the laptop only")
    "progress" -> Triple(Draw.DOWN, "Progress on F1 to F12", "Downloads and renders fill the keyboard's top row")
    "signals" -> Triple(Draw.BELL, "Keyboard alerts", "Green for a call, Esc for a message, red for heat")
    "gamekeys" -> Triple(Draw.GAMES, "Game lights", "The keys for playing light up")
    "wallkeys" -> Triple(Draw.IMAGE, "Wallpaper colours", "The keyboard matches a new wallpaper")
    "lockdark" -> Triple(Draw.LOCK, "Dark when locked", "Keyboard and mouse rest with the laptop")
    "updates" -> Triple(Draw.AGAIN, "App updates", "This app gets new versions from the laptop")
    else -> Triple(Draw.SPARK, p.text, "")
}

/** What happens without being asked. Each has a switch. */
@Composable
private fun AutoPage(t: Talk, v: View, a: Acts) = Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
    Row(Modifier.padding(8.dp, 0.dp, 20.dp, 0.dp)) { Head("By itself", "What the laptop does without being asked.") { v.page = Page.MAIN } }
    Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(20.dp, 10.dp, 20.dp, 24.dp), Arrangement.spacedBy(10.dp)) {
        if (t.auto.isEmpty()) T("Shows up as soon as the laptop is connected.", color = Ink.dim)
        else Field(41, 7, Modifier.padding(6.dp, 4.dp, 6.dp, 10.dp), color = Color(0xFFF2D27E)) { x, y, now -> Pics.sparks(x, y, now, 41, 7) }
        for (p in t.auto) {
            val flip = { a.quietly("auto ${p.name} ${if (p.on) "off" else "on"}") }
            val (icon, title, text) = part(p)
            val ink by animateColorAsState(if (p.on) Ink.accent else Ink.dim, label = "part")
            Row(Modifier.rise(1 + t.auto.indexOf(p)).fillMaxWidth().background(Ink.card, RoundedCornerShape(20.dp)).padding(14.dp, 12.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                Box(Modifier.size(42.dp).background(Ink.button, RoundedCornerShape(14.dp)), Alignment.Center) { Icon(icon, color = ink) }
                Column(Modifier.weight(1f)) { T(title, size = 16f, weight = 600, color = if (p.on) Ink.text else Ink.dim); if (text.isNotEmpty()) T(text, size = 13f, color = Ink.dim) }
                Switch(p.on, title) { flip() }
            }
        }
    }
}

/** What plays right now, or did last. */
@Composable
fun Playing(p: Player, a: Acts) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    Row(horizontalArrangement = Arrangement.spacedBy(18.dp), verticalAlignment = Alignment.CenterVertically) {
        Vinyl(Modifier.size(116.dp), p.playing)
        Column(Modifier.weight(1f), Arrangement.spacedBy(12.dp)) {
            val (title, who) = song(p.title)
            Column {
                T(p.name + if (p.playing) "" else ", paused", size = 13f, weight = 600, color = Ink.accent, lines = 1)
                T(title.ifEmpty { "Playing on the laptop" }, size = 18f, weight = 650, lines = 2)
                if (who.isNotEmpty()) T(who, size = 14f, color = Ink.dim, lines = 1)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                // A film or a video has no next one, but parts worth hearing again.
                if (p.skips) Round(Draw.PREV, "Previous", solid = true) { a.quietly("previous ${p.name}") } else Round(Draw.AGAIN, "10 seconds back") { a.quietly("rewind 10 seconds on ${p.name}") }
                Round(if (p.playing) Draw.PAUSE else Draw.PLAY, if (p.playing) "Pause" else "Play", size = 56.dp, back = Ink.accent, ink = Ink.ink, solid = true) { a.quietly((if (p.playing) "pause " else "play ") + p.name) }
                if (p.skips) Round(Draw.SKIP, "Next", solid = true) { a.quietly("next ${p.name}") } else Round(Draw.AHEAD, "10 seconds ahead") { a.quietly("skip 10 seconds on ${p.name}") }
            }
        }
    }
    if (p.long > 0) Place(p) { a.quietly("jump to $it seconds on ${p.name}") }
}

/** Another program that plays or could go on. */
@Composable
fun Beside(p: Player, a: Acts) = Row(Modifier.fillMaxWidth().background(Ink.field, RoundedCornerShape(18.dp)).padding(16.dp, 8.dp, 8.dp, 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
    Column(Modifier.weight(1f)) {
        T(p.name + if (p.playing) "" else ", paused", size = 13f, weight = 600, color = Ink.accent, lines = 1)
        if (p.title.isNotEmpty()) T(p.title, size = 15f, weight = 500, lines = 1)
    }
    if (p.skips) Round(Draw.SKIP, "Next on ${p.name}", back = Color.Transparent, ink = Ink.soft, solid = true) { a.quietly("next ${p.name}") }
    Round(if (p.playing) Draw.PAUSE else Draw.PLAY, (if (p.playing) "Pause " else "Play ") + p.name, solid = true) { a.quietly((if (p.playing) "pause " else "play ") + p.name) }
}

/** What kind of file it is, and how it ended. */
@Composable
private fun Badge(j: Job) {
    val (icon, color) = kindOf(j.name)
    Box(Modifier.size(46.dp)) {
        Box(Modifier.size(42.dp).background(androidx.compose.ui.graphics.lerp(Ink.card, color, 0.2f), RoundedCornerShape(14.dp)), Alignment.Center) { Icon(icon, color = color) }
        if (!j.active) Box(Modifier.align(Alignment.BottomEnd).size(19.dp).background(if (j.phase == "done") Ink.good else Ink.bad, CircleShape), Alignment.Center) { Icon(if (j.phase == "done") Draw.CHECK else Draw.CLOSE, color = Ink.ink, size = 13.dp, stroke = 3f) }
    }
}

@Composable
private fun DownloadsPage(t: Talk, v: View, a: Acts) {
    val running = t.jobs.filter { it.active }
    val over = t.jobs.filter { !it.active }
    // What programs do counts as much as what is downloaded.
    val (works, told) = t.reports.partition { it.active }
    Column(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.weight(1f).statusBarsPadding(), contentPadding = androidx.compose.foundation.layout.PaddingValues(20.dp, 0.dp, 20.dp, 20.dp), verticalArrangement = Arrangement.spacedBy(20.dp)) {
            item {
                val end = running.mapNotNull { it.left }.maxOrNull()?.let { ". The last one ends at about ${clock(System.currentTimeMillis() / 1000 + it)}" } ?: ""
                val n = running.size + works.count { it.phase == "running" }
                val wait = works.count { it.phase == "waiting" }
                Head("Activity", if (n > 0) "$n running$end${if (wait > 0) ", $wait waiting" else ""}.".replace("., ", ", ") else if (wait > 0) "$wait waiting." else "Nothing is running right now.")
            }
            item("pool") {
                val j = running.firstOrNull()
                val r = if (j == null) works.firstOrNull() else null
                val ask = { q: String -> { a.say(q); v.tab = Tab.CHAT } }
                val mint = Color(0xFF8FD9C4)
                val color = if (r != null) Who.colour(r.from) else if (j == null) mint else if (j.phase == "paused") Ink.dim else kindOf(j.name).second
                val shape = RoundedCornerShape(28.dp)
                Column(Modifier.animateItem().fillMaxWidth().background(Brush.verticalGradient(listOf(androidx.compose.ui.graphics.lerp(Ink.card, color, 0.1f), Ink.card)), shape).border(1.dp, androidx.compose.ui.graphics.lerp(Ink.hair, color, 0.2f), shape).padding(18.dp), Arrangement.spacedBy(16.dp)) {
                    if (j != null) Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.Bottom) {
                        if (j.percent != null) Percent(j.percent.toFloat(), 10.dp) else Working()
                        Column(horizontalAlignment = Alignment.End) {
                            j.time()?.let { T(it, weight = 600) }
                            T(if (j.phase == "paused") "Paused" else if (j.speed > 0) "${Job.size(j.speed)}/s" else "", size = 14f, color = Ink.soft)
                        }
                    }
                    if (r != null) Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.Bottom) {
                        if (r.percent != null) Percent(r.percent.toFloat(), 10.dp) else Working()
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) { Mark(color, Modifier.size(22.dp), true); T(r.from, size = 15f, weight = 650, color = color, lines = 1) }
                    }
                    // It rains harder the faster it comes: a light rain at 100 kB a second, a heavy one from 10 MB on.
                    val fast = when { r != null -> if (r.phase == "running") 0.55f else 0f; j == null -> 0.12f; j.phase == "paused" -> 0f; j.speed <= 0 -> 0.4f; else -> (kotlin.math.log10(j.speed / 100_000f) / 2f).coerceIn(0.15f, 1f) }
                    Pool((j?.percent ?: r?.percent ?: 0) / 100f, fast, color)
                    if (j != null) Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            T(j.name, weight = 600, lines = 1)
                            T(listOfNotNull(if (j.total > 0) "${Job.size(j.done)} of ${Job.size(j.total)}" else null, j.by.ifEmpty { null }).joinToString(", "), size = 14f, color = Ink.dim, lines = 1)
                        }
                        if (j.canPause) Round(if (j.phase == "paused") Draw.PLAY else Draw.PAUSE, if (j.phase == "paused") "Go on" else "Pause") { a.job(j.id, if (j.phase == "paused") "resume" else "pause") }
                        if (j.canCancel) Round(Draw.CLOSE, "Cancel") { a.job(j.id, "cancel") }
                    } else if (r != null) Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                        T(r.task.ifEmpty { r.from }, weight = 600, lines = 2)
                        val said = listOfNotNull(if (r.phase == "waiting") "Waiting" else null, r.text.ifEmpty { null }).joinToString(". ")
                        if (said.isNotEmpty()) T(said, size = 14f, color = Ink.soft, lines = 3)
                        T("Last heard at ${clock(r.at)}", size = 12.5f, color = Ink.dim, lines = 1)
                    } else Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                        T("Paste a link below and watch it fill up. Downloads you start on the laptop land here too.", size = 14f, color = Ink.soft)
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Btn("Latest files", Modifier.weight(1f), icon = Draw.CLOCK, height = 46.dp, act = ask("what did i download last"))
                            Btn("Browse", Modifier.weight(1f), icon = Draw.FOLDER, height = 46.dp) { v.page = Page.FILES }
                        }
                    }
                }
            }
            items(if (running.isEmpty()) works.drop(1) else works, { "r ${it.from} ${it.task}" }) { r -> Box(Modifier.animateItem()) { ReportCard(r) } }
            items(running.drop(1), { it.id }) { j ->
                Column(Modifier.animateItem().fillMaxWidth().background(Ink.card, RoundedCornerShape(22.dp)).padding(14.dp, 12.dp), Arrangement.spacedBy(12.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Badge(j)
                        Column(Modifier.weight(1f)) { T(j.name, size = 15f, weight = 600, lines = 1); T(listOfNotNull(j.by.ifEmpty { null }, j.time() ?: j.detail()).joinToString(", "), size = 13f, color = Ink.dim, lines = 1) }
                        if (j.percent != null) Percent(j.percent.toFloat(), 3.4.dp, color = Ink.soft)
                        if (j.canPause) Round(if (j.phase == "paused") Draw.PLAY else Draw.PAUSE, if (j.phase == "paused") "Go on" else "Pause", size = 44.dp) { a.job(j.id, if (j.phase == "paused") "resume" else "pause") }
                    }
                    if (j.percent != null) Dots(j.percent.toFloat(), off = j.phase == "paused")
                }
            }
            if (running.isNotEmpty()) item {
                Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
                    Rule()
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) { T("Shut down when all are done", size = 15f, weight = 600); T("The laptop stays awake until then", size = 13f, color = Ink.dim) }
                        Switch(t.after.isNotEmpty(), "Shut down when all are done") { a.say(if (it) "shut down when it's done" else "keep it on") }
                    }
                }
            }
            if (told.isNotEmpty()) item { T("Agents and builds", Modifier.padding(top = 4.dp).semantics { heading() }, size = 14f, weight = 600, color = Ink.dim) }
            items(told, { "r ${it.from} ${it.task}" }) { r -> Box(Modifier.animateItem()) { ReportCard(r) } }
            if (over.isNotEmpty()) item { T("Earlier", Modifier.padding(top = 4.dp).semantics { heading() }, size = 14f, weight = 600, color = Ink.dim) }
            items(over, { it.id }) { j ->
                Row(Modifier.animateItem().fillMaxWidth().background(Ink.card, RoundedCornerShape(22.dp)).padding(14.dp, 12.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    Badge(j)
                    Column(Modifier.weight(1f)) { T(j.name, size = 15f, weight = 600, lines = 1); T(j.detail(), size = 13f, color = Ink.dim, lines = 2) }
                    if (j.phase == "failed" && j.by == "LinkAgent") Btn("Try again", kind = Kind.OUTLINE, height = 44.dp) { a.job(j.id, "resume") }
                    else if (j.phase == "done" && j.total > 0) Btn("Send here", kind = Kind.OUTLINE, height = 44.dp) { a.say("send ${j.name} to my phone") }
                }
            }
        }
        var link by remember { mutableStateOf("") }
        val ok = Regex("(https?://|magnet:\\?)\\S+", RegexOption.IGNORE_CASE).matches(link.trim())
        val go = { if (ok) { a.say("download ${link.trim()}"); link = "" } }
        Row(Modifier.fillMaxWidth().imePadding().padding(16.dp, 6.dp, 16.dp, 10.dp).background(Ink.field, RoundedCornerShape(28.dp)).padding(20.dp, 4.dp, 4.dp, 4.dp), verticalAlignment = Alignment.CenterVertically) {
            BasicTextField(link, { link = it }, Modifier.weight(1f), textStyle = style(), cursorBrush = SolidColor(Ink.accent), singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = androidx.compose.ui.text.input.KeyboardType.Uri, imeAction = ImeAction.Go), keyboardActions = KeyboardActions(onGo = { go() }),
                decorationBox = { inner -> Box { if (link.isEmpty()) T("Paste a link or a magnet link", color = Ink.dim, lines = 1); inner() } })
            Round(Draw.DOWN, "Download it on the laptop", back = if (ok) Ink.accent else Ink.button, ink = if (ok) Ink.ink else Ink.dim) { go() }
        }
    }
}

@Composable
fun Option(icon: String, title: String, sub: String? = null, switch: Boolean? = null, bad: Boolean = false, act: () -> Unit) =
    Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).press(null, RoundedCornerShape(16.dp), act = act).padding(12.dp, 10.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
        Icon(icon, color = if (bad) Ink.bad else Ink.accent)
        Column(Modifier.weight(1f)) { T(title, size = 16f, weight = 500, color = if (bad) Ink.bad else Ink.text); if (sub != null) T(sub, size = 13f, color = Ink.dim) }
        if (switch != null) Switch(switch, title) { act() } else Icon(Draw.NEXT, color = Ink.line, size = 18.dp)
    }

@Composable
private fun SettingsPage(v: View, a: Acts) = Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).statusBarsPadding().navigationBarsPadding().padding(8.dp, 0.dp, 8.dp, 24.dp), Arrangement.spacedBy(2.dp)) {
    val on = v.switches
    @Composable fun Group(name: String) = T(name, Modifier.padding(12.dp, 18.dp, 12.dp, 4.dp).semantics { heading() }, size = 13f, weight = 600, color = Ink.dim)
    Row(Modifier.padding(start = 2.dp)) { Head("Settings", null) { v.page = Page.MAIN } }
    if (v.steps.isNotEmpty()) {
        Group("Finish setting up")
        Column(Modifier.padding(4.dp, 0.dp).background(Ink.card, RoundedCornerShape(22.dp)).padding(4.dp)) { for (s in v.steps) Option(s.icon, s.title, s.text) { a.step(s) } }
    }
    Group("LinkAgent")
    Option(Draw.CHAT, "How to use", "What you can say and do, with examples to try") { v.page = Page.HELP }
    Option(Draw.SPARK, "What's new", "Version ${RELEASES[0].version}, and those before it") { v.page = Page.NEWS }
    Group("Together")
    Option(Draw.LINK, "Always connected", "Finds the laptop by itself, also from your pocket", on[More.LINK] == true) { a.more(More.LINK) }
    Option(Draw.SPARK, "What happens by itself", "Power cuts, codes, quiet games and more") { v.page = Page.AUTO }
    Option(Draw.HEAD, "Soundbridge", "Hear the laptop here, or this phone there") { v.page = Page.SOUND }
    Option(Draw.BELL, "Notifications on the laptop", "Read and answer them there. One-time codes get a copy button", on[More.NOTES] == true) { a.more(More.NOTES) }
    Option(Draw.CALL, "Calls on the laptop", "See who calls, answer or reject. Music pauses", on[More.CALLS] == true) { a.more(More.CALLS) }
    Option(Draw.CLOCK, "Alarms on the laptop", "Stop or snooze them there", on[More.ALARMS] == true) { a.more(More.ALARMS) }
    Option(Draw.SCREEN, "Phone apps without the cable", "They open on the laptop over the Wi-Fi too", on[More.WINDOWS] == true) { a.more(More.WINDOWS) }
    Option(Draw.FILE, "Save files without asking", "What the laptop sends goes straight to Download", on[More.FILE] == true) { a.more(More.FILE) }
    Group("On this phone")
    Option(Draw.CLOCK, "Reminders") { a.more(More.REMINDERS) }
    Option(Draw.MOON, "Charger display", "Clock, downloads and music while it charges") { a.more(More.DESK) }
    Option(Draw.IMAGE, "Living wallpaper", "The dotted landscape, with the light of right now") { a.more(More.WALLPAPER) }
    Option(Draw.FINGER, "Lock with fingerprint", "Asked each time the app is opened", on[More.LOCK] == true) { a.more(More.LOCK) }
    Group("Laptop")
    Option(Draw.SPARK, "AI usage", "How much of the free limit is used") { a.more(More.AI) }
    Option(Draw.PHONE, "Paired phones", "Lock out a lost one") { a.more(More.PHONES) }
    Option(Draw.LAPTOP, "Pair another laptop") { a.more(More.PAIR) }
    Option(Draw.CHAT, "Clear the conversation on this phone") { a.more(More.CLEAR) }
    Option(Draw.CLOSE, "Forget this laptop", bad = true) { a.more(More.FORGET) }
}

@Composable
private fun PairPage(v: View, a: Acts) = Box(Modifier.fillMaxSize()) {
    Landscape(R.drawable.scene_tall, Modifier.fillMaxSize())
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to Color.Transparent, 0.42f to Color(0x550B0D18), 0.62f to Color(0xF20B0D18), 1f to Ink.back)))
    Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().navigationBarsPadding().padding(24.dp, 0.dp, 24.dp, 20.dp), Arrangement.spacedBy(16.dp)) {
        T("Your laptop, in your pocket", Modifier.semantics { heading() }, size = 32f, weight = 650)
        T("On the laptop, run ./linkagent pair in the LinkAgent folder. Then scan the code it shows. Both have to be on the same Wi-Fi for this.", color = Ink.soft)
        if (v.pairing.isNotEmpty()) T(v.pairing, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, color = if (v.pairBad) Ink.bad else Ink.accent, weight = 500)
        Btn("Scan the code", Modifier.fillMaxWidth(), Kind.STRONG, height = 56.dp) { a.scan() }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Btn("Type it instead", Modifier.weight(1f), height = 52.dp) { a.paste() }
            if (v.name.isNotEmpty()) Btn("Keep ${v.name}", Modifier.weight(1f), height = 52.dp) { v.paired = true; v.page = Page.MAIN }
        }
    }
}

@Composable
private fun Locked(a: Acts) = Box(Modifier.fillMaxSize()) {
    Landscape(R.drawable.scene_tall, Modifier.fillMaxSize())
    Btn("Unlock", Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(24.dp).fillMaxWidth(), Kind.STRONG, Draw.FINGER, 56.dp) { a.more(More.LOCK) }
}

@Composable
private fun Sheet(v: View) {
    val q = v.asks.lastOrNull()
    var shown by remember { mutableStateOf<Ask?>(null) }
    if (q != null) shown = q
    AnimatedVisibility(q != null, enter = fadeIn(), exit = fadeOut()) {
        Box(Modifier.fillMaxSize().background(Color(0xB3000000)).clickable(remember { MutableInteractionSource() }, null) { v.asks.removeLastOrNull()?.gone?.invoke() })
    }
    Box(Modifier.fillMaxSize(), Alignment.BottomCenter) {
        AnimatedVisibility(q != null, enter = slideInVertically(androidx.compose.animation.core.spring(0.82f, 320f)) { it }, exit = slideOutVertically(tween(180)) { it }) {
            val s = shown ?: return@AnimatedVisibility
            Column(
                Modifier.fillMaxWidth().widthIn(max = 560.dp).background(Color(0xFF14172A), RoundedCornerShape(28.dp, 28.dp, 0.dp, 0.dp)).clickable(remember { MutableInteractionSource() }, null) {}
                    .navigationBarsPadding().imePadding().verticalScroll(rememberScrollState()).padding(22.dp), Arrangement.spacedBy(12.dp),
            ) {
                T(s.title, Modifier.semantics { heading() }, size = 20f, weight = 650)
                if (s.text.isNotEmpty()) T(s.text, color = Ink.soft, size = 15f)
                var typed by remember(s) { mutableStateOf("") }
                if (s.field != null) {
                    val f = remember { FocusRequester() }
                    LaunchedEffect(s) { runCatching { f.requestFocus() } }
                    BasicTextField(typed, { typed = it }, Modifier.fillMaxWidth().background(Ink.field, RoundedCornerShape(16.dp)).padding(18.dp, 16.dp).focusRequester(f), textStyle = style(), cursorBrush = SolidColor(Ink.accent), maxLines = 4,
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { if (typed.isNotBlank()) { v.asks.remove(s); s.typed(typed.trim()) } }),
                        decorationBox = { inner -> Box { if (typed.isEmpty()) T(s.field, color = Ink.dim, lines = 1); inner() } })
                }
                Spacer(Modifier.height(2.dp))
                s.options.forEachIndexed { i, (label, act) ->
                    Btn(label, Modifier.fillMaxWidth(), if (s.strong && i == 0) Kind.STRONG else Kind.SOLID, height = 52.dp) { v.asks.remove(s); if (s.field != null) { if (typed.isNotBlank()) s.typed(typed.trim()) } else act() }
                }
                if (s.no != null) Btn(s.no, Modifier.fillMaxWidth(), Kind.PLAIN, height = 48.dp) { v.asks.remove(s); s.gone() }
            }
        }
    }
}

