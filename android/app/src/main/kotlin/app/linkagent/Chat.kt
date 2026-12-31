package app.linkagent

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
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

import androidx.compose.animation.expandVertically
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.requiredHeight
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import kotlinx.coroutines.launch

/** The conversation. While somebody types, everything but the words and the line to write in makes room. */
@Composable
fun ChatPage(t: Talk, v: View, a: Acts) = Column(Modifier.fillMaxSize()) {
    val lines = t.lines
    val list = rememberLazyListState()
    val last = lines.lastOrNull()
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    // At the end until a finger moves it away. New lines push the old ones up, however many come at once.
    var end by remember { mutableStateOf(true) }
    val scope = rememberCoroutineScope()
    val finger by list.interactionSource.collectIsDraggedAsState()
    var moved by remember { mutableStateOf(false) }
    if (finger) moved = true
    LaunchedEffect(list.isScrollInProgress) { if (moved && !list.isScrollInProgress) { moved = false; end = list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset < 200 } }
    LaunchedEffect(v.back) { list.scrollToItem(0); end = true }
    LaunchedEffect(last?.id, last?.text, last?.state, last?.steps, typing) { if (last?.me == true) end = true; if (end) list.animateScrollToItem(0) }
    Top(t, v, a, typing || lines.size > 4)
    Box(Modifier.weight(1f).fillMaxWidth()) {
        LazyColumn(Modifier.fillMaxSize(), list, reverseLayout = true, contentPadding = PaddingValues(20.dp, 26.dp, 20.dp, 14.dp), verticalArrangement = Arrangement.spacedBy(18.dp, Alignment.Bottom)) {
            items(lines.asReversed(), { it.id }) { l -> Box(Modifier.fillMaxWidth().animateItem()) { Arrive(l) { Bubble(l, t, v, a) } } }
        }
        // What scrolls up fades away below the head.
        Box(Modifier.fillMaxWidth().height(26.dp).background(Brush.verticalGradient(0f to Ink.back, 1f to Ink.back.copy(alpha = 0f))))
        if (lines.isEmpty()) Column(Modifier.align(Alignment.Center).padding(horizontal = 32.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
            if (!typing) Core(Modifier.size(230.dp), if (t.here) Mood.IDLE else Mood.AWAY, dots = 340, touch = true)
            T("Just say it your way", size = 22f, weight = 650, align = TextAlign.Center)
            T("Typos are fine. It also shows on the laptop.", color = Ink.dim, align = TextAlign.Center)
        }
        androidx.compose.animation.AnimatedVisibility(!end && lines.isNotEmpty(), Modifier.align(Alignment.BottomEnd).padding(16.dp, 10.dp), enter = fadeIn() + scaleIn(), exit = fadeOut() + scaleOut()) {
            Round(Draw.DOWN, "To the newest", size = 44.dp, back = Ink.button) { scope.launch { list.animateScrollToItem(0); end = true } }
        }
    }
    AnimatedVisibility(!typing, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
        Column {
            if (v.steps.isNotEmpty() && !v.later) Row(
                Modifier.fillMaxWidth().padding(16.dp, 0.dp, 16.dp, 10.dp).background(Ink.card, RoundedCornerShape(20.dp)).press("Finish setting up", RoundedCornerShape(20.dp)) { v.tab = Tab.LINK }.padding(16.dp, 6.dp, 4.dp, 6.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
            ) {
                Icon(v.steps[0].icon, color = Ink.accent)
                Column(Modifier.weight(1f)) {
                    T(if (v.steps.size == 1) "One thing left to switch on" else "${v.steps.size} things left to switch on", size = 15f, weight = 600, lines = 1)
                    T(v.steps.joinToString(", ") { it.short }, size = 13f, color = Ink.dim, lines = 1)
                }
                Round(Draw.CLOSE, "Later", back = Color.Transparent, ink = Ink.dim) { v.later = true }
            }
            Chips(t, v, a)
        }
    }
    Writer(v, a)
}

/** The laptop's name and how it is, over its own landscape. Two lines tall, or one while there is a lot to read. */
@Composable
private fun Top(t: Talk, v: View, a: Acts, tight: Boolean) {
    val more by animateFloatAsState(if (tight) 0f else 1f, androidx.compose.animation.core.spring(0.85f, 300f), label = "top")
    val (s, c) = wayText(t)
    val m = t.laptop
    Box(Modifier.fillMaxWidth().clipToBounds()) {
        // Always the same size behind it, so that it is not drawn anew while the head shrinks.
        Box(Modifier.matchParentSize().clipToBounds(), Alignment.TopCenter) {
            Box(Modifier.fillMaxWidth().requiredHeight(216.dp)) {
                Landscape(R.drawable.scene_head, Modifier.fillMaxSize(), clear = true)
                if (Wall.pic == null) Stars(Modifier.fillMaxSize())
            }
        }
        Box(Modifier.matchParentSize().background(Brush.verticalGradient(0f to Ink.back.copy(alpha = 0.7f), 0.4f to Ink.back.copy(alpha = 0.4f), 1f to Ink.back)))
        Box(Modifier.matchParentSize().background(Brush.horizontalGradient(0f to Ink.back.copy(alpha = 0.7f), 0.5f to Ink.back.copy(alpha = 0.4f), 0.8f to Color.Transparent)))
        Row(Modifier.fillMaxWidth().statusBarsPadding().padding(20.dp, 6.dp, 10.dp, 6.dp + 58.dp * more), verticalAlignment = Alignment.CenterVertically) {
            // It thinks along, is glad about what is done, and falls apart while the laptop is away.
            val last = t.lines.lastOrNull()
            val busy = last != null && (last.state == "working" || last.me && last.state == "sending")
            val feel = androidx.compose.ui.platform.LocalContext.current
            val news = t.lines.lastOrNull { !it.me && (it.state == "done" || it.state == "failed") }
            val seen = remember { arrayOf(news?.id, t.here) }
            LaunchedEffect(news?.id, t.here) {
                if (seen[0] != news?.id && news != null && fresh(news)) { if (news.state == "failed") Feel.fail(feel) else Feel.done(feel) }
                else if (seen[1] == false && t.here) Feel.thunk(feel)
                seen[0] = news?.id; seen[1] = t.here
            }
            Core(Modifier.padding(end = 10.dp).size(44.dp + 16.dp * more).press("Talk to it", CircleShape) { a.speak() }, if (!t.here) Mood.AWAY else if (busy) Mood.THINK else Mood.IDLE, t.lines.lastOrNull { !it.me && it.state == "done" }?.id, 130)
            Column(Modifier.weight(1f).press("Connection", RoundedCornerShape(12.dp)) { v.tab = Tab.LINK }.padding(vertical = 2.dp)) {
                T(m.name.ifEmpty { v.name.ifEmpty { "My laptop" } }, Modifier.semantics { heading() }, size = 18f + 5f * more, weight = 650, lines = 1)
                Row(Modifier.semantics { liveRegion = LiveRegionMode.Polite }, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    Pulse(c, t.here)
                    val facts = listOfNotNull(m.battery?.let { "$it%" + if (m.charging) " charging" else "" }, m.vitals?.cpu?.let { "$it °C" })
                    T(if (t.here && facts.isNotEmpty()) (listOf(if (t.way == Way.RELAY) "Online" else "Near") + facts).joinToString("  ·  ") else s, size = 13.5f, color = Ink.soft, lines = 1)
                }
            }
            Box(Modifier.padding(end = 8.dp)) {
                Round(Draw.BELL, if (t.unread > 0) "Laptop notifications, ${t.unread} new" else "Laptop notifications", size = 44.dp, back = Color(0x99191D33), ink = Ink.soft) { v.page = Page.NOTICES }
                if (t.unread > 0) Box(Modifier.align(Alignment.TopEnd).widthIn(min = 20.dp).height(20.dp).background(Ink.accent, CircleShape).padding(horizontal = 5.dp), Alignment.Center) {
                    T(if (t.unread > 9) "9+" else "${t.unread}", size = 12f, weight = 650, color = Ink.ink, lines = 1)
                }
            }
            Round(Draw.MORE, "Settings", size = 44.dp, back = Color(0x99191D33), ink = Ink.soft) { v.page = Page.SETTINGS }
        }
    }
}

private fun fresh(l: Line) = System.currentTimeMillis() / 1000 - l.at in -5..6

/** What has just been said grows out of its corner. */
@Composable
private fun Arrive(l: Line, content: @Composable () -> Unit) {
    val x = remember(l.id) { androidx.compose.animation.core.Animatable(if (fresh(l)) 0f else 1f) }
    LaunchedEffect(l.id) { x.animateTo(1f, androidx.compose.animation.core.spring(0.68f, 340f)) }
    Box(Modifier.fillMaxWidth().graphicsLayer {
        val k = x.value
        alpha = k.coerceIn(0f, 1f); scaleX = 0.86f + 0.14f * k; scaleY = scaleX; translationY = (1 - k) * 18.dp.toPx()
        transformOrigin = TransformOrigin(if (l.me) 1f else 0f, 1f)
    }) { content() }
}

private val LINK = Regex("https?://[^\\s<>\"]+[^\\s<>\".,;:!?)]")

/** Text whose links open. */
@Composable
private fun Rich(text: String, color: Color = Ink.text) {
    val l = remember(text) { LINK.findAll(text).toList() }
    if (l.isEmpty()) T(text, color = color)
    else androidx.compose.foundation.text.BasicText(remember(text, color) {
        buildAnnotatedString {
            withStyle(SpanStyle(color)) { append(text) }
            val look = androidx.compose.ui.text.TextLinkStyles(SpanStyle(Who.PC, textDecoration = androidx.compose.ui.text.style.TextDecoration.Underline))
            for (m in l) addLink(androidx.compose.ui.text.LinkAnnotation.Url(m.value, look), m.range.first, m.range.last + 1)
        }
    }, style = style(color = color))
}

/** Holding a message copies it. */
@Composable
private fun Modifier.copies(text: String): Modifier {
    val c = androidx.compose.ui.platform.LocalContext.current
    val x = remember { androidx.compose.animation.core.Animatable(0f) }
    val scope = rememberCoroutineScope()
    val copy = {
        c.getSystemService(android.content.ClipboardManager::class.java).setPrimaryClip(android.content.ClipData.newPlainText("LinkAgent", text))
        Feel.thunk(c)
        // Newer Androids say so themselves.
        if (android.os.Build.VERSION.SDK_INT < 33) android.widget.Toast.makeText(c, "Copied", android.widget.Toast.LENGTH_SHORT).show()
        scope.launch { x.snapTo(1f); x.animateTo(0f, tween(500)) }
        true
    }
    return if (text.isEmpty()) this else graphicsLayer { scaleX = 1f + 0.03f * x.value; scaleY = scaleX; alpha = 1f - 0.35f * x.value }
        .pointerInput(text) { detectTapGestures(onLongPress = { copy() }) }
        .semantics { onLongClick("Copy") { copy() } }
}

/** New words appear one after the other. The space for all of them is there from the start, so nothing jumps. */
@Composable
private fun Words(text: String, color: Color, live: Boolean) {
    val n = remember(text) { androidx.compose.animation.core.Animatable(if (live) 0f else text.length.toFloat()) }
    LaunchedEffect(text) { n.animateTo(text.length.toFloat(), tween((text.length * 9).coerceIn(150, 1400), easing = androidx.compose.animation.core.LinearEasing)) }
    if (n.value >= text.length) Rich(text, color)
    else {
        val at = n.value.toInt()
        androidx.compose.foundation.text.BasicText(buildAnnotatedString { withStyle(SpanStyle(color)) { append(text.take(at)) }; withStyle(SpanStyle(Color.Transparent)) { append(text.drop(at)) } }, style = style(color = color))
    }
}

/** One button next to a short answer. A long answer needs the whole width, and the button goes below. */
private fun beside(l: Line) = l.buttons.size == 1 && l.text.length <= 60 && l.state != "working"

@Composable
private fun Bubble(l: Line, t: Talk, v: View, a: Acts) = if (l.me) Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp), Alignment.End) {
    val pic = l.picture
    if (pic != null) Box(Modifier.widthIn(max = 300.dp)) { Shown(pic, l.text, v, a) }
    else Box(Modifier.widthIn(max = 300.dp).copies(l.text).background(Brush.linearGradient(if (l.from.isEmpty()) listOf(Ink.bubble, mix(Ink.bubble, Ink.accent, 0.22f)) else Who.colour(l.from).let { listOf(mix(Ink.card, it, 0.2f), mix(Ink.card, it, 0.38f)) }), RoundedCornerShape(22.dp, 22.dp, 6.dp, 22.dp)).padding(16.dp, 10.dp)) { Rich(l.text) }
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        val sending = l.state == "sending"
        Icon(if (sending) Draw.TICK else Draw.TICKS, color = if (sending) Ink.dim else Who.colour(l.from), size = 16.dp, box = 18f, stroke = 1.7f)
        T(when { sending -> "Sending"; l.from == "Laptop" -> "From the laptop, ${clock(l.at)}"; l.from.isNotEmpty() -> "From ${l.from}, ${clock(l.at)}"; else -> "Seen ${clock(l.at)}" }, size = 12f, color = Ink.dim)
    }
} else Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
    if (l.steps.isNotEmpty()) StepsCard(l.steps)
    if (l.state == "working" && l.steps.isEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) { Core(Modifier.size(38.dp), Mood.THINK, dots = 90); T(l.text, color = Ink.soft) }
    else if (l.from.isNotEmpty()) Said(l, v, a)
    else if (l.text.isNotEmpty() && l.state != "working") Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        val live = remember(l.id) { fresh(l) }
        Box(Modifier.weight(1f).copies(l.text)) { Words(l.text, when (l.state) { "failed" -> Ink.bad; "sending" -> Ink.dim; else -> Ink.text }, live) }
        if (beside(l)) l.buttons.single().let { b -> Btn(b.label, kind = Kind.OUTLINE, height = 44.dp) { a.say(b.say) } }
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
    if (l.from.isEmpty()) l.picture?.let { Shown(it, l.text, v, a) }
    if (l.buttons.isNotEmpty() && !beside(l)) Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(10.dp)) { for (b in l.buttons) Btn(b.label, kind = Kind.OUTLINE, height = 44.dp) { a.say(b.say) } }
}

private fun mix(a: Color, b: Color, k: Float) = androidx.compose.ui.graphics.lerp(a, b, k)

@Composable
private fun Shown(x: Picture, what: String, v: View, a: Acts) {
    if (x.secs > 0) return Sound(x, a)
    val pic by produceState<ImageBitmap?>(null, x.name) {
        // Far from home it can take a second try.
        for (i in 0 until 3) { value = withContext(Dispatchers.IO) { runCatching { a.load(x.name, x.size) }.getOrNull() }; if (value != null) break; kotlinx.coroutines.delay(2500) }
    }
    val p = pic
    // A very tall one is shown in part. A tap shows all of it.
    Box(Modifier.fillMaxWidth().aspectRatio(if (p == null) 16f / 9 else (p.width / p.height.toFloat()).coerceAtLeast(0.72f)).clip(RoundedCornerShape(18.dp)).background(Ink.card).border(1.dp, Ink.hair, RoundedCornerShape(18.dp)), Alignment.Center) {
        if (p == null) Working() else Image(p, what, Modifier.fillMaxSize().press("Open") { v.full = Shot(p, x.screens) }, contentScale = ContentScale.Crop, alignment = Alignment.TopCenter)
    }
}

/** A sound: its shape, how far it is, and a button. A tap on the shape goes there. */
@Composable
private fun Sound(x: Picture, a: Acts) {
    val on = Sounds.name == x.name
    val at = if (on) Sounds.at else 0f
    val state = when { on && Sounds.failed -> "It did not arrive. Tap to try again"; on && Sounds.loading -> "Getting it"; else -> length(if (at > 0f) at * x.secs else x.secs) }
    Row(Modifier.widthIn(max = 300.dp).fillMaxWidth().background(Ink.card, RoundedCornerShape(22.dp)).border(1.dp, Ink.hair, RoundedCornerShape(22.dp)).padding(10.dp, 10.dp, 16.dp, 10.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        val playing = on && Sounds.playing
        Round(if (playing) Draw.PAUSE else Draw.PLAY, if (playing) "Pause" else "Play", size = 46.dp, back = Ink.accent, ink = Ink.back, solid = !playing) { a.play(x) }
        Column(Modifier.weight(1f), Arrangement.spacedBy(5.dp)) {
            val (done, left) = Ink.accent to Ink.dim.copy(alpha = 0.45f)
            Canvas(Modifier.fillMaxWidth().height(30.dp).pointerInput(x.name) { detectTapGestures { if (Sounds.name == x.name) Sounds.go(it.x / size.width) } }) {
                val wave = x.wave.ifEmpty { listOf(30) }
                val step = size.width / wave.size
                wave.forEachIndexed { i, w ->
                    val h = (size.height * w / 100f).coerceAtLeast(3.dp.toPx())
                    drawRoundRect(if ((i + 0.5f) / wave.size < at) done else left, Offset(i * step + step * 0.2f, (size.height - h) / 2), Size(step * 0.6f, h), CornerRadius(step * 0.3f))
                }
            }
            T(state, size = 12f, color = if (on && Sounds.failed) Ink.bad else Ink.dim, lines = 1)
        }
    }
}

private fun length(s: Float) = s.toInt().coerceAtLeast(1).let { "${it / 60}:${(it % 60).toString().padStart(2, '0')}" }

/** What a program on the laptop says, such as Claude, in its own colour. */
@Composable
private fun Said(l: Line, v: View, a: Acts) {
    val color = Who.colour(l.from)
    val shape = RoundedCornerShape(6.dp, 24.dp, 24.dp, 24.dp)
    val live = remember(l.id) { fresh(l) }
    Column(Modifier.fillMaxWidth().copies(l.text).background(Brush.linearGradient(listOf(mix(Ink.card, color, 0.24f), mix(Ink.card, color, 0.07f))), shape).border(1.dp, mix(Ink.card, color, 0.42f), shape).padding(14.dp, 12.dp, 14.dp, 14.dp), Arrangement.spacedBy(10.dp)) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(9.dp), Alignment.CenterVertically) {
            Mark(color, Modifier.size(26.dp), live)
            T(l.from, Modifier.weight(1f), size = 15f, weight = 650, color = color, lines = 1)
            T(clock(l.at), size = 12f, color = Ink.dim, lines = 1)
        }
        if (l.text.isNotEmpty()) Words(l.text, if (l.state == "failed") Ink.bad else Ink.text, live)
        l.picture?.let { Shown(it, "Picture from ${l.from}", v, a) }
    }
}

/** A request with several steps: which are done, which one is on, and what came of them. */
@Composable
private fun StepsCard(l: List<Stage>) = Column(Modifier.fillMaxWidth().background(Ink.card, RoundedCornerShape(22.dp)).padding(16.dp, 14.dp), Arrangement.spacedBy(12.dp)) {
    for (s in l) Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.padding(top = 1.dp).size(22.dp), Alignment.Center) {
            when (s.state) {
                "working" -> Ring(Modifier.size(22.dp), true)
                "done" -> Icon(Draw.CHECK, color = Ink.good, size = 20.dp)
                "failed" -> Icon(Draw.CLOSE, color = Ink.bad, size = 20.dp)
                else -> Box(Modifier.size(7.dp).background(Ink.line, CircleShape))
            }
        }
        Column(Modifier.weight(1f)) {
            T(s.text, size = 15f, weight = if (s.state == "working") 600 else 500, color = if (s.state == null) Ink.dim else Ink.text)
            if (s.note.isNotEmpty()) T(s.note, size = 13f, color = if (s.state == "failed") Ink.bad else Ink.dim)
        }
    }
}

/** What an AI agent or a build says about its work. */
@Composable
fun ReportCard(r: Report) = Column(Modifier.fillMaxWidth().background(Brush.linearGradient(listOf(mix(Ink.card, Who.colour(r.from), 0.2f), Ink.card)), RoundedCornerShape(20.dp)).border(1.dp, mix(Ink.card, Who.colour(r.from), 0.3f), RoundedCornerShape(20.dp)).padding(16.dp, 13.dp), Arrangement.spacedBy(8.dp)) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        when (r.phase) {
            "done" -> Icon(Draw.CHECK, color = Ink.good)
            "failed" -> Icon(Draw.CLOSE, color = Ink.bad)
            "waiting" -> Icon(Draw.BELL, color = Color(0xFFFFCF9E))
            else -> Ring(Modifier.size(22.dp), true, Who.colour(r.from))
        }
        Column(Modifier.weight(1f)) {
            T(r.task.ifEmpty { r.from }, size = 15f, weight = 600, lines = 1)
            T(listOf(r.from, clock(r.at)).joinToString(", "), size = 12.5f, color = Ink.dim, lines = 1)
        }
        if (r.percent != null) Percent(r.percent.toFloat(), 3.6.dp)
    }
    if (r.text.isNotEmpty()) T(r.text, size = 14f, color = Ink.soft, lines = 4)
    if (r.percent != null && r.phase == "running") Dots(r.percent.toFloat())
}

/** The dot beside the connection. It breathes while the laptop is there. */
@Composable
fun Pulse(c: Color, alive: Boolean) {
    val t = ticks(alive) { 15 }
    Canvas(Modifier.size(8.dp)) {
        val x = if (alive) t.value / 2.4f % 1f else 0f
        if (alive) drawCircle(c.copy(alpha = 0.45f * (1 - x)), size.minDimension / 2 * (1 + 1.6f * x))
        drawCircle(c)
    }
}

@Composable
fun Working() {
    val t = ticks()
    Canvas(Modifier.size(44.dp, 20.dp)) {
        val x = t.value / 1.1f % 1f * 5f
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
private fun Chips(t: Talk, v: View, a: Acts) = Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(20.dp, 4.dp, 20.dp, 10.dp), Arrangement.spacedBy(8.dp)) {
    // What is useful right now comes first.
    val l = buildList {
        if (t.jobs.any { it.active }) { add("How's my download?"); add(if (t.after.isEmpty()) "Shut down when it's done" else "Keep it on") }
        if (t.reports.any { it.phase == "running" }) add("What is Claude doing?")
        if (t.laptop.playing) add("Pause")
        add("Show my screen"); add("How hot is it?"); add("What did I miss?"); add("Find my latest download"); add("What can you do?")
    }
    if (v.copied) Btn("Send what I copied", kind = Kind.STRONG, icon = Draw.CLIP, height = 42.dp) { v.copied = false; a.more(More.CLIP_SEND) }
    for (x in l) Btn(x, kind = Kind.OUTLINE, height = 42.dp) { a.say(x) }
}

@Composable
private fun Writer(v: View, a: Acts) {
    val focus = remember { FocusRequester() }
    val feel = androidx.compose.ui.platform.LocalContext.current
    var sent by remember { mutableStateOf(0) }
    LaunchedEffect(v.type) { if (v.type) { runCatching { focus.requestFocus() }; v.type = false } }
    val send = {
        val text = v.draft.text.trim()
        if (text.isNotEmpty()) { sent++; Feel.thunk(feel); v.draft = TextFieldValue(); a.say(text) }
    }
    Row(Modifier.fillMaxWidth().imePadding().padding(16.dp, 0.dp, 16.dp, 10.dp).background(Ink.field, RoundedCornerShape(28.dp)).padding(4.dp), verticalAlignment = Alignment.Bottom) {
        Round(Draw.PLUS, "Add", back = Color.Transparent, ink = Ink.soft) { a.add() }
        BasicTextField(
            v.draft, { v.draft = it }, Modifier.weight(1f).align(Alignment.CenterVertically).padding(vertical = 12.dp).focusRequester(focus).enter { send() }, textStyle = style(), cursorBrush = SolidColor(Ink.accent), maxLines = 5,
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Send), keyboardActions = KeyboardActions(onSend = { send() }),
            decorationBox = { inner -> Box { if (v.draft.text.isEmpty()) T("Message your laptop", color = Ink.dim, lines = 1); inner() } },
        )
        val full = v.draft.text.isNotBlank()
        AnimatedContent(full, transitionSpec = { (scaleIn(androidx.compose.animation.core.spring(0.5f, 600f), 0.4f) + fadeIn(tween(90))) togetherWith (scaleOut(tween(90), 0.4f) + fadeOut(tween(90))) }, label = "send") { f ->
            Round(if (f) Draw.SEND else Draw.MIC, if (f) "Send" else "Speak", Modifier.burst(sent), back = Ink.accent, ink = Ink.ink) { if (f) send() else a.speak() }
        }
    }
}

