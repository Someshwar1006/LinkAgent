package app.linkagent

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** One monitor in a picture of all of them. Its place is a share of the whole picture. */
data class Area(val name: String, val x: Float = 0f, val y: Float = 0f, val w: Float = 1f, val h: Float = 1f)

/** What the laptop's monitors show. The one in use comes first. */
class Shot(val pic: ImageBitmap, val screens: List<Area> = emptyList())

private const val ALL = "All"

/** The part of the picture that is shown: a monitor by its name, or everything. Without a choice it is the one in use. */
private fun Shot.area(name: String?) = if (name == ALL) Area(ALL) else screens.find { it.name == name } ?: screens.firstOrNull() ?: Area(ALL)

/** A picture to move around in: two fingers make it bigger, a double tap too. */
@Composable
private fun Zoomed(pic: ImageBitmap, area: Area, m: Modifier = Modifier, tap: () -> Unit) {
    var zoom by remember(area.name) { mutableFloatStateOf(1f) }
    var at by remember(area.name) { mutableStateOf(Offset.Zero) }
    val touched by rememberUpdatedState(tap)
    val wide = pic.width * area.w
    val high = pic.height * area.h
    val shape by rememberUpdatedState(Size(wide, high))

    /** How big it is at [z], and where its corner may be: never further than its own edges. */
    fun fit(room: Size, z: Float): Size = minOf(room.width / shape.width, room.height / shape.height).let { Size(shape.width * it * z, shape.height * it * z) }
    fun held(room: Size, s: Size, p: Offset): Offset {
        fun one(r: Float, s: Float, p: Float) = if (s <= r) (r - s) / 2 else p.coerceIn(r - s, 0f)
        return Offset(one(room.width, s.width, p.x), one(room.height, s.height, p.y))
    }
    fun change(room: Size, center: Offset, pan: Offset, by: Float) {
        val old = held(room, fit(room, zoom), at)
        val z = (zoom * by).coerceIn(1f, 8f)
        at = held(room, fit(room, z), center - (center - old) * (z / zoom) + pan)
        zoom = z
    }
    Canvas(
        m.semantics { contentDescription = "The laptop's screen" }
            .pointerInput(area.name) { detectTransformGestures { c, pan, by, _ -> change(Size(size.width.toFloat(), size.height.toFloat()), c, pan, by) } }
            .pointerInput(area.name) {
                detectTapGestures(onDoubleTap = { change(Size(size.width.toFloat(), size.height.toFloat()), it, Offset.Zero, if (zoom > 1.2f) 1 / zoom else 2.5f) }) { touched() }
            },
    ) {
        val s = fit(size, zoom)
        val p = held(size, s, at)
        drawImage(
            pic, IntOffset((pic.width * area.x).roundToInt(), (pic.height * area.y).roundToInt()), IntSize(wide.roundToInt().coerceAtLeast(1), high.roundToInt().coerceAtLeast(1)),
            IntOffset(p.x.roundToInt(), p.y.roundToInt()), IntSize(s.width.roundToInt(), s.height.roundToInt()), filterQuality = FilterQuality.Medium,
        )
    }
}

/** Which monitor, and the way out. They go away by themselves, so that nothing covers the picture. */
@Composable
private fun Bars(shown: Boolean, s: Shot?, area: Area?, m: Modifier = Modifier, close: () -> Unit, turn: (() -> Unit)?, pick: (String) -> Unit) = AnimatedVisibility(shown, m, fadeIn(), fadeOut()) {
    Row(Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.safeDrawing).padding(12.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        val glass = Color(0xD9191D33)
        Round(Draw.CLOSE, "Close", back = glass, act = close)
        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
            if (s != null && s.screens.size > 1) for (x in s.screens.map { it.name } + ALL) {
                val on = x == area?.name
                Box(Modifier.height(48.dp).background(if (on) Ink.accent else glass, RoundedCornerShape(24.dp)).press(x, RoundedCornerShape(24.dp)) { pick(x) }.padding(horizontal = 18.dp), Alignment.Center) {
                    T(x, size = 15f, weight = 600, color = if (on) Ink.ink else Ink.text, lines = 1)
                }
            }
        }
        if (turn != null) Round(Draw.TURN, "Turn the picture", back = glass, act = turn)
    }
}

/** A picture out of the conversation, on the whole screen. */
@Composable
fun Full(s: Shot, close: () -> Unit) {
    var which by remember { mutableStateOf<String?>(null) }
    var bars by remember { mutableStateOf(true) }
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        Zoomed(s.pic, s.area(which), Modifier.fillMaxSize()) { bars = !bars }
        Bars(bars, s, s.area(which), Modifier.align(Alignment.TopCenter), close, null) { which = it }
    }
}

/** The laptop's screen as it is now. New pictures come as fast as the laptop makes them, only while somebody looks. */
@Composable
fun ScreenPage(v: View, a: Acts) {
    var shot by remember { mutableStateOf<Shot?>(null) }
    var bad by remember { mutableStateOf("") }
    var which by remember { mutableStateOf<String?>(null) }
    var bars by remember { mutableStateOf(true) }
    DisposableEffect(Unit) { a.wide(true); onDispose { a.wide(false) } }
    LaunchedEffect(Unit) {
        while (true) {
            val r = withContext(Dispatchers.IO) { runCatching { a.look() } }
            r.onSuccess { if (it != null) { shot = it; bad = "" } }.onFailure { bad = it.message ?: "The laptop did not answer." }
            delay(if (r.getOrNull() != null) 200 else 2000)
        }
    }
    // The one in use at the beginning stays the one that is shown, also when the mouse moves on.
    LaunchedEffect(shot != null) { if (which == null) which = shot?.screens?.firstOrNull()?.name }
    LaunchedEffect(bars, which) { if (bars) { delay(4000); if (shot != null) bars = false } }
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        val s = shot
        if (s != null) Zoomed(s.pic, s.area(which), Modifier.fillMaxSize()) { bars = !bars }
        else Column(Modifier.align(Alignment.Center).padding(32.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
            Working()
            T(bad.ifEmpty { "Fetching your screen" }, color = if (bad.isEmpty()) Ink.soft else Ink.bad, align = TextAlign.Center)
        }
        Bars(bars || s == null, s, s?.area(which), Modifier.align(Alignment.TopCenter), { v.page = Page.MAIN }, { a.turn() }) { which = it }
        // The last picture stays, but nobody should take it for the present.
        if (s != null && bad.isNotEmpty()) Box(Modifier.align(Alignment.BottomCenter).windowInsetsPadding(WindowInsets.safeDrawing).padding(12.dp).background(Color(0xE6191D33), RoundedCornerShape(20.dp)).padding(18.dp, 10.dp)) {
            T("Not up to date. $bad", size = 14f, color = Ink.bad)
        }
    }
}
