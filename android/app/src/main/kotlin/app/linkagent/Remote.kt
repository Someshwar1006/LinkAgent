package app.linkagent

import android.annotation.SuppressLint
import android.graphics.SurfaceTexture
import android.media.MediaCodec
import android.media.MediaFormat
import android.os.ParcelFileDescriptor
import android.util.Log
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.Surface
import android.view.TextureView
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventTimeoutCancellationException
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.delay
import org.json.JSONObject
import java.io.DataInputStream
import java.util.concurrent.Executors
import kotlin.math.hypot

/** The laptop's screen as a live picture, and this phone as its mouse and keyboard. Without [picture] only the latter. */
class Remote(private val laptop: Laptop?, val picture: Boolean) {
    /** What is wrong, or null. */
    var bad by mutableStateOf<String?>(null); private set
    /** The laptop asks its user first. */
    var asking by mutableStateOf(false); private set
    var ready by mutableStateOf(false); private set
    /** Whether a picture has come. */
    var seen by mutableStateOf(false); private set
    var screens by mutableStateOf<List<String>>(emptyList()); private set
    var shown by mutableStateOf(""); private set
    var size by mutableStateOf(IntSize(16, 9)); private set

    private val hands = Executors.newSingleThreadExecutor()
    @Volatile private var link: ParcelFileDescriptor? = null
    @Volatile private var over = false
    private var codec: MediaCodec? = null
    private var surface: Surface? = null
    private val door = Any()

    fun open(screen: String = "") = Thread({
        val lap = laptop ?: return@Thread
        val why = runCatching { lap.view(screen, picture) { link = it; Thread({ listen(it) }, "live").start() } }.getOrElse { it.message }
        if (!over) { bad = why ?: "The laptop ended it."; ready = false }
    }, "view").start()

    private fun listen(p: ParcelFileDescriptor) = runCatching {
        val s = DataInputStream(ParcelFileDescriptor.AutoCloseInputStream(p.dup()).buffered(1 shl 18))
        while (true) {
            val kind = s.read()
            if (kind < 0) break
            val b = ByteArray(s.readInt()).also(s::readFully)
            if (kind == 0) show(b) else JSONObject(String(b)).let { if (it.optString("t") == "live") told(it) }
        }
    }.onFailure { Log.i("LinkAgent", "live: $it") }

    private fun told(o: JSONObject) {
        asking = o.optBoolean("asking")
        if (asking) return
        screens = o.getJSONArray("screens").let { a -> List(a.length()) { a.getString(it) } }
        shown = o.getString("shown")
        val s = IntSize(o.getInt("w").coerceAtLeast(1), o.getInt("h").coerceAtLeast(1))
        // A picture of another size needs a decoder of its own.
        synchronized(door) { if (s != size || !ready) { size = s; stop() } }
        ready = true
    }

    /** One picture. The first one that can be shown begins with what the decoder has to know. */
    private fun show(b: ByteArray) = synchronized(door) {
        val c = codec ?: surface?.let { start(it) } ?: return@synchronized
        try {
            val i = c.dequeueInputBuffer(30_000)
            if (i >= 0) {
                c.getInputBuffer(i)!!.apply { clear(); put(b) }
                c.queueInputBuffer(i, 0, b.size, System.nanoTime() / 1000, 0)
            }
            // Only the newest of what is finished.
            val info = MediaCodec.BufferInfo()
            var last = -1
            while (true) {
                val o = c.dequeueOutputBuffer(info, if (last < 0) 4000 else 0)
                if (o == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) continue
                if (o < 0) break
                if (last >= 0) c.releaseOutputBuffer(last, false)
                last = o
            }
            if (last >= 0) { c.releaseOutputBuffer(last, true); if (!seen) seen = true }
        } catch (e: IllegalStateException) {
            Log.w("LinkAgent", "live: $e")
            stop()
        }
    }

    private fun start(s: Surface) = runCatching {
        val f = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, size.width, size.height)
        f.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, 4_000_000)
        f.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        f.setInteger(MediaFormat.KEY_PRIORITY, 0)
        MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC).also { it.configure(f, s, null, 0); it.start(); codec = it }
    }.onFailure { Log.w("LinkAgent", "live: $it"); bad = "This phone could not show the picture." }.getOrNull()

    private fun stop() { codec?.let { runCatching { it.stop() }; it.release() }; codec = null }

    fun on(s: Surface?) = synchronized(door) { stop(); surface?.release(); surface = s }

    fun close() {
        over = true
        send(JSONObject().put("t", "end"))
        hands.execute { runCatching { link?.close() } }
        hands.shutdown()
        synchronized(door) { stop() }
    }

    private var moving: JSONObject? = null

    private fun send(o: JSONObject, every: Boolean = false) {
        val move = !every && o.getString("t") in setOf("to", "by", "scroll")
        synchronized(hands) {
            // While one waits to be sent, the next one makes it longer instead of standing in line.
            val m = moving
            if (move && m != null && m.getString("t") == o.getString("t")) {
                val sum = o.getString("t") != "to"
                for (k in listOf("x", "y")) m.put(k, if (sum) m.getDouble(k) + o.getDouble(k) else o.getDouble(k))
                return
            }
            moving = if (move) o else null
            if (hands.isShutdown) return
            hands.execute {
                val line = synchronized(hands) { if (moving === o) moving = null; o.toString() + "\n" }
                runCatching { link?.let { java.io.FileOutputStream(it.fileDescriptor).write(line.toByteArray()) } }
            }
        }
    }

    fun to(x: Float, y: Float) = send(JSONObject().put("t", "to").put("x", x.toDouble()).put("y", y.toDouble()))
    /** The same for a line that is drawn, of which no point may be left out. */
    fun draw(x: Float, y: Float) = send(JSONObject().put("t", "to").put("x", x.toDouble()).put("y", y.toDouble()), true)
    fun by(x: Float, y: Float) = send(JSONObject().put("t", "by").put("x", x.toDouble()).put("y", y.toDouble()))
    fun scroll(x: Float, y: Float) = send(JSONObject().put("t", "scroll").put("x", x.toDouble()).put("y", y.toDouble()))
    fun button(n: Int, down: Boolean) = send(JSONObject().put("t", "button").put("n", n).put("down", down))
    fun click(n: Int = 1) { button(n, true); button(n, false) }
    fun text(s: String) = send(JSONObject().put("t", "text").put("s", s))
    fun key(name: String) = send(JSONObject().put("t", "key").put("name", name))
    fun screen(name: String) = send(JSONObject().put("t", "screen").put("name", name))

    /** Only for pictures of the screens on the computer. */
    fun pretend(l: List<String>, w: Int, h: Int) = apply { screens = l; shown = l.firstOrNull() ?: ""; size = IntSize(w, h); ready = true }
}

private const val LONG = 380L

/** What is typed goes to the laptop letter by letter. In the field stays one space, so that a deleted letter shows, too. */
@Composable
private fun Keys(r: Remote, m: Modifier = Modifier, close: () -> Unit) {
    val focus = remember { FocusRequester() }
    var v by remember { mutableStateOf(TextFieldValue(" ", TextRange(1))) }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    Column(m.fillMaxWidth().background(Color(0xF2121527)).imePadding().padding(vertical = 8.dp), Arrangement.spacedBy(8.dp)) {
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), Arrangement.spacedBy(8.dp)) {
            for ((label, key) in listOf("Esc" to "escape", "Tab" to "tab", "←" to "left", "↑" to "up", "↓" to "down", "→" to "right", "Copy" to "ctrl+c", "Paste" to "ctrl+v", "Undo" to "ctrl+z", "Save" to "ctrl+s", "Switch app" to "alt+tab", "Close tab" to "ctrl+w", "Meta" to "super", "Del" to "delete"))
                Btn(label, kind = Kind.OUTLINE, height = 40.dp) { r.key(key) }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp).background(Ink.field, RoundedCornerShape(24.dp)).padding(start = 18.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) {
                BasicTextField(
                    v, { n ->
                        val (old, new) = v.text to n.text
                        val same = old.commonPrefixWith(new).length
                        repeat(old.length - same) { r.key("backspace") }
                        if (new.length > same) r.text(new.substring(same))
                        // Between words the field starts again.
                        v = if (new.isEmpty() || (new.endsWith(" ") && n.composition == null)) TextFieldValue(" ", TextRange(1)) else n
                    },
                    Modifier.fillMaxWidth().padding(vertical = 13.dp).focusRequester(focus), textStyle = style(), cursorBrush = SolidColor(Ink.accent), maxLines = 1,
                    // Without suggestions, because those replace words that the laptop already has.
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(onSend = { r.key("enter"); v = TextFieldValue(" ", TextRange(1)) }),
                )
                if (v.text.isBlank()) T("Type on the laptop", Modifier.align(Alignment.CenterStart).padding(start = 8.dp), color = Ink.dim, lines = 1)
            }
            Round(Draw.CLOSE, "Close the keyboard", back = Color.Transparent, ink = Ink.soft, act = close)
        }
    }
}

/** The finger as a finger: a tap clicks, moving scrolls, holding drags, and holding still is the right button. Two fingers zoom. */
private fun Modifier.finger(r: Remote, view: android.view.View, place: (Offset) -> Offset?, tap: () -> Unit, change: (Offset, Offset, Float) -> Unit) = pointerInput(r) {
    awaitEachGesture {
        val first = awaitFirstDown()
        val at = place(first.position)
        var far = false; var two = false; var held = false; var up = false
        try {
            withTimeout(LONG) {
                while (true) {
                    val e = awaitPointerEvent()
                    if (e.changes.size > 1) { two = true; break }
                    val c = e.changes[0]
                    if (!c.pressed) { up = true; break }
                    if ((c.position - first.position).getDistance() > viewConfiguration.touchSlop) { far = true; break }
                }
            }
        } catch (_: PointerEventTimeoutCancellationException) { held = true }
        when {
            up -> if (at != null) { r.to(at.x, at.y); r.click() } else tap()
            held && at != null -> {
                view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                r.to(at.x, at.y)
                var pressed = false
                while (true) {
                    val e = awaitPointerEvent()
                    val c = e.changes[0]
                    if (!c.pressed) break
                    if (!pressed && (c.position - first.position).getDistance() > viewConfiguration.touchSlop) { pressed = true; r.button(1, true) }
                    if (pressed) place(c.position)?.let { r.to(it.x, it.y) }
                    c.consume()
                }
                if (pressed) r.button(1, false) else r.click(3)
            }
            far && at != null && !two -> {
                r.to(at.x, at.y)
                while (true) {
                    val e = awaitPointerEvent()
                    if (e.changes.size > 1) { two = true; break }
                    val c = e.changes[0]
                    if (!c.pressed) break
                    val d = c.positionChange() / density
                    r.scroll(-d.x * 1.4f, -d.y * 1.4f)
                    c.consume()
                }
            }
        }
        if (two) while (true) {
            val e = awaitPointerEvent()
            if (e.changes.none { it.pressed }) break
            val c = e.calculateCentroid()
            if (c != Offset.Unspecified) change(c, e.calculatePan(), e.calculateZoom())
            e.changes.forEach { it.consume() }
        }
    }
}

/** A finger on a touchpad: it moves the pointer from where it is, a tap clicks, two fingers scroll or click the right button. */
private fun Modifier.pad(r: Remote, view: android.view.View) = pointerInput(r) {
    var last = 0L
    awaitEachGesture {
        val first = awaitFirstDown()
        val began = first.uptimeMillis
        // Down again right after a tap: what follows is dragging.
        val drag = began - last < 250
        var far = false; var most = 1; var pressed = false
        var end = began
        while (true) {
            val e = awaitPointerEvent()
            val on = e.changes.filter { it.pressed }
            end = e.changes[0].uptimeMillis
            if (on.isEmpty()) break
            most = maxOf(most, on.size)
            val pan = e.calculatePan()
            if (!far && (on[0].position - first.position).getDistance() > viewConfiguration.touchSlop) far = true
            if (far) {
                if (most > 1) r.scroll(-pan.x / density * 1.6f, -pan.y / density * 1.6f)
                else {
                    if (drag && !pressed) { pressed = true; r.button(1, true); view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK) }
                    // Slowly for small things, fast for the way across the screen.
                    val d = pan / density
                    val fast = (0.9f + hypot(d.x, d.y) * 0.22f).coerceAtMost(4.5f)
                    r.by(d.x * fast, d.y * fast)
                }
            }
            e.changes.forEach { it.consume() }
        }
        if (pressed) r.button(1, false)
        else if (!far && end - began < 300) { r.click(if (most == 2) 3 else if (most > 2) 2 else 1); if (most == 1) last = end }
    }
}

@Composable
private fun BoxScope.Waiting(r: Remote) {
    if (r.seen && r.bad == null) return
    Column(Modifier.align(Alignment.Center).padding(32.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
        if (r.bad == null) Working()
        T(r.bad ?: if (r.asking) "Your laptop asks on its screen whether this phone may control it. Allow it there once." else "Fetching your screen", color = if (r.bad == null) Ink.soft else Ink.bad, align = TextAlign.Center)
    }
}

/** The live screen. */
@Composable
fun LivePage(v: View, a: Acts) {
    val r = remember { a.remote(true) } ?: return
    val view = LocalView.current
    var bars by remember { mutableStateOf(true) }
    var keys by remember { mutableStateOf(false) }
    var zoom by remember { mutableFloatStateOf(1f) }
    var at by remember { mutableStateOf(Offset.Zero) }
    DisposableEffect(Unit) { a.wide(true); r.open(); onDispose { a.wide(false); r.close() } }
    LaunchedEffect(bars, r.seen, keys) { if (bars && r.seen) { delay(3500); bars = false } }
    LaunchedEffect(r.bad) { if (r.bad != null) bars = true }
    BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black)) {
        val room = androidx.compose.ui.geometry.Size(constraints.maxWidth.toFloat(), constraints.maxHeight.toFloat())
        val fit = minOf(room.width / r.size.width, room.height / r.size.height)
        val base = androidx.compose.ui.geometry.Size(r.size.width * fit, r.size.height * fit)
        fun corner(z: Float, p: Offset): Offset {
            fun one(room: Float, s: Float, p: Float) = if (s <= room) (room - s) / 2 else p.coerceIn(room - s, 0f)
            return Offset(one(room.width, base.width * z, p.x), one(room.height, base.height * z, p.y))
        }
        val p = corner(zoom, at)
        val d = androidx.compose.ui.platform.LocalDensity.current
        AndroidView(
            { c ->
                TextureView(c).apply {
                    surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                        override fun onSurfaceTextureAvailable(t: SurfaceTexture, w: Int, h: Int) = r.on(Surface(t))
                        override fun onSurfaceTextureSizeChanged(t: SurfaceTexture, w: Int, h: Int) {}
                        override fun onSurfaceTextureDestroyed(t: SurfaceTexture): Boolean { r.on(null); return true }
                        override fun onSurfaceTextureUpdated(t: SurfaceTexture) {}
                    }
                }
            },
            Modifier.size(with(d) { base.width.toDp() }, with(d) { base.height.toDp() }).graphicsLayer {
                transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0f, 0f); scaleX = zoom; scaleY = zoom; translationX = p.x; translationY = p.y
            },
        )
        Box(Modifier.fillMaxSize().semantics { contentDescription = "The laptop's screen. Touch it to use it." }.finger(r, view, { q ->
            val c = corner(zoom, at)
            Offset((q.x - c.x) / (base.width * zoom), (q.y - c.y) / (base.height * zoom)).takeIf { it.x in 0f..1f && it.y in 0f..1f }
        }, { bars = !bars }) { c, pan, by ->
            val old = corner(zoom, at)
            val z = (zoom * by).coerceIn(1f, 6f)
            at = corner(z, c - (c - old) * (z / zoom) + pan)
            zoom = z
        })
        if (!r.seen) Box(Modifier.fillMaxSize().background(Color.Black))
        Waiting(r)
        androidx.compose.animation.AnimatedVisibility(bars || !r.seen, Modifier.align(Alignment.TopCenter), androidx.compose.animation.fadeIn(), androidx.compose.animation.fadeOut()) {
            Row(Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.safeDrawing).padding(12.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                val glass = Color(0xD9191D33)
                Round(Draw.CLOSE, "Close", back = glass) { v.page = Page.MAIN }
                Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                    if (r.screens.size > 1) for (x in r.screens) Btn(x, kind = if (x == r.shown) Kind.STRONG else Kind.SOLID) { r.screen(x); zoom = 1f }
                    if (r.bad != null) { Btn("Try again", kind = Kind.STRONG) { v.page = Page.MAIN; v.page = Page.LIVE; v.tries++ }; Btn("Only pictures") { v.page = Page.SCREEN } }
                }
                Round(Draw.KEYS, "Keyboard", back = glass) { keys = !keys }
                Round(Draw.TURN, "Turn the picture", back = glass) { a.turn() }
            }
        }
        // A small handle, because a tap on the picture is a click there.
        if (!bars && r.seen && !keys) Round(Draw.MORE, "Show the buttons", Modifier.align(Alignment.TopEnd).windowInsetsPadding(WindowInsets.safeDrawing).padding(12.dp), size = 40.dp, back = Color(0x66191D33), ink = Ink.soft) { bars = true }
        if (keys) Keys(r, Modifier.align(Alignment.BottomCenter)) { keys = false }
    }
}

private enum class Pad(val label: String) { TOUCH("Touchpad"), SLIDES("Slides"), PEN("Pen") }

/** This phone as a touchpad with a keyboard, a remote for slides, and a drawing pad for the pen. */
@Composable
fun PadPage(v: View, a: Acts) {
    val r = remember { a.remote(false) } ?: return
    val view = LocalView.current
    var what by remember { mutableStateOf(Pad.TOUCH) }
    var keys by remember { mutableStateOf(false) }
    DisposableEffect(Unit) { r.open(); onDispose { v.slides = null; r.close() } }
    // The volume keys turn the pages, so nobody has to look at the phone.
    LaunchedEffect(what) { v.slides = if (what == Pad.SLIDES) { next -> r.key(if (next) "right" else "left") } else null; if (what != Pad.TOUCH) keys = false }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(8.dp, 8.dp, 12.dp, 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Round(Draw.BACK, "Back", back = Color.Transparent) { v.page = Page.MAIN }
            Row(Modifier.weight(1f).background(Ink.field, RoundedCornerShape(24.dp)).padding(4.dp)) {
                for (x in Pad.entries) Box(Modifier.weight(1f).height(40.dp).background(if (x == what) Ink.accent else Color.Transparent, RoundedCornerShape(20.dp)).press(x.label, RoundedCornerShape(20.dp)) { what = x }, Alignment.Center) {
                    T(x.label, size = 15f, weight = 600, color = if (x == what) Ink.ink else Ink.soft, lines = 1)
                }
            }
            if (what == Pad.TOUCH) Round(Draw.KEYS, "Keyboard") { keys = !keys }
        }
        val state = r.bad ?: if (r.asking) "Your laptop asks on its screen whether this phone may control it. Allow it there once." else if (!r.ready) "Connecting to the laptop" else null
        if (state != null) Row(Modifier.fillMaxWidth().padding(20.dp, 4.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            T(state, Modifier.weight(1f), size = 14f, color = if (r.bad != null) Ink.bad else Ink.soft)
            if (r.bad != null) Btn("Try again", height = 40.dp) { v.tries++ }
        }
        when (what) {
            Pad.TOUCH -> {
                Box(Modifier.weight(1f).fillMaxWidth().padding(16.dp, 8.dp).background(Ink.card, RoundedCornerShape(28.dp)).semantics { contentDescription = "Touchpad" }.pad(r, view), Alignment.Center) {
                    T("Tap to click\nTwo fingers to scroll, or tap for the right button\nTap and hold to drag", size = 14f, color = Ink.dim, align = TextAlign.Center)
                }
                if (keys) Keys(r) { keys = false }
                else Row(Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp, 0.dp, 16.dp, 16.dp), Arrangement.spacedBy(10.dp)) {
                    for ((n, label) in listOf(1 to "Left button", 3 to "Right button")) Box(
                        Modifier.weight(if (n == 1) 1.6f else 1f).height(72.dp).background(Ink.button, RoundedCornerShape(20.dp)).semantics { contentDescription = label }.pointerInput(r) {
                            awaitEachGesture {
                                awaitFirstDown().consume(); r.button(n, true); view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                                do { val e = awaitPointerEvent() } while (e.changes.any { it.pressed })
                                r.button(n, false)
                            }
                        },
                    )
                }
            }
            Pad.SLIDES -> Column(Modifier.weight(1f).navigationBarsPadding().padding(16.dp, 8.dp, 16.dp, 16.dp), Arrangement.spacedBy(12.dp)) {
                @Composable fun Modifier.big(label: String, c: Color, act: () -> Unit) = fillMaxWidth().background(c, RoundedCornerShape(28.dp)).press(label, RoundedCornerShape(28.dp), act = act)
                Box(Modifier.weight(2.2f).big("Next slide", Ink.accent) { r.key("right"); view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY) }, Alignment.Center) { T("Next", size = 34f, weight = 650, color = Ink.ink) }
                Box(Modifier.weight(1f).big("Previous slide", Ink.button) { r.key("left"); view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY) }, Alignment.Center) { T("Back", size = 22f, weight = 600) }
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                    Btn("Start", Modifier.weight(1f)) { r.key("f5") }; Btn("Black screen", Modifier.weight(1.4f)) { r.key("b") }; Btn("End", Modifier.weight(1f)) { r.key("escape") }
                }
                T("The volume buttons turn the pages, too.", Modifier.fillMaxWidth(), size = 14f, color = Ink.dim, align = TextAlign.Center)
            }
            Pad.PEN -> Column(Modifier.weight(1f).navigationBarsPadding().padding(16.dp, 8.dp, 16.dp, 16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
                if (r.screens.size > 1) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { for (x in r.screens) Btn(x, kind = if (x == r.shown) Kind.STRONG else Kind.OUTLINE, height = 40.dp) { r.screen(x) } }
                Box(Modifier.weight(1f), Alignment.Center) {
                    Box(Modifier.aspectRatio(r.size.width / r.size.height.toFloat()).background(Ink.card, RoundedCornerShape(16.dp)), Alignment.Center) {
                        T("Draw here. It goes to the same place on the laptop's screen.", Modifier.padding(24.dp), size = 14f, color = Ink.dim, align = TextAlign.Center)
                        AndroidView({ c -> PenView(c, r) }, Modifier.fillMaxSize().semantics { contentDescription = "Drawing pad" })
                    }
                }
                T("Hold the S Pen above the pad to move the pointer, touch the pad to draw, and press the button on the pen to erase or for the right button.", size = 14f, color = Ink.dim, align = TextAlign.Center)
            }
        }
    }
}

/** The pen, or a finger as long as no pen was seen. After that a resting hand does nothing. */
@SuppressLint("ViewConstructor", "ClickableViewAccessibility")
private class PenView(c: android.content.Context, private val r: Remote) : android.view.View(c) {
    private var known = false
    private var right = false

    private fun pen(e: MotionEvent): Int? {
        val i = (0 until e.pointerCount).firstOrNull { e.getToolType(it) == MotionEvent.TOOL_TYPE_STYLUS || e.getToolType(it) == MotionEvent.TOOL_TYPE_ERASER }
        if (i != null) known = true
        return i ?: if (known) null else 0
    }

    private fun follow(e: MotionEvent, n: Int) {
        // Everything in between, or fast lines would have corners.
        for (h in 0 until e.historySize) r.draw((e.getHistoricalX(n, h) / width).coerceIn(0f, 1f), (e.getHistoricalY(n, h) / height).coerceIn(0f, 1f))
        r.draw((e.getX(n) / width).coerceIn(0f, 1f), (e.getY(n) / height).coerceIn(0f, 1f))
    }

    override fun onHoverEvent(e: MotionEvent): Boolean {
        val n = pen(e) ?: return true
        if (e.actionMasked == MotionEvent.ACTION_HOVER_MOVE) r.to((e.getX(n) / width).coerceIn(0f, 1f), (e.getY(n) / height).coerceIn(0f, 1f))
        return true
    }

    override fun onTouchEvent(e: MotionEvent): Boolean {
        val n = pen(e) ?: return true
        follow(e, n)
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                parent.requestDisallowInterceptTouchEvent(true)
                right = e.buttonState and MotionEvent.BUTTON_STYLUS_PRIMARY != 0
                r.button(if (right) 3 else 1, true)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> r.button(if (right) 3 else 1, false)
        }
        return true
    }
}
