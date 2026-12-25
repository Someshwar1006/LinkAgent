package app.linkagent

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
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
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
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
    fun hear(what: Hear) {}
    fun mic() {}
    fun share(on: Boolean) {}
    fun step(s: Step) {}
    /** What is in a folder of the laptop, or what is wrong. */
    fun folder(path: String, then: (Shelf?, String) -> Unit) {}
    fun getFolder(s: Shelf) {}
    /** Asks what to do with a file of the laptop. */
    fun file(i: Item) {}
    fun open(m: Move) {}
    fun again(m: Move) {}
    fun camera(p: Paper) {}
    /** Cuts out the page that is shown, or sends all of them. */
    fun paper(p: Paper, cut: Boolean) {}
}

enum class Tab(val label: String, val icon: String) { CHAT("Chat", Draw.CHAT), CONTROLS("Controls", Draw.SLIDERS), DOWNLOADS("Downloads", Draw.DOWN) }
enum class Page { MAIN, SETTINGS, SOUND, PAIR, SCREEN, NOTICES, LIVE, PAD, AUTO, FILES, PAPER, LISTS }
enum class More { REMINDERS, SOUND, CALLS, ALARMS, NOTES, PHONES, PAIR, CLEAR, FORGET, AI, CLIP_SEND, CLIP_GET, FILE, FIND_FILE, LOCK, DESK, WALLPAPER, PHOTOS, WINDOWS, ROUTINES, LINK, FILE_SEND, FOLDER_SEND }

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
    /** Where the files page was last. */
    var folder = ""
    val paper = Paper()
    /** The list that is shown. */
    var list by mutableStateOf("shopping")
    /** Goes up to begin again. */
    var tries by mutableStateOf(0)
    /** What the volume keys do while slides are shown: true is the next one. */
    var slides: ((Boolean) -> Unit)? = null
    /** Counts how often somebody came back after a while. The conversation then starts at its end. */
    var back by mutableStateOf(0)
    /** What the user still has to allow, and whether that was put off. */
    var steps by mutableStateOf<List<Step>>(emptyList())
    var later by mutableStateOf(false)
}

@Composable
fun App(t: Talk, v: View, a: Acts) = Box(Modifier.fillMaxSize().background(Ink.back)) {
    val main = rememberSaveableStateHolder()
    AnimatedContent(if (v.locked) null else if (!v.paired) Page.PAIR else v.page, transitionSpec = {
        // Pages come from the right and go back there.
        val back = targetState == Page.MAIN
        val move = androidx.compose.animation.core.spring<androidx.compose.ui.unit.IntOffset>(0.9f, 420f)
        (fadeIn(tween(220)) + slideInHorizontally(move) { if (back) -it / 7 else it / 5 }) togetherWith (fadeOut(tween(140)) + slideOutHorizontally(move) { if (back) it / 5 else -it / 7 })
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
            Page.PAPER -> PaperPage(v.paper, v, a)
            Page.LISTS -> ListsPage(v)
            Page.LIVE -> androidx.compose.runtime.key(v.tries) { LivePage(v, a) }
            Page.PAD -> androidx.compose.runtime.key(v.tries) { PadPage(v, a) }
            // It is where it was when a page over it closes.
            Page.MAIN -> main.SaveableStateProvider("main") { Main(t, v, a) }
        }
    }
    BackHandler(v.full != null || v.asks.isNotEmpty() || (v.paired && (v.page != Page.MAIN || v.tab != Tab.CHAT))) {
        when {
            v.full != null -> v.full = null
            v.asks.isNotEmpty() -> v.asks.removeAt(v.asks.lastIndex).gone()
            v.page != Page.MAIN -> v.page = Page.MAIN
            else -> v.tab = Tab.CHAT
        }
    }
    Sheet(v)
    v.full?.let { Full(it) { v.full = null } }
}

@Composable
private fun Main(t: Talk, v: View, a: Acts) = Column(Modifier.fillMaxSize()) {
    Box(Modifier.weight(1f)) {
        val tabs = rememberSaveableStateHolder()
        AnimatedContent(v.tab, transitionSpec = {
            val way = if (targetState > initialState) 1 else -1
            val move = androidx.compose.animation.core.spring<androidx.compose.ui.unit.IntOffset>(0.9f, 480f)
            (fadeIn(tween(200)) + slideInHorizontally(move) { way * it / 6 }) togetherWith (fadeOut(tween(110)) + slideOutHorizontally(move) { -way * it / 6 })
        }, label = "tab") {
            tabs.SaveableStateProvider(it) {
                when (it) {
                    Tab.CHAT -> ChatPage(t, v, a)
                    Tab.CONTROLS -> ControlsPage(t, v, a)
                    Tab.DOWNLOADS -> DownloadsPage(t, a)
                }
            }
        }
    }
    val typing = WindowInsets.ime.getBottom(androidx.compose.ui.platform.LocalDensity.current) > 0
    if (!typing) Row(Modifier.fillMaxWidth().background(Ink.back).topLine().navigationBarsPadding().height(64.dp)) {
        for (x in Tab.entries) {
            val on = x == v.tab
            Column(Modifier.weight(1f).fillMaxSize().press(x.label, RoundedCornerShape(0.dp)) { v.tab = x }, Arrangement.spacedBy(3.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                Box {
                    Icon(x.icon, color = if (on) Ink.accent else Ink.dim)
                    if (x == Tab.DOWNLOADS && t.jobs.any { it.active }) Box(Modifier.align(Alignment.TopEnd).size(7.dp).background(Ink.accent, CircleShape))
                }
                T(x.label, size = 12f, weight = 600, color = if (on) Ink.accent else Ink.dim, lines = 1)
            }
        }
    }
}

private fun Modifier.topLine() = drawBehind { drawRect(Ink.hair, size = size.copy(height = 1.dp.toPx())) }

/** Title and artist, which the laptop sends as one text. */
fun song(s: String): Pair<String, String> = s.split(" by ", " - ", limit = 2).let { it[0].trim() to it.getOrElse(1) { "" }.trim() }

fun wayText(t: Talk): Pair<String, Color> = when (t.way) {
    null -> "Looking for the laptop" to Ink.dim
    Way.LOCAL -> when (t.via) { Via.CABLE -> "Connected by cable"; Via.BLUE -> "Connected over Bluetooth"; else -> "Connected, same Wi-Fi" } to Ink.good
    Way.RELAY -> "Connected over the internet" to Ink.good
    Way.ASLEEP -> "The laptop is asleep" to Ink.dim
    Way.OFFLINE -> "The laptop is off or has no network" to Ink.bad
    Way.NO_RELAY -> "The laptop is not near" to Ink.bad
    Way.NO_NETWORK -> "This phone has no connection" to Ink.bad
    Way.REFUSED -> "The laptop no longer knows this phone" to Ink.bad
}

private fun clock(at: Long): String {
    val d = Date(at * 1000)
    val day = SimpleDateFormat("yyyyMMdd", Locale.US)
    val t = DateFormat.getTimeInstance(DateFormat.SHORT).format(d)
    return if (day.format(d) == day.format(Date())) t else SimpleDateFormat("d MMM", Locale.getDefault()).format(d) + ", " + t
}

@Composable
private fun ChatPage(t: Talk, v: View, a: Acts) = Box(Modifier.fillMaxSize()) {
    val lines = t.lines
    val list = rememberLazyListState()
    val last = lines.lastOrNull()
    // At the end until a finger moves it away. New lines push the old ones up, however many come at once.
    var end by remember { mutableStateOf(true) }
    LaunchedEffect(list.isScrollInProgress) { if (!list.isScrollInProgress) end = list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset < 200 }
    LaunchedEffect(v.back) { list.scrollToItem(0); end = true }
    LaunchedEffect(last?.id, last?.text, last?.state) { if (end || last?.me == true) list.animateScrollToItem(0) }
    Column(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), list, reverseLayout = true, contentPadding = androidx.compose.foundation.layout.PaddingValues(20.dp, 232.dp, 20.dp, 14.dp), verticalArrangement = Arrangement.spacedBy(18.dp, Alignment.Bottom)) {
            items(lines.asReversed(), { it.id }) { l -> Box(Modifier.fillMaxWidth().animateItem()) { Bubble(l, t, v, a) } }
        }
        if (v.steps.isNotEmpty() && !v.later) Row(
            Modifier.fillMaxWidth().padding(16.dp, 0.dp, 16.dp, 10.dp).background(Ink.card, RoundedCornerShape(20.dp)).press("Finish setting up", RoundedCornerShape(20.dp)) { v.page = Page.SETTINGS }.padding(16.dp, 6.dp, 4.dp, 6.dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            Icon(v.steps[0].icon, color = Ink.accent)
            Column(Modifier.weight(1f)) {
                T(if (v.steps.size == 1) "One thing left to switch on" else "${v.steps.size} things left to switch on", size = 15f, weight = 600, lines = 1)
                T(v.steps.joinToString(", ") { it.short }, size = 13f, color = Ink.dim, lines = 1)
            }
            Round(Draw.CLOSE, "Later", back = Color.Transparent, ink = Ink.dim) { v.later = true }
        }
        Chips(t, a)
        Writer(v, a)
    }
    // The landscape lies over the top of the conversation, and what scrolls up disappears behind it.
    Box(Modifier.fillMaxWidth().height(216.dp).background(Brush.verticalGradient(0f to Ink.back, 0.72f to Ink.back, 1f to Ink.back.copy(alpha = 0f)))) {
        Landscape(R.drawable.scene_head, Modifier.fillMaxSize(), clear = true)
        if (Wall.pic == null) Stars(Modifier.fillMaxSize())
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to Ink.back.copy(alpha = 0.75f), 0.3f to Ink.back.copy(alpha = 0.35f), 0.62f to Color.Transparent, 1f to Ink.back)))
        // The names stay readable whatever the sky does behind them.
        Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(0f to Ink.back.copy(alpha = 0.72f), 0.42f to Ink.back.copy(alpha = 0.45f), 0.7f to Color.Transparent)))
        Row(Modifier.fillMaxWidth().statusBarsPadding().padding(20.dp, 10.dp, 10.dp, 0.dp)) {
            Column(Modifier.weight(1f)) {
                T(t.laptop.name.ifEmpty { v.name.ifEmpty { "My laptop" } }, Modifier.semantics { heading() }, size = 22f, weight = 650, lines = 1)
                val (s, c) = wayText(t)
                Row(Modifier.semantics { liveRegion = LiveRegionMode.Polite }, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    Pulse(c, t.here); T(s, size = 14f, color = Ink.soft, lines = 1)
                }
                t.laptop.battery?.let { T("Battery $it%" + if (t.laptop.charging) ", charging" else "", size = 14f, color = Ink.soft) }
            }
            Box(Modifier.padding(end = 8.dp)) {
                Round(Draw.BELL, if (t.unread > 0) "Laptop notifications, ${t.unread} new" else "Laptop notifications", back = Color(0x99191D33), ink = Ink.soft) { v.page = Page.NOTICES }
                if (t.unread > 0) Box(Modifier.align(Alignment.TopEnd).widthIn(min = 20.dp).height(20.dp).background(Ink.accent, CircleShape).padding(horizontal = 5.dp), Alignment.Center) {
                    T(if (t.unread > 9) "9+" else "${t.unread}", size = 12f, weight = 650, color = Ink.ink, lines = 1)
                }
            }
            Round(Draw.MORE, "More", back = Color(0x99191D33), ink = Ink.soft) { v.page = Page.SETTINGS }
        }
    }
    if (lines.isEmpty()) Column(Modifier.align(Alignment.Center).padding(horizontal = 32.dp), Arrangement.spacedBy(10.dp), Alignment.CenterHorizontally) {
        T("Write what you want done", size = 22f, weight = 650, align = TextAlign.Center)
        T("The way you would say it. It also shows on the laptop.", color = Ink.dim, align = TextAlign.Center)
    }
}

@Composable
private fun Bubble(l: Line, t: Talk, v: View, a: Acts) = if (l.me) Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp), Alignment.End) {
    Box(Modifier.widthIn(max = 300.dp).background(Ink.bubble, RoundedCornerShape(20.dp, 20.dp, 6.dp, 20.dp)).padding(16.dp, 10.dp)) { SelectionContainer { T(l.text) } }
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        val sending = l.state == "sending"
        Icon(if (sending) Draw.TICK else Draw.TICKS, color = if (sending) Ink.dim else Ink.accent, size = 16.dp, box = 18f, stroke = 1.7f)
        T(when { sending -> "Sending"; l.from == "Laptop" -> "From the laptop, ${clock(l.at)}"; else -> "Seen ${clock(l.at)}" }, size = 12f, color = Ink.dim)
    }
} else Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
    if (l.state == "working") Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) { Working(); T(l.text, color = Ink.soft) }
    else if (l.text.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        SelectionContainer(Modifier.weight(1f)) { T(l.text, color = when (l.state) { "failed" -> Ink.bad; "sending" -> Ink.dim; else -> Ink.text }) }
        l.buttons.singleOrNull()?.let { b -> Btn(b.label, kind = Kind.OUTLINE, height = 44.dp) { a.say(b.say) } }
    }
    val q = l.ask
    if (q != null && q.open) Column(Modifier.fillMaxWidth().background(Ink.card, RoundedCornerShape(22.dp)).padding(14.dp), Arrangement.spacedBy(10.dp)) {
        if (q.options.size == 1) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Btn(q.options[0], Modifier.weight(1f), Kind.STRONG) { a.pick(q, 0) }
            Btn("Not now", Modifier.weight(1f)) { a.pick(q, null) }
        } else {
            q.options.forEachIndexed { i, o -> Btn(o, Modifier.fillMaxWidth()) { a.pick(q, i) } }
            Btn("Not now", Modifier.fillMaxWidth(), Kind.PLAIN) { a.pick(q, null) }
        }
    }
    l.picked?.let { T(it, size = 14f, weight = 600, color = Ink.accent) }
    for (j in t.jobs) if (j.id in l.jobs) JobCard(j, a)
    l.picture?.let { (name, size, screens) ->
        val pic by produceState<ImageBitmap?>(null, name) { value = withContext(Dispatchers.IO) { runCatching { a.load(name, size) }.getOrNull() } }
        val p = pic
        Box(Modifier.fillMaxWidth().aspectRatio(if (p == null) 16f / 9 else p.width / p.height.toFloat()).clip(RoundedCornerShape(18.dp)).background(Ink.card).border(1.dp, Ink.hair, RoundedCornerShape(18.dp)), Alignment.Center) {
            if (p == null) Working() else Image(p, "The laptop's screen", Modifier.fillMaxSize().press("Open") { v.full = Shot(p, screens) }, contentScale = ContentScale.Fit)
        }
    }
    if (l.buttons.size > 1) Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(10.dp)) { for (b in l.buttons) Btn(b.label, kind = Kind.OUTLINE, height = 44.dp) { a.say(b.say) } }
}

/** The dot beside the connection. It breathes while the laptop is there. */
@Composable
private fun Pulse(c: Color, alive: Boolean) {
    val x = if (!alive) 0f else rememberInfiniteTransition(label = "pulse").animateFloat(0f, 1f, infiniteRepeatable(tween(2400), RepeatMode.Restart), label = "pulse").value
    Canvas(Modifier.size(8.dp)) {
        if (alive) drawCircle(c.copy(alpha = 0.45f * (1 - x)), size.minDimension / 2 * (1 + 1.6f * x))
        drawCircle(c)
    }
}

@Composable
fun Working() {
    val beat = rememberInfiniteTransition(label = "beat")
    val x by beat.animateFloat(0f, 5f, infiniteRepeatable(tween(1100), RepeatMode.Restart), label = "x")
    Canvas(Modifier.size(44.dp, 20.dp)) {
        for (i in 0 until 4) {
            val near = (1 - kotlin.math.abs(x - i - 0.5f) / 1.6f).coerceIn(0f, 1f)
            for (y in 0..1) drawCircle(Ink.accent.copy(alpha = 0.3f + 0.7f * near), 3.dp.toPx(), Offset((4 + i * 12).dp.toPx(), (4 + y * 12).dp.toPx()))
        }
    }
}

@Composable
fun JobCard(j: Job, a: Acts) = Column(Modifier.fillMaxWidth().background(Ink.card, RoundedCornerShape(22.dp)).padding(16.dp), Arrangement.spacedBy(14.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Column(Modifier.weight(1f)) {
            T(j.name, size = 15f, weight = 600, lines = 1)
            T(listOfNotNull(j.detail(), j.time()).joinToString(", "), size = 13f, color = if (j.phase == "failed") Ink.bad else Ink.dim, lines = 2)
        }
        if (j.active && j.percent != null) Percent(j.percent.toFloat(), 4.dp)
    }
    if (j.active && j.percent != null) Dots(j.percent.toFloat(), columns = 25, off = j.phase == "paused")
    if (j.active && (j.canPause || j.canCancel)) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        if (j.canPause) Btn(if (j.phase == "paused") "Go on" else "Pause", Modifier.weight(1f)) { a.job(j.id, if (j.phase == "paused") "resume" else "pause") }
        if (j.canCancel) Btn("Cancel", Modifier.weight(1f)) { a.job(j.id, "cancel") }
    }
}

@Composable
private fun Chips(t: Talk, a: Acts) = Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(20.dp, 4.dp, 20.dp, 10.dp), Arrangement.spacedBy(8.dp)) {
    // What is useful right now comes first.
    val l = buildList {
        if (t.jobs.any { it.active }) { add("How's my download?"); add(if (t.after.isEmpty()) "Shut down when it's done" else "Keep it on") }
        if (t.laptop.playing) add("Pause")
        add("Show my screen"); add("Volume to 40"); add("What's using memory?"); add("What can you do?")
    }
    for (x in l) Btn(x, kind = Kind.OUTLINE, height = 44.dp) { a.say(x) }
}

@Composable
private fun Writer(v: View, a: Acts) {
    val focus = remember { FocusRequester() }
    val touch = LocalHapticFeedback.current
    LaunchedEffect(v.type) { if (v.type) { runCatching { focus.requestFocus() }; v.type = false } }
    val send = {
        val text = v.draft.text.trim()
        if (text.isNotEmpty()) { touch.performHapticFeedback(HapticFeedbackType.Confirm); v.draft = TextFieldValue(); a.say(text) }
    }
    Row(Modifier.fillMaxWidth().imePadding().padding(16.dp, 0.dp, 16.dp, 10.dp).background(Ink.field, RoundedCornerShape(28.dp)).padding(4.dp), verticalAlignment = Alignment.Bottom) {
        Round(Draw.PLUS, "Add", back = Color.Transparent, ink = Ink.soft) { a.add() }
        BasicTextField(
            v.draft, { v.draft = it }, Modifier.weight(1f).align(Alignment.CenterVertically).padding(vertical = 12.dp).focusRequester(focus).enter { send() }, textStyle = style(), cursorBrush = SolidColor(Ink.accent), maxLines = 5,
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Send), keyboardActions = KeyboardActions(onSend = { send() }),
            decorationBox = { inner -> Box { if (v.draft.text.isEmpty()) T("Message your laptop", color = Ink.dim, lines = 1); inner() } },
        )
        val full = v.draft.text.isNotBlank()
        Round(if (full) Draw.SEND else Draw.MIC, if (full) "Send" else "Speak", back = Ink.accent, ink = Ink.ink) { if (full) send() else a.speak() }
    }
}

@Composable
private fun Head(title: String, sub: String?, back: (() -> Unit)? = null) = Row(Modifier.fillMaxWidth().padding(top = 14.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
    if (back != null) Round(Draw.BACK, "Back", Modifier.padding(end = 4.dp), back = Color.Transparent, act = back)
    Column {
        T(title, Modifier.semantics { heading() }, size = 28f, weight = 650)
        if (sub != null) T(sub, size = 14f, color = Ink.dim)
    }
}

@Composable
private fun Rule() = Box(Modifier.fillMaxWidth().height(1.dp).background(Ink.hair))

@Composable
private fun ControlsPage(t: Talk, v: View, a: Acts) = Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).statusBarsPadding().padding(20.dp, 0.dp, 20.dp, 24.dp), Arrangement.spacedBy(24.dp)) {
    val m = t.laptop
    Head("Controls", if (t.here) "Changes show on the laptop right away." else wayText(t).first)
    if (m.players.isNotEmpty()) {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Playing(m.players[0], a)
            for (p in m.players.drop(1)) Beside(p, a)
        }
        Rule()
    }
    val loud = m.players.filter { it.volume != null }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        DotSlider("Volume", Draw.VOLUME, m.volume, if (m.muted) "muted" else if (loud.isNotEmpty()) "of everything" else "", off = m.muted) { n, last -> if (!last) a.quietly("volume $n") }
        for (p in loud) SmallSlider(p.name, p.volume!!, p.muted, { a.quietly(if (p.muted) "unmute ${p.name}" else "mute ${p.name}") }) { n, last -> if (!last) a.quietly("${p.name} volume $n") }
    }
    DotSlider("Brightness", Draw.SUN, m.brightness) { n, last -> if (last) a.quietly("brightness ${n.coerceAtLeast(5)}") }
    if (m.routines.isNotEmpty()) Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            T("Routines", Modifier.weight(1f).semantics { heading() }, size = 15f, weight = 600)
            Btn("New", kind = Kind.OUTLINE, height = 40.dp) { a.more(More.ROUTINES) }
        }
        LazyRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(m.routines) { r -> Btn(r, height = 48.dp) { a.say(r); v.tab = Tab.CHAT } }
        }
    }
    val tiles = listOf(
        // From far away there are only single pictures.
        Triple("See screen", Draw.SCREEN) { v.page = if (t.way == Way.LOCAL && t.via != Via.BLUE) Page.LIVE else Page.SCREEN },
        Triple("Touchpad", Draw.MOUSE) { v.page = Page.PAD },
        Triple("Files", Draw.FOLDER) { v.page = Page.FILES },
        Triple("Scan", Draw.CAMERA) { v.page = Page.PAPER },
        Triple("Lists", Draw.CHECK) { v.page = Page.LISTS },
        Triple("My day", Draw.CLOCK) { a.say("morning brief"); v.tab = Tab.CHAT },
        Triple("Go on here", Draw.TURN) { a.say("continue on my phone"); v.tab = Tab.CHAT },
        Triple("Find a file", Draw.FIND) { a.more(More.FIND_FILE) },
        Triple("Clipboard", Draw.CLIP) { a.more(More.CLIP_GET) },
        Triple("Headphones", Draw.HEAD) { v.page = Page.SOUND },
        Triple(if (m.quiet) "Not quiet" else "Quiet", Draw.QUIET) { a.quietly(if (m.quiet) "do not disturb off" else "do not disturb") },
        Triple("Ring laptop", Draw.BELL) { a.say("ring my laptop"); v.tab = Tab.CHAT },
        Triple("Hotspot", Draw.SPOT) { a.say("hotspot on"); v.tab = Tab.CHAT },
        Triple("Games", Draw.GAMES) { a.say("list games"); v.tab = Tab.CHAT },
        Triple("By itself", Draw.SPARK) { v.page = Page.AUTO },
        Triple(if (m.muted) "Unmute" else "Mute", Draw.VOLUME) { a.quietly(if (m.muted) "unmute" else "mute") },
        Triple("Lock", Draw.LOCK) { a.quietly("lock") },
        Triple("Sleep", Draw.MOON) { a.say("sleep"); v.tab = Tab.CHAT },
    )
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for (r in tiles.chunked(3)) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            for ((name, icon, act) in r) Column(Modifier.weight(1f).height(78.dp).background(Ink.field, RoundedCornerShape(18.dp)).press(name, RoundedCornerShape(18.dp), act = act), Arrangement.spacedBy(8.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                Icon(icon, color = Ink.accent); T(name, size = 14f, weight = 600, lines = 1)
            }
            repeat(3 - r.size) { Spacer(Modifier.weight(1f)) }
        }
    }
}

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
        Icon(Draw.BELL, color = Ink.accent, size = 34.dp)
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

/** What happens without being asked. Each has a switch. */
@Composable
private fun AutoPage(t: Talk, v: View, a: Acts) = Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
    Row(Modifier.padding(8.dp, 0.dp, 20.dp, 0.dp)) { Head("By itself", "What the laptop does without being asked.") { v.page = Page.MAIN } }
    Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(20.dp, 10.dp, 20.dp, 24.dp), Arrangement.spacedBy(10.dp)) {
        if (t.auto.isEmpty()) T("Shows up as soon as the laptop is connected.", color = Ink.dim)
        for (p in t.auto) {
            val flip = { a.quietly("auto ${p.name} ${if (p.on) "off" else "on"}") }
            Row(Modifier.fillMaxWidth().background(Ink.card, RoundedCornerShape(20.dp)).padding(16.dp, 14.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                T(p.text, Modifier.weight(1f), size = 15f, weight = 500, color = if (p.on) Ink.text else Ink.dim)
                Switch(p.on, p.text) { flip() }
            }
        }
    }
}

/** What plays right now, or did last. */
@Composable
private fun Playing(p: Player, a: Acts) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    Row(horizontalArrangement = Arrangement.spacedBy(18.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(112.dp).clip(RoundedCornerShape(20.dp))) { Landscape(R.drawable.scene_tall, Modifier.fillMaxSize(), hour = 17.2f) }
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
private fun Beside(p: Player, a: Acts) = Row(Modifier.fillMaxWidth().background(Ink.field, RoundedCornerShape(18.dp)).padding(16.dp, 8.dp, 8.dp, 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
    Column(Modifier.weight(1f)) {
        T(p.name + if (p.playing) "" else ", paused", size = 13f, weight = 600, color = Ink.accent, lines = 1)
        if (p.title.isNotEmpty()) T(p.title, size = 15f, weight = 500, lines = 1)
    }
    if (p.skips) Round(Draw.SKIP, "Next on ${p.name}", back = Color.Transparent, ink = Ink.soft, solid = true) { a.quietly("next ${p.name}") }
    Round(if (p.playing) Draw.PAUSE else Draw.PLAY, (if (p.playing) "Pause " else "Play ") + p.name, solid = true) { a.quietly((if (p.playing) "pause " else "play ") + p.name) }
}

@Composable
private fun DownloadsPage(t: Talk, a: Acts) {
    val running = t.jobs.filter { it.active }
    val over = t.jobs.filter { !it.active }
    Column(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.weight(1f).statusBarsPadding(), contentPadding = androidx.compose.foundation.layout.PaddingValues(20.dp, 0.dp, 20.dp, 20.dp), verticalArrangement = Arrangement.spacedBy(20.dp)) {
            item {
                val end = running.mapNotNull { it.left }.maxOrNull()?.let { ". The last one ends at about ${clock(System.currentTimeMillis() / 1000 + it)}" } ?: ""
                Head("Downloads", if (running.isEmpty()) "Nothing is running on the laptop." else "${running.size} running$end.")
            }
            running.firstOrNull()?.let { j ->
                item(j.id) {
                    Column(Modifier.animateItem(), Arrangement.spacedBy(14.dp)) {
                        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.Bottom) {
                            if (j.percent != null) Percent(j.percent.toFloat(), 11.dp) else Working()
                            Column(horizontalAlignment = Alignment.End) {
                                j.time()?.let { T(it, weight = 600) }
                                T(if (j.phase == "paused") "Paused" else if (j.speed > 0) "${Job.size(j.speed)}/s" else "", size = 14f, color = Ink.dim)
                            }
                        }
                        if (j.percent != null) Dots(j.percent.toFloat(), columns = 25, off = j.phase == "paused")
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                T(j.name, weight = 600, lines = 1)
                                T(listOfNotNull(if (j.total > 0) "${Job.size(j.done)} of ${Job.size(j.total)}" else null, j.by.ifEmpty { null }).joinToString(", "), size = 14f, color = Ink.dim, lines = 1)
                            }
                            if (j.canPause) Round(if (j.phase == "paused") Draw.PLAY else Draw.PAUSE, if (j.phase == "paused") "Go on" else "Pause") { a.job(j.id, if (j.phase == "paused") "resume" else "pause") }
                            if (j.canCancel) Round(Draw.CLOSE, "Cancel") { a.job(j.id, "cancel") }
                        }
                    }
                }
            }
            if (running.size > 1) item { Rule() }
            items(running.drop(1), { it.id }) { j ->
                Column(Modifier.animateItem(), Arrangement.spacedBy(10.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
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
            if (over.isNotEmpty()) item { T("Earlier", Modifier.padding(top = 4.dp).semantics { heading() }, size = 14f, weight = 600, color = Ink.dim) }
            items(over, { it.id }) { j ->
                Row(Modifier.animateItem(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    Icon(if (j.phase == "done") Draw.CHECK else Draw.CLOSE, color = if (j.phase == "done") Ink.good else Ink.bad)
                    Column(Modifier.weight(1f)) { T(j.name, size = 15f, weight = 600, lines = 1); T(j.detail(), size = 13f, color = Ink.dim, lines = 2) }
                    if (j.phase == "failed" && j.by == "LinkAgent") Btn("Try again", kind = Kind.OUTLINE, height = 44.dp) { a.job(j.id, "resume") }
                    else if (j.phase == "done" && j.total > 0) Btn("Send here", kind = Kind.OUTLINE, height = 44.dp) { a.say("send ${j.name} to my phone") }
                }
            }
            if (t.jobs.isEmpty()) item {
                Column(Modifier.fillMaxWidth().padding(top = 40.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
                    Dots(0f, Modifier.alpha(0.7f), columns = 25)
                    T("Downloads and big copies on the laptop show up here by themselves. You can also paste a link below, and the laptop downloads it.", size = 15f, color = Ink.dim, align = TextAlign.Center)
                }
            }
        }
        var link by remember { mutableStateOf("") }
        val ok = Regex("https?://\\S+").matches(link.trim())
        val go = { if (ok) { a.say("download ${link.trim()}"); link = "" } }
        Row(Modifier.fillMaxWidth().imePadding().padding(16.dp, 6.dp, 16.dp, 10.dp).background(Ink.field, RoundedCornerShape(28.dp)).padding(20.dp, 4.dp, 4.dp, 4.dp), verticalAlignment = Alignment.CenterVertically) {
            BasicTextField(link, { link = it }, Modifier.weight(1f), textStyle = style(), cursorBrush = SolidColor(Ink.accent), singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = androidx.compose.ui.text.input.KeyboardType.Uri, imeAction = ImeAction.Go), keyboardActions = KeyboardActions(onGo = { go() }),
                decorationBox = { inner -> Box { if (link.isEmpty()) T("Paste a link to download it there", color = Ink.dim, lines = 1); inner() } })
            Round(Draw.DOWN, "Download it on the laptop", back = if (ok) Ink.accent else Ink.button, ink = if (ok) Ink.ink else Ink.dim) { go() }
        }
    }
}

@Composable
private fun Item(icon: String, title: String, sub: String? = null, switch: Boolean? = null, bad: Boolean = false, act: () -> Unit) =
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
        Column(Modifier.padding(4.dp, 0.dp).background(Ink.card, RoundedCornerShape(22.dp)).padding(4.dp)) { for (s in v.steps) Item(s.icon, s.title, s.text) { a.step(s) } }
    }
    Group("Together")
    Item(Draw.LINK, "Always connected", "Finds the laptop by itself, also from your pocket", on[More.LINK] == true) { a.more(More.LINK) }
    Item(Draw.SPARK, "What happens by itself", "Power cuts, codes, quiet games and more") { v.page = Page.AUTO }
    Item(Draw.HEAD, "Headphones and sound", "Hear the phone and the laptop at once") { v.page = Page.SOUND }
    Item(Draw.BELL, "Notifications on the laptop", "Read and answer them there. One-time codes get a copy button", on[More.NOTES] == true) { a.more(More.NOTES) }
    Item(Draw.CALL, "Calls on the laptop", "See who calls, answer or reject. Music pauses", on[More.CALLS] == true) { a.more(More.CALLS) }
    Item(Draw.CLOCK, "Alarms on the laptop", "Stop or snooze them there", on[More.ALARMS] == true) { a.more(More.ALARMS) }
    Item(Draw.IMAGE, "New photos on the laptop", "Every new picture shows up in the widget there", on[More.PHOTOS] == true) { a.more(More.PHOTOS) }
    Item(Draw.SCREEN, "Phone apps without the cable", "They open on the laptop over the Wi-Fi too", on[More.WINDOWS] == true) { a.more(More.WINDOWS) }
    Item(Draw.FILE, "Save files without asking", "What the laptop sends goes straight to Download", on[More.FILE] == true) { a.more(More.FILE) }
    Group("On this phone")
    Item(Draw.CLOCK, "Reminders") { a.more(More.REMINDERS) }
    Item(Draw.MOON, "Charger display", "Clock, downloads and music while it charges") { a.more(More.DESK) }
    Item(Draw.IMAGE, "Living wallpaper", "The dotted landscape, with the light of right now") { a.more(More.WALLPAPER) }
    Item(Draw.FINGER, "Lock with fingerprint", "Asked each time the app is opened", on[More.LOCK] == true) { a.more(More.LOCK) }
    Group("Laptop")
    Item(Draw.SPARK, "AI usage", "How much of the free limit is used") { a.more(More.AI) }
    Item(Draw.PHONE, "Paired phones", "Lock out a lost one") { a.more(More.PHONES) }
    Item(Draw.LAPTOP, "Pair another laptop") { a.more(More.PAIR) }
    Item(Draw.CHAT, "Clear the conversation on this phone") { a.more(More.CLEAR) }
    Item(Draw.CLOSE, "Forget this laptop", bad = true) { a.more(More.FORGET) }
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
        AnimatedVisibility(q != null, enter = slideInVertically(tween(260)) { it }, exit = slideOutVertically(tween(180)) { it }) {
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

@Composable
private fun SoundPage(t: Talk, v: View, a: Acts) = Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).statusBarsPadding().navigationBarsPadding().padding(20.dp, 0.dp, 20.dp, 24.dp), Arrangement.spacedBy(22.dp)) {
    val c = androidx.compose.ui.platform.LocalContext.current
    LaunchedEffect(t.laptop.headphones) { Share.look(c) }
    val hear = Share.hear
    val there = Share.at == Side.LAPTOP
    Row(Modifier.graphicsLayer { translationX = -14.dp.toPx() }) { Head("Headphones", null) { v.page = Page.MAIN } }
    Flow(hear != Hear.PHONE, hear != Hear.LAPTOP, there) { Share.move(c, if (there) Side.PHONE else Side.LAPTOP) }
    Column(Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite }, horizontalAlignment = Alignment.CenterHorizontally) {
        T(when (hear) { Hear.BOTH -> "You hear both"; Hear.LAPTOP -> "You hear the laptop"; Hear.PHONE -> "You hear this phone" }, size = 20f, weight = 650)
        T(Share.name.ifEmpty { if (there) "Headphones are on the laptop" else "Headphones are on this phone" }, size = 14f, color = Ink.dim, align = TextAlign.Center)
    }
    Row(Modifier.fillMaxWidth().background(Ink.field, RoundedCornerShape(20.dp)).padding(4.dp), Arrangement.spacedBy(4.dp)) {
        for ((h, name) in listOf(Hear.BOTH to "Both", Hear.LAPTOP to "Laptop", Hear.PHONE to "Phone")) Box(
            Modifier.weight(1f).height(48.dp).background(if (h == hear) Ink.accent else Color.Transparent, RoundedCornerShape(16.dp)).press(name, RoundedCornerShape(16.dp)) { a.hear(h) }, Alignment.Center,
        ) { T(name, size = 15f, weight = 600, color = if (h == hear) Ink.ink else Ink.soft) }
    }
    var mix by remember { mutableStateOf((Share.gain * 100).toInt()) }
    DotSlider("Laptop", null, if (there) t.laptop.volume else mix, off = hear == Hear.PHONE) { n, last -> if (!last) { if (!there) mix = n; Share.laptopLevel(c, n, a) } }
    DotSlider("Phone", null, Share.phone.toInt(), warm = true, off = hear == Hear.LAPTOP) { n, last -> if (!last) Share.phoneLevel(c, n) }
    Rule()
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) { T("Share when headphones connect", size = 15f, weight = 600); T("For Bluetooth headphones on this phone, at home", size = 13f, color = Ink.dim) }
        Switch(Share.auto, "Share when headphones connect") { a.share(it) }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) { T("Pause music for calls", size = 15f, weight = 600); T("The laptop goes on when the call is over", size = 13f, color = Ink.dim) }
        Switch(Share.pause, "Pause music for calls") { Share.setPause(c, it) }
    }
    Btn(if (SoundService.on && !Share.toLaptop) "Turn the microphone off" else "Use this phone as a microphone", Modifier.fillMaxWidth(), Kind.OUTLINE, Draw.MIC) { a.mic() }
}

/** Dots flow from the devices that are heard into the headphones. */
@Composable
private fun Flow(laptop: Boolean, phone: Boolean, there: Boolean, move: () -> Unit) {
    val run = rememberInfiniteTransition(label = "flow")
    val step by run.animateFloat(0f, 1f, infiniteRepeatable(tween(1200, easing = androidx.compose.animation.core.LinearEasing)), label = "step")
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Canvas(Modifier.fillMaxWidth().aspectRatio(350f / 190)) {
            val u = size.width / 350
            fun at(p: List<Offset>, f: Float): Offset {
                val g = 1 - f
                return Offset(g * g * g * p[0].x + 3 * g * g * f * p[1].x + 3 * g * f * f * p[2].x + f * f * f * p[3].x, g * g * g * p[0].y + 3 * g * g * f * p[1].y + 3 * g * f * f * p[2].y + f * f * f * p[3].y) * u
            }
            fun stream(p: List<Offset>, on: Boolean, c: Color) { for (i in 0 until 9) drawCircle(if (on) c else Ink.unlit, 3 * u, at(p, ((i + if (on) step else 0f) / 9))) }
            stream(listOf(Offset(66f, 158f), Offset(100f, 158f), Offset(118f, 132f), Offset(126f, 104f)), laptop, Color(0xFFA598F0))
            stream(listOf(Offset(66f, 172f), Offset(116f, 172f), Offset(132f, 140f), Offset(140f, 104f)), laptop, Color(0xFFA598F0))
            stream(listOf(Offset(292f, 158f), Offset(254f, 158f), Offset(234f, 132f), Offset(224f, 104f)), phone, Color(0xFFFFB87A))
            stream(listOf(Offset(292f, 172f), Offset(240f, 172f), Offset(220f, 140f), Offset(210f, 104f)), phone, Color(0xFFFFB87A))
            fun box(x: Float, y: Float, w: Float, h: Float, r: Float, c: Color, s: Float) =
                drawRoundRect(c, Offset(x, y) * u, androidx.compose.ui.geometry.Size(w * u, h * u), androidx.compose.ui.geometry.CornerRadius(r * u), androidx.compose.ui.graphics.drawscope.Stroke(s * u))
            val cap = androidx.compose.ui.graphics.StrokeCap.Round
            drawArc(Ink.text, 180f, 180f, false, Offset(122f, 11f) * u, androidx.compose.ui.geometry.Size(106 * u, 106 * u), style = androidx.compose.ui.graphics.drawscope.Stroke(5 * u, cap = cap))
            box(112f, 60f, 24f, 38f, 11f, Ink.text, 5f); box(214f, 60f, 24f, 38f, 11f, Ink.text, 5f)
            val l = if (laptop) Color(0xFFC4B9FA) else Color(0xFF6A7196)
            val p = if (phone) Color(0xFFFFCF9E) else Color(0xFF6A7196)
            box(10f, 144f, 48f, 32f, 5f, l, 2.6f); drawLine(l, Offset(4f, 184f) * u, Offset(64f, 184f) * u, 2.6f * u, cap)
            box(300f, 138f, 28f, 48f, 7f, p, 2.6f); drawLine(p, Offset(310f, 178f) * u, Offset(318f, 178f) * u, 2.6f * u, cap)
        }
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            T("Laptop", size = 14f, color = Ink.soft)
            Box(Modifier.weight(1f), Alignment.Center) { Box(Modifier.heightIn(min = 40.dp).press("Move", act = move).padding(12.dp, 9.dp)) { T(if (there) "They are on the laptop" else "They are on this phone", size = 14f, color = Ink.accent, weight = 500) } }
            T("This phone", size = 14f, color = Ink.soft)
        }
    }
}
