package app.linkagent

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Paint
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Calendar
import kotlin.math.floor
import kotlin.math.roundToInt
import kotlin.math.sqrt

val VIOLET = Color(0xFFB9A7F5)

/** The colours of the wallpaper's night, and what is drawn with them. */
object Ink {
    val back = Color(0xFF0B0D18)
    val text = Color(0xFFF2F5F8)
    val soft = Color(0xFFC9CFE0)
    val dim = Color(0xFFA9B0C6)
    val card = Color(0xFF15182B)
    val field = Color(0xFF1D2138)
    val button = Color(0xFF262B4A)
    val unlit = Color(0xFF2B3052)
    var bubble by mutableStateOf(Color(0xFF2D2956))
        internal set
    val line = Color(0xFF3A3F66)
    val hair = Color(0xFF1D2138)
    /** The night's violet, or the colour of the picture on the laptop's desktop. */
    var accent by mutableStateOf(VIOLET)
        internal set
    val ink = Color(0xFF14112A)
    val good = Color(0xFF8EE3B0)
    val bad = Color(0xFFFFB3A1)
    private val dawn = listOf(Color(0xFF8F86E6), Color(0xFFE9A9D6), Color(0xFFFFC56B))
    private val fire = listOf(Color(0xFFE98BA6), Color(0xFFF4A888), Color(0xFFFFC56B))
    fun shade(t: Float, warm: Boolean = false): Color {
        val l = if (warm) fire else dawn
        return if (t < 0.5f) lerp(l[0], l[1], t * 2) else lerp(l[1], l[2], t * 2 - 1)
    }
}

@OptIn(ExperimentalTextApi::class)
private fun cut(w: Int) = Font(R.font.ui, FontWeight(w), variationSettings = FontVariation.Settings(FontVariation.weight(w)))
val Face = FontFamily(cut(400), cut(500), cut(600), cut(650))

fun style(size: Float = 16f, weight: Int = 400, color: Color = Ink.text, align: TextAlign = TextAlign.Start) = TextStyle(
    color = color, fontFamily = Face, fontSize = size.sp, fontWeight = FontWeight(weight), lineHeight = (size * if (size > 22) 1.25f else 1.45f).sp, textAlign = align,
)

@Composable
fun T(text: String, m: Modifier = Modifier, size: Float = 16f, weight: Int = 400, color: Color = Ink.text, lines: Int = Int.MAX_VALUE, align: TextAlign = TextAlign.Start, strike: Boolean = false) =
    BasicText(text, m, style(size, weight, color, align).let { if (strike) it.copy(textDecoration = androidx.compose.ui.text.style.TextDecoration.LineThrough) else it }, maxLines = lines, overflow = if (lines == 1) TextOverflow.MiddleEllipsis else TextOverflow.Ellipsis)

/** A light veil over whatever is pressed, which gives way a little and springs back. */
object Veil : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = Node(interactionSource)
    override fun hashCode() = 1
    override fun equals(other: Any?) = other === this
    private class Node(val from: InteractionSource) : Modifier.Node(), DrawModifierNode {
        /** 0 at rest, 1 pressed, a little below 0 when it springs back. */
        private val at = androidx.compose.animation.core.Animatable(0f)
        override fun onAttach() {
            coroutineScope.launch {
                from.interactions.collect {
                    val to = when (it) { is PressInteraction.Press -> 1f; is PressInteraction.Release, is PressInteraction.Cancel -> 0f; else -> return@collect }
                    launch { at.animateTo(to, if (to == 1f) tween(90) else spring(0.42f, 520f)) }
                }
            }
        }
        override fun ContentDrawScope.draw() {
            val x = at.value
            // Wide things move by about as many dots as small ones.
            val s = 1f - x * (10.dp.toPx() / maxOf(size.width, 1f)).coerceAtMost(0.07f)
            scale(s, s) { this@draw.drawContent() }
            if (x > 0f) scale(s, s) { drawRect(Color.White, alpha = 0.1f * x.coerceAtMost(1f)) }
        }
    }
}

@Composable
fun Modifier.press(label: String? = null, shape: Shape = RoundedCornerShape(14.dp), on: Boolean = true, held: String? = null, hold: (() -> Unit)? = null, act: () -> Unit): Modifier =
    clip(shape).combinedClickable(remember { MutableInteractionSource() }, Veil, on, label, Role.Button, held, hold, onClick = act)

/** The Enter key of a real keyboard, such as the laptop's when this app is in a window there. With Shift it starts a new line. */
fun Modifier.enter(act: () -> Unit): Modifier = onPreviewKeyEvent {
    val key = it.nativeKeyEvent
    val hit = (key.keyCode == android.view.KeyEvent.KEYCODE_ENTER || key.keyCode == android.view.KeyEvent.KEYCODE_NUMPAD_ENTER) && !key.isShiftPressed
    if (hit && key.action == android.view.KeyEvent.ACTION_DOWN && key.repeatCount == 0) act()
    hit
}

/** A line drawing on a 22 by 22 grid, given as an SVG path. */
@Composable
fun Icon(path: String, m: Modifier = Modifier, color: Color = Ink.soft, size: Dp = 22.dp, box: Float = 22f, stroke: Float = 1.8f, solid: Boolean = false) {
    val p = remember(path) { PathParser().parsePathString(path).toPath() }
    Canvas(m.size(size)) {
        val s = this.size.minDimension / box
        scale(s, s, Offset.Zero) { if (solid) drawPath(p, color); drawPath(p, color, style = Stroke(stroke, cap = StrokeCap.Round, join = StrokeJoin.Round)) }
    }
}

object Draw {
    const val CHAT = "M4 4.500h14a1.500 1.500 0 0 1 1.500 1.500v8a1.500 1.500 0 0 1-1.500 1.500H10L6 19v-3.500H4A1.500 1.500 0 0 1 2.500 14V6A1.500 1.500 0 0 1 4 4.500Z"
    const val SLIDERS = "M3 7h8M15 7h4M3 15h3M10 15h9M13 5a2 2 0 1 0 .010 0M8 13a2 2 0 1 0 .010 0"
    const val DOWN = "M11 3v11M6.500 9.500 11 14l4.500-4.500M4 18.500h14"
    const val PLUS = "M11 4v14M4 11h14"
    const val MIC = "M11 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3ZM5 10.500a6 6 0 0 0 12 0M11 16.500V19.500"
    const val SEND = "M11 18V4M5 10l6-6 6 6"
    const val MORE = "M11 5v.010M11 11v.010M11 17v.010"
    const val BACK = "M13.500 4.500 7 11l6.500 6.500"
    const val NEXT = "M8.500 4.500 15 11l-6.500 6.500"
    const val CLOSE = "M5.500 5.500l11 11M16.500 5.500l-11 11"
    const val PAUSE = "M8 5v12M14 5v12"
    const val PLAY = "M7 4.500v13l10-6.500Z"
    const val PREV = "M16 5v12L7 11ZM6 5v12"
    const val SKIP = "M6 5v12l9-6ZM16 5v12"
    const val VOLUME = "M3 8.500v5h3.500L11 17.500v-13L6.500 8.500ZM14 8a4.500 4.500 0 0 1 0 6M16.500 5.500a8 8 0 0 1 0 11"
    const val SUN = "M11 7.500a3.500 3.500 0 1 0 .010 0M11 2v2M11 18v2M2 11h2M18 11h2M4.600 4.600 6 6M16 16l1.400 1.400M4.600 17.400 6 16M16 6l1.400-1.400"
    const val SCREEN = "M3 4h16v10H3ZM8 18h6M11 14v4"
    const val FIND = "M10 4a6 6 0 1 0 .010 0M14.500 14.500 19 19"
    const val GAMES = "M7 6h8a5 5 0 0 1 5 6l-.500 2a2.500 2.500 0 0 1-4.500 1l-1.500-2h-5L7 15a2.500 2.500 0 0 1-4.500-1L2 12a5 5 0 0 1 5-6ZM7 8.500v3M5.500 10h3M15 10h.010"
    const val CLIP = "M7 5H5.500A1.500 1.500 0 0 0 4 6.500v11A1.500 1.500 0 0 0 5.500 19h11a1.500 1.500 0 0 0 1.500-1.500v-11A1.500 1.500 0 0 0 16.500 5H15M8 3h6v4H8Z"
    const val LOCK = "M5 10h12v9H5ZM7.500 10V7a3.500 3.500 0 0 1 7 0v3"
    const val QUIET = "M11 3a8 8 0 1 0 .010 0M7.500 11h7"
    const val MOON = "M18.500 13A8 8 0 0 1 9 3.500a8 8 0 1 0 9.500 9.500Z"
    const val HEAD = "M4 13v-2a7 7 0 0 1 14 0v2M4 12.500h2.500v5H5a1 1 0 0 1-1-1ZM18 12.500h-2.500v5H17a1 1 0 0 0 1-1Z"
    const val BELL = "M5 15.500V10a6 6 0 0 1 12 0v5.500l1.500 1.500h-15ZM9 19.500h4"
    const val PHONE = "M7 2.500h8A1.500 1.500 0 0 1 16.500 4v14a1.500 1.500 0 0 1-1.500 1.500H7A1.500 1.500 0 0 1 5.500 18V4A1.500 1.500 0 0 1 7 2.500ZM10 16.500h2"
    const val CALL = "M5 3.500h3l1.500 4-2 1.500a10 10 0 0 0 5 5l1.500-2 4 1.500v3a2 2 0 0 1-2 2A14 14 0 0 1 3 5.500a2 2 0 0 1 2-2Z"
    const val FINGER = "M6 17c1-2 1-4 1-6a4 4 0 0 1 8 0c0 3 0 5-1 7.500M11 11c0 3.500-.500 5.500-1.500 8M4 13.500c.300-1 .300-2 .300-3a6.700 6.700 0 0 1 13.400 0c0 1.500 0 3-.300 4.500"
    const val SPARK = "M11 3l1.800 5.200L18 10l-5.200 1.800L11 17l-1.800-5.200L4 10l5.200-1.800Z"
    const val APPS = "M4 4h5v5H4ZM13 4h5v5h-5ZM4 13h5v5H4ZM13 13h5v5h-5Z"
    const val KEYS = "M3 6h16v10H3ZM6 9v.010M9 9v.010M12 9v.010M15 9v.010M7 13h8"
    const val TERM = "M3 4.500h16v13h-16ZM6 8l3 3-3 3M11 14h5"
    const val CAR = "M3.500 12l2-5.200A1.500 1.500 0 0 1 6.900 5.800h8.200a1.500 1.500 0 0 1 1.400 1l2 5.200v5h-15ZM3.500 12h15M6.800 14.500v.010M15.200 14.500v.010M5.500 17v1.700M16.500 17v1.700"
    const val MOUSE = "M11 3a5 5 0 0 1 5 5v6a5 5 0 0 1-10 0V8a5 5 0 0 1 5-5ZM11 7v3"
    const val CLOCK = "M11 3a8 8 0 1 0 .010 0M11 6.500V11l3 2"
    const val IMAGE = "M3.500 4.500h15v13h-15ZM7.500 8a1 1 0 1 0 .010 0M3.500 15l4.500-4 3.500 3 2.500-2 4.500 3.500"
    const val FOLDER = "M3 6.500A1.500 1.500 0 0 1 4.500 5h4l2 2.500h7A1.500 1.500 0 0 1 19 9v7a1.500 1.500 0 0 1-1.500 1.500h-13A1.500 1.500 0 0 1 3 16Z"
    const val FILM = "M3.500 5h15v12h-15ZM9.500 8.500v5l4-2.500Z"
    const val NOTE = "M8 16.500V5.500l9-2v11M8 16.500a2.300 2.300 0 1 1-4.600 0a2.300 2.300 0 0 1 4.600 0ZM17 14.500a2.300 2.300 0 1 1-4.600 0a2.300 2.300 0 0 1 4.600 0Z"
    const val CAMERA = "M3 7.500h3.500L8 5h6l1.500 2.500H19v10H3ZM11 9.500a3 3 0 1 0 .010 0"
    const val FILE = "M6 3h6.500L17 7.500V19H6ZM12.500 3v4.500H17"
    const val CHECK = "M4.500 11.500 9 16l8.500-10"
    const val TICKS = "M1.500 6.500 5 10l6.500-8M8.500 9.500 9 10l6.500-8"
    const val TICK = "M1.500 6.500 5 10l6.500-8"
    const val LAPTOP = "M4.500 5h13v9.500h-13ZM2.500 17.500h17"
    const val LINK = "M9.500 12.500a3.500 3.500 0 0 0 5 0l3-3a3.540 3.540 0 0 0-5-5l-1 1M12.500 9.500a3.500 3.500 0 0 0-5 0l-3 3a3.540 3.540 0 0 0 5 5l1-1"
    const val SPOT = "M11 13.500v.010M8.170 16.300a4 4 0 1 1 5.660 0M5.340 19.100a8 8 0 1 1 11.320 0"
    const val BLUE = "M6 7l10 8-5 4V3l5 4-10 8"
    const val TURN = "M4 13V6.500A1.500 1.500 0 0 1 5.500 5H12M9.500 2.500 12 5 9.500 7.500M8 11h9.500a1 1 0 0 1 1 1v5.500a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1V12a1 1 0 0 1 1-1Z"
    const val AGAIN = "M11 4.200a7.200 7.200 0 1 1-6.900 5.200M11 1.500 8 4.200 11 7"
    const val AHEAD = "M11 4.200a7.200 7.200 0 1 0 6.900 5.200M11 1.500 14 4.200 11 7"
}

enum class Kind { STRONG, SOLID, OUTLINE, PLAIN }

@Composable
fun Btn(text: String, m: Modifier = Modifier, kind: Kind = Kind.SOLID, icon: String? = null, height: Dp = 48.dp, on: Boolean = true, act: () -> Unit) {
    val shape = RoundedCornerShape(if (kind == Kind.OUTLINE) height / 2 else 16.dp)
    val ink = when { !on -> Ink.dim; kind == Kind.STRONG -> Ink.ink; else -> Ink.text }
    Row(
        m.heightIn(min = height)
            .then(when (kind) {
                Kind.STRONG -> Modifier.background(if (on) Ink.accent else Ink.button, shape)
                Kind.SOLID -> Modifier.background(Ink.button, shape)
                Kind.OUTLINE -> Modifier.border(1.dp, Ink.line, shape)
                Kind.PLAIN -> Modifier
            })
            .press(null, shape, on, act = act).padding(horizontal = 18.dp),
        Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, color = ink, size = 20.dp)
        T(text, size = 15f, weight = 600, color = ink, lines = 1)
    }
}

@Composable
fun Round(icon: String, label: String, m: Modifier = Modifier, size: Dp = 48.dp, back: Color = Ink.button, ink: Color = Ink.text, solid: Boolean = false, act: () -> Unit) =
    Box(m.size(size).background(back, CircleShape).press(label, CircleShape, act = act).semantics { contentDescription = label }, Alignment.Center) { Icon(icon, color = ink, solid = solid) }

/** A hundred dots are a hundred percent. */
@Composable
fun Dots(value: Float, m: Modifier = Modifier, columns: Int = 50, warm: Boolean = false, off: Boolean = false, tween: Boolean = true, most: Int = 100) {
    val v by animateFloatAsState(value.coerceIn(0f, most.toFloat()), if (tween) spring(stiffness = 120f) else spring(stiffness = 4000f), label = "dots")
    val rows = most / columns
    Canvas(m.fillMaxWidth().aspectRatio(columns / rows.toFloat()).semantics { progressBarRangeInfo = ProgressBarRangeInfo(value, 0f..most.toFloat()) }) {
        val cell = size.width / columns
        for (x in 0 until columns) {
            // Louder than the laptop was built for shows in another colour.
            val on = if (off) Color(0xFF4A5078) else if (x * rows >= 100) lerp(Color(0xFFFFB87A), Color(0xFFFF7A6B), (x * rows - 100) / 50f) else Ink.shade(x / (100f / rows - 1f), warm)
            for (y in 0 until rows) {
                // The dot in progress shows how far it is.
                val part = (v - (x * rows + y)).coerceIn(0f, 1f)
                drawCircle(lerp(Ink.unlit, on, part), cell * 0.36f, Offset((x + 0.5f) * cell, (y + 0.5f) * cell))
            }
        }
    }
}

private val SHAPES = mapOf(
    '0' to "01110100011000110001100011000101110", '1' to "00100011000010000100001000010001110", '2' to "01110100010000100010001000100011111",
    '3' to "11110000010000101110000010000111110", '4' to "00010001100101010010111110001000010", '5' to "11111100001111000001000011000101110",
    '6' to "01110100001000011110100011000101110", '7' to "11111000010001000100010000100001000", '8' to "01110100011000101110100011000101110",
    '9' to "01110100011000101111000010000101110", ':' to "0010100",
)

/** Calls [dot] for each dot of a number: its column and row. Returns how many columns it takes. */
fun digits(text: String, dot: (Int, Int) -> Unit): Int {
    var left = 0
    for (ch in text) {
        val s = SHAPES[ch] ?: continue
        val w = s.length / 7
        for (i in s.indices) if (s[i] == '1') dot(left + i % w, i / w)
        left += w + 1
    }
    return (left - 1).coerceAtLeast(0)
}

@Composable
fun Digits(text: String, cell: Dp, m: Modifier = Modifier, color: Color = Ink.text) {
    // From one number to the next each dot goes out or lights up by itself.
    val pair = remember { arrayOf(text, text) }
    if (pair[1] != text) { pair[0] = pair[1]; pair[1] = text }
    val x = remember { androidx.compose.animation.core.Animatable(1f) }
    androidx.compose.runtime.LaunchedEffect(text) { if (pair[0] != text) { x.snapTo(0f); x.animateTo(1f, tween(420)) } }
    val wide = remember(text) { digits(text) { _, _ -> } }
    val was = remember(text) { HashSet<Int>().also { s -> digits(pair[0]) { cx, cy -> s += cx * 8 + cy } } }
    val now = remember(text) { HashSet<Int>().also { s -> digits(text) { cx, cy -> s += cx * 8 + cy } } }
    Canvas(m.size(cell * wide, cell * 7).semantics { contentDescription = text }) {
        val c = cell.toPx()
        for (d in now + was) {
            val k = ((x.value * 1.6f - (d % 8) * 0.085f).coerceIn(0f, 1f))
            val on = if (d in now && d in was) 1f else if (d in now) k else 1f - k
            if (on > 0.02f) drawCircle(color, c * 0.44f * on, Offset((d / 8 + 0.5f) * c, (d % 8 + 0.5f) * c))
        }
    }
}

@Composable
fun Percent(value: Float, cell: Dp, m: Modifier = Modifier, color: Color = Ink.text) = Row(m, Arrangement.spacedBy(5.dp), Alignment.Bottom) {
    Digits(value.roundToInt().toString(), cell, color = color)
    BasicText("%", style = style(if (cell > 6.dp) 24f else 14f, 600, Ink.soft).copy(lineHeight = (if (cell > 6.dp) 24 else 14).sp))
}

/** What a slider shows: the finger's place while it is held, the laptop's otherwise. */
class Slide(val value: Float, val held: Boolean, val touch: Modifier)

/** Whether the laptop has taken over what the finger chose. It never goes below 5 with the screen's light. */
fun agrees(held: Float, value: Int, close: Int = 1) = kotlin.math.abs(held.roundToInt() - value) <= close || held < 5 && value <= 5

/** Drag across it, or tap where it should be. [set] hears each new number once, and at the end the last one again with true. */
@Composable
fun slide(name: String, value: Int?, most: Int = 100, close: Int = 1, set: (Int, Boolean) -> Unit): Slide {
    var held by remember { mutableFloatStateOf(-1f) }
    var down by remember { androidx.compose.runtime.mutableStateOf(false) }
    val shown = if (held >= 0) held else (value ?: 0).toFloat()
    val touch = LocalHapticFeedback.current
    val send by rememberUpdatedState(set)
    val end by rememberUpdatedState(most)
    // After letting go the finger's value stays until the laptop says the same. What it says before that is still the old
    // level, or one the finger only passed. If it never does, its own word counts in the end.
    androidx.compose.runtime.LaunchedEffect(held, down, value) { if (held >= 0 && !down && value != null && agrees(held, value, close)) held = -1f }
    androidx.compose.runtime.LaunchedEffect(held, down) { if (held >= 0 && !down) { delay(8000); held = -1f } }
    return Slide(shown, held >= 0, Modifier.semantics(true) {
        contentDescription = name; role = Role.Button
        progressBarRangeInfo = ProgressBarRangeInfo(shown, 0f..most.toFloat())
        setProgress { send(it.roundToInt(), false); send(it.roundToInt(), true); true }
    }.pointerInput(Unit) {
        awaitEachGesture {
            val d = awaitFirstDown()
            var said = -1
            fun at(x: Float) {
                val v = (x / size.width).coerceIn(0f, 1f) * end
                if ((v * 20 / end).toInt() != (held * 20 / end).toInt()) touch.performHapticFeedback(HapticFeedbackType.SegmentTick)
                down = true
                held = v
                // A finger reports its place a hundred times a second, mostly the same number.
                val n = v.roundToInt()
                if (n != said) { said = n; send(n, false) }
            }
            val start = awaitHorizontalTouchSlopOrCancellation(d.id) { c, _ -> c.consume(); at(c.position.x) }
            if (start != null) horizontalDrag(start.id) { it.consume(); at(it.position.x) }
            else if (currentEvent.changes.none { it.pressed || it.isConsumed }) at(d.position.x)
            if (said >= 0) send(said, true)
            down = false
        }
    })
}

@Composable
fun DotSlider(name: String, icon: String?, value: Int?, sub: String = "", warm: Boolean = false, off: Boolean = false, most: Int = 100, set: (Int, Boolean) -> Unit) {
    val s = slide(name, value, most, set = set)
    androidx.compose.foundation.layout.Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Row(Modifier.fillMaxWidth().height(30.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            if (icon != null) Icon(icon)
            T(name, weight = 600, lines = 1)
            T(sub, Modifier.weight(1f), size = 13f, color = Ink.dim, lines = 1)
            if (value != null || s.held) Percent(s.value, 3.9.dp, color = if (off) Ink.dim else Ink.text)
        }
        Box(Modifier.fillMaxWidth().then(s.touch)) { Dots(s.value, columns = if (most > 100) 30 else 25, warm = warm, off = off, tween = !s.held, most = most) }
    }
}

/** The same in one line, for one program among several. A tap on its name silences it. */
@Composable
fun SmallSlider(name: String, value: Int, off: Boolean, mute: () -> Unit, set: (Int, Boolean) -> Unit) {
    val s = slide("Volume of $name", value, set = set)
    Row(Modifier.fillMaxWidth().height(48.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Box(Modifier.width(104.dp).fillMaxHeight().press(if (off) "Let $name be heard" else "Mute $name", act = mute), Alignment.CenterStart) {
            T(name, size = 15f, weight = 600, color = if (off) Ink.dim else Ink.soft, lines = 1)
        }
        Box(Modifier.weight(1f).fillMaxHeight().then(s.touch), Alignment.Center) { Dots(s.value, off = off, tween = !s.held) }
        T(if (off && !s.held) "off" else s.value.roundToInt().toString(), Modifier.width(30.dp), size = 14f, weight = 600, color = Ink.dim, lines = 1, align = TextAlign.End)
    }
}

/** Seconds as 3:05 or 1:02:03. */
fun span(s: Long) = if (s < 3600) "%d:%02d".format(s / 60, s % 60) else "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60)

/** How far a song or a film is. Drag it to be somewhere else. */
@Composable
fun Place(p: Player, jump: (Int) -> Unit) {
    val now by produceState(System.currentTimeMillis() / 1000, p) { while (p.playing) { value = System.currentTimeMillis() / 1000; delay(1000 - System.currentTimeMillis() % 1000) } }
    val s = slide("Place in it", p.place(now).toInt(), p.long.toInt().coerceAtLeast(1), 4) { n, last -> if (last) jump(n) }
    Row(Modifier.fillMaxWidth().height(40.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        T(span(s.value.toLong()), size = 13f, weight = 500, color = Ink.dim, lines = 1)
        Canvas(Modifier.weight(1f).fillMaxHeight().then(s.touch)) {
            val n = 48
            val cell = size.width / n
            val at = s.value / p.long.coerceAtLeast(1) * n
            for (i in 0 until n) drawCircle(lerp(Ink.unlit, Ink.shade(i / (n - 1f), false), (at - i).coerceIn(0f, 1f)), cell * 0.3f, Offset((i + 0.5f) * cell, size.height / 2))
            drawCircle(Ink.text, cell * 0.75f, Offset((at * cell).coerceIn(cell * 0.75f, size.width - cell * 0.75f), size.height / 2))
        }
        T(span(p.long), size = 13f, weight = 500, color = Ink.dim, lines = 1)
    }
}

@Composable
fun Switch(on: Boolean, label: String, set: (Boolean) -> Unit) {
    val x by animateFloatAsState(if (on) 1f else 0f, label = "switch")
    Canvas(Modifier.size(56.dp, 32.dp).press(label, CircleShape) { set(!on) }.semantics { contentDescription = "$label, ${if (on) "on" else "off"}" }) {
        drawRoundRect(lerp(Ink.line, Ink.accent, x), cornerRadius = androidx.compose.ui.geometry.CornerRadius(size.height / 2))
        drawCircle(lerp(Ink.text, Ink.ink, x), 12.dp.toPx(), Offset(16.dp.toPx() + x * 24.dp.toPx(), size.height / 2))
    }
}

/**
 * The wallpaper's landscape. The app holds the colour of every dot at eight times of the day and draws the dots itself,
 * so it is sharp on every screen and always shows the light of right now.
 */
object Scene {
    private val HOURS = floatArrayOf(1f, 5.4f, 6.4f, 8f, 13f, 17.2f, 18.4f, 19.6f)

    fun hour(): Float = Calendar.getInstance().let { it.get(Calendar.HOUR_OF_DAY) + it.get(Calendar.MINUTE) / 60f }

    /** The time as dots, which stand in the sky but behind the mountain. For the wide landscape only. */
    private fun clock(c: Context, text: String, cols: Int, rows: Int): FloatArray {
        val b = Bitmap.createBitmap(cols, rows, Bitmap.Config.ARGB_8888)
        val p = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = -1; textAlign = Paint.Align.CENTER; textSize = 21.5f
            typeface = c.resources.getFont(R.font.ui); fontVariationSettings = "'wght' 500"
        }
        android.graphics.Canvas(b).drawText(text, 78.5f, 24.8f, p)
        val sky = BitmapFactory.decodeResource(c.resources, R.drawable.scene_mask, BitmapFactory.Options().apply { inScaled = false })
        return FloatArray(cols * rows) { i -> if (sky.getPixel(i % cols, i / cols) and 255 > 128) (b.getPixel(i % cols, i / cols) ushr 24) / 255f else 0f }
    }

    /** [clear] leaves the space between the dots see-through. [light] below 1 dims everything. */
    fun draw(c: Context, which: Int, width: Int, height: Int, hour: Float, clear: Boolean, light: Float = 1f, time: String? = null): Bitmap {
        val all = BitmapFactory.decodeResource(c.resources, which, BitmapFactory.Options().apply { inScaled = false })
        val cols = all.width
        val rows = all.height / HOURS.size
        val h = if (hour < HOURS[0]) hour + 24 else hour
        val i = HOURS.indexOfLast { it <= h }.coerceAtLeast(0)
        val j = (i + 1) % HOURS.size
        val next = if (j == 0) HOURS[0] + 24 else HOURS[j]
        val part = (h - HOURS[i]) / (next - HOURS[i])
        val a = IntArray(cols * rows).also { all.getPixels(it, 0, cols, 0, i * rows, cols, rows) }
        val b = IntArray(cols * rows).also { all.getPixels(it, 0, cols, 0, j * rows, cols, rows) }
        all.recycle()
        val clock = time?.let { clock(c, it, cols, rows) }
        val out = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val g = android.graphics.Canvas(out)
        if (!clear) g.drawColor(0xFF010103.toInt())
        val cell = maxOf(width / cols.toFloat(), height / rows.toFloat())
        val dx = (width - cols * cell) / 2
        val dy = (height - rows * cell) / 2
        val p = Paint(Paint.ANTI_ALIAS_FLAG)
        for (y in 0 until rows) {
            val cy = dy + (y + 0.5f) * cell
            if (cy < -cell || cy > height + cell) continue
            for (x in 0 until cols) {
                val k = y * cols + x
                fun mix(s: Int) = (((a[k] shr s) and 255) * (1 - part) + ((b[k] shr s) and 255) * part) / 255f * light
                val on = clock?.get(k) ?: 0f
                val r = mix(16) * (1 - on) + on * light; val e = mix(8) * (1 - on) + 0.93f * on * light; val u = mix(0) * (1 - on) + on * light
                val l = maxOf(r, e, u)
                if (l < 0.012f) continue
                // Brighter dots are bigger, in steps, with a fine pattern in between, like a printed picture.
                val ax = x % 2; val ay = y % 2; val bx = x / 2 % 2; val by = y / 2 % 2
                val bay = (4 * (2 * kotlin.math.abs(ax - ay) + ay) + 2 * kotlin.math.abs(bx - by) + by) / 16f
                val q = (floor(l * 6 + bay * 0.9f + 0.05f) / 6).coerceIn(0f, 1f)
                val f = (0.46f + 0.54f * q) / l * 255
                p.color = android.graphics.Color.rgb((r * f).toInt().coerceAtMost(255), (e * f).toInt().coerceAtMost(255), (u * f).toInt().coerceAtMost(255))
                g.drawCircle(dx + (x + 0.5f) * cell, cy, cell * (0.11f + 0.39f * sqrt(q)), p)
            }
        }
        return out
    }
}

@Composable
fun Landscape(which: Int, m: Modifier = Modifier, hour: Float? = null, clear: Boolean = false) = BoxWithConstraints(m) {
    val c = LocalContext.current
    val (w, h) = with(LocalDensity.current) { maxWidth.roundToPx() to maxHeight.roundToPx() }
    val pic by produceState<Bitmap?>(null, w, h, hour) {
        while (w > 0 && h > 0) {
            value = withContext(Dispatchers.Default) { Scene.draw(c, which, w, h, hour ?: Scene.hour(), clear) }
            if (hour != null) return@produceState
            delay(10 * 60_000)
        }
    }
    // It lies deeper than the glass: tilting the phone looks around it a little.
    val lean by tilt()
    val deep = Modifier.graphicsLayer { scaleX = 1.07f; scaleY = 1.07f; translationX = lean.x * 11.dp.toPx(); translationY = -lean.y * 9.dp.toPx() }
    if (hour == null) Wall.pic?.let { p ->
        Image(p, null, Modifier.fillMaxSize().then(deep), contentScale = ContentScale.Crop)
        return@BoxWithConstraints
    }
    // It takes a moment to draw, so it dawns instead of jumping in.
    val light by animateFloatAsState(if (pic == null) 0f else 1f, tween(600), label = "dawn")
    pic?.let { Image(it.asImageBitmap(), null, Modifier.size(maxWidth, maxHeight).then(if (hour == null) deep else Modifier).graphicsLayer { alpha = light }, contentScale = ContentScale.Crop) }
}

/** The picture on the laptop's desktop. The app wears it, and takes its colour from it. */
object Wall {
    var pic by mutableStateOf<androidx.compose.ui.graphics.ImageBitmap?>(null)
        private set
    private fun file(c: Context) = java.io.File(c.filesDir, "wall.jpg")

    /** What was there last. */
    fun load(c: Context) = wear(runCatching { BitmapFactory.decodeFile(file(c).path) }.getOrNull())

    fun wear(b: Bitmap?) {
        val (a, u) = b?.let(::colours) ?: (VIOLET to Color(0xFF2D2956))
        Ink.accent = a; Ink.bubble = u; pic = b?.asImageBitmap()
    }

    /** The laptop has another one now, or one that is drawn by a program: then the app draws its own landscape. */
    fun take(c: Context, name: String, size: Long) {
        val s = Store.get(c)
        if ((s["wall"] ?: "") == name) return
        Laptop.pool.execute {
            runCatching {
                if (name.isEmpty()) file(c).delete() else Laptop.get(c).picture(name, size)?.copyTo(file(c), true) ?: return@execute
                s["wall"] = name
                load(c)
            }
        }
    }

    /** The strongest colour in it, as light as the violet is, so that everything on it stays readable. And a dark one. */
    fun colours(b: Bitmap): Pair<Color, Color>? {
        val small = Bitmap.createScaledBitmap(b, 48, 48, true)
        val px = IntArray(48 * 48).also { small.getPixels(it, 0, 48, 0, 0, 48, 48) }
        val hsv = FloatArray(3)
        val weight = FloatArray(24)
        for (p in px) {
            android.graphics.Color.colorToHSV(p, hsv)
            weight[(hsv[0] / 15).toInt() % 24] += hsv[1] * hsv[1] * hsv[2]
        }
        // Neighbours count too: a sky has more than one blue.
        val sum = FloatArray(24) { weight[it] + 0.6f * (weight[(it + 1) % 24] + weight[(it + 23) % 24]) }
        val i = sum.indices.maxBy { sum[it] }
        // A grey picture has no colour of its own.
        if (sum[i] < 48 * 48 * 0.02f) return null
        val hue = i * 15f + 7.5f
        // The eye sees yellow and green as brighter than blue.
        return Color.hsl(hue, 0.78f, if (hue in 45f..190f) 0.74f else 0.81f) to Color.hsl(hue, 0.32f, 0.25f)
    }
}

/** A few of the landscape's stars that come and go. */
@Composable
fun Stars(m: Modifier) {
    // The falling one is quick, so it needs all pictures.
    val falls = remember { booleanArrayOf(false) }
    val t by ticks { if (falls[0]) 60 else 12 }
    val all = remember { val r = java.util.Random(7); List(16) { floatArrayOf(r.nextFloat(), r.nextFloat() * 0.62f, r.nextFloat(), 1f + r.nextInt(3)) } }
    androidx.compose.foundation.Canvas(m) {
        for ((px, py, off, n) in all) {
            // Whole numbers of blinks per round, so that nothing jumps when it starts again.
            val w = kotlin.math.sin((t % 14f / 14f * n + off) * 2 * Math.PI).toFloat().coerceAtLeast(0f)
            drawCircle(Color.White.copy(alpha = 0.75f * w * w), (0.8f + 0.9f * off).dp.toPx(), Offset(px * size.width, py * size.height))
        }
        // One falls now and then.
        val f = (t % 14f / 14f - 0.62f) / 0.045f
        falls[0] = f in -0.2f..1f
        if (f in 0f..1f) {
            val a = Offset(size.width * (0.45f + 0.4f * f), size.height * (0.06f + 0.34f * f))
            drawLine(Brush.linearGradient(listOf(Color.Transparent, Color.White.copy(alpha = 0.8f * (1 - f))), a - Offset(46.dp.toPx(), 26.dp.toPx()), a), a - Offset(46.dp.toPx(), 26.dp.toPx()), a, 1.6.dp.toPx(), cap = androidx.compose.ui.graphics.StrokeCap.Round)
        }
    }
}
