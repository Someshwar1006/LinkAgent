package app.linkagent

import android.graphics.SurfaceTexture
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.view.Surface
import android.view.TextureView
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** Where each video was left: seconds and length by path, the latest first. */
object Watched {
    private const val MOST = 60
    fun all(s: Store): List<Triple<String, Int, Int>> = (s["watched"] ?: "").split('\n').mapNotNull { l -> l.split('\t').takeIf { it.size == 3 }?.let { Triple(it[2], it[0].toInt(), it[1].toInt()) } }
    fun put(s: Store, path: String, at: Int, of: Int) {
        val rest = all(s).filter { it.first != path }
        // One that is all but over counts as seen.
        val l = if (at < 20 || at > of * 0.96) rest else listOf(Triple(path, at, of)) + rest
        s["watched"] = l.take(MOST).joinToString("\n") { "${it.second}\t${it.third}\t${it.first}" }
    }
}

/** "Some.Film.2008.1080p.mkv" as somebody would write it. */
fun title(name: String): String {
    val bare = name.substringAfterLast('/').substringBeforeLast('.')
    val words = if (' ' in bare) bare else bare.replace('.', ' ').replace('_', ' ')
    return words.replace(Regex("(?i)\\s*[\\[(]?\\b(2160p|1080p|720p|480p|x26[45]|h ?26[45]|hevc|web-?dl|webrip|bluray|brrip|hdtv)\\b.*$"), "").trim().ifEmpty { bare }
}

fun span(s: Int): String = if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)

/** The laptop's videos. They play from there and take no room here. */
@Composable
fun CinemaPage(t: Talk, v: View, a: Acts) {
    val c = LocalContext.current
    val store = remember { Store.get(c) }
    var list by remember { mutableStateOf<List<Item>?>(v.films) }
    var bad by remember { mutableStateOf("") }
    fun look() { bad = ""; a.folder("films:") { s, e -> if (s != null) { list = s.list; v.films = s.list } else if (list == null) bad = e } }
    LaunchedEffect(Unit) { look() }
    val seen = remember { Watched.all(store) }
    val now = seen.mapNotNull { w -> list?.firstOrNull { it.path == w.first }?.let { it to w } }.take(1)
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        Box(Modifier.padding(6.dp, 0.dp, 20.dp, 0.dp)) { Head("Cinema", list?.let { if (it.isEmpty()) "No videos yet" else "${it.size} videos on the laptop" } ?: "Looking on the laptop") { v.page = Page.MAIN } }
        val l = list
        when {
            l == null || l.isEmpty() -> Column(Modifier.fillMaxSize().padding(32.dp), Arrangement.spacedBy(16.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                if (l != null) T("Videos in the laptop's Videos and Downloads folders and on its drives show up here.", color = Ink.soft, align = TextAlign.Center)
                else if (bad.isEmpty()) Working()
                else { T(bad, color = Ink.soft, align = TextAlign.Center); T("Videos play while both are in the same Wi-Fi.", size = 14f, color = Ink.dim, align = TextAlign.Center); Btn("Try again") { look() } }
            }
            else -> LazyVerticalGrid(GridCells.Adaptive(160.dp), Modifier.fillMaxSize(), contentPadding = PaddingValues(20.dp, 12.dp, 20.dp, 24.dp), verticalArrangement = Arrangement.spacedBy(18.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                items(now, { "now" }, { GridItemSpan(maxLineSpan) }) { (i, w) ->
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        T("Keep watching", size = 14f, weight = 600, color = Ink.dim)
                        Poster(i, w.second.toFloat() / w.third, "${span(w.third - w.second)} left", 21f) { a.watch(i) }
                    }
                }
                items(l, { it.path }) { i ->
                    val w = seen.firstOrNull { it.first == i.path }
                    Poster(i, w?.let { it.second.toFloat() / it.third }, Job.size(i.size), 16f) { a.watch(i) }
                }
            }
        }
    }
}

@Composable
private fun Poster(i: Item, part: Float?, sub: String, size: Float, act: () -> Unit) {
    val c = LocalContext.current
    var pic by remember(i.path) { mutableStateOf<ImageBitmap?>(Stills.near(i)) }
    LaunchedEffect(i.path) { if (pic == null) pic = withContext(Dispatchers.IO) { runCatching { Stills.get(c, i) }.getOrNull() } }
    val shape = RoundedCornerShape(20.dp)
    Column(Modifier.press(title(i.name), RoundedCornerShape(20.dp, 20.dp, 4.dp, 4.dp), act = act), Arrangement.spacedBy(8.dp)) {
        Box(Modifier.fillMaxWidth().aspectRatio(16 / 9f).clip(shape).background(Ink.card), Alignment.Center) {
            val p = pic
            if (p != null) Image(p, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            else Field(21, 12, Modifier.fillMaxWidth().padding(12.dp), color = Ink.accent) { x, y, now -> Pics.reel(x, y, now, 21, 12) }
            if (part != null) Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(4.dp).background(Color(0x66000000))) { Box(Modifier.fillMaxWidth(part.coerceIn(0f, 1f)).fillMaxHeight().background(Ink.accent)) }
        }
        Column { T(title(i.name), size = size.coerceAtMost(18f), weight = 600, lines = 1); T(sub, size = 13f, color = Ink.dim, lines = 1) }
    }
}

/** Plays a video of the laptop on the whole screen. */
@Composable
fun FilmPage(i: Item, a: Acts, close: () -> Unit) {
    val c = LocalContext.current
    val store = remember { Store.get(c) }
    val film = remember(i) { Film(i.size, flow(c, i.path)) }
    val p = remember(i) { MediaPlayer() }
    var ready by remember { mutableStateOf(false) }
    var plays by remember { mutableStateOf(false) }
    var waits by remember { mutableStateOf(true) }
    var bad by remember { mutableStateOf("") }
    var at by remember { mutableIntStateOf(0) }
    var of by remember { mutableIntStateOf(0) }
    var shape by remember { mutableStateOf(16f / 9) }
    var bars by remember { mutableStateOf(true) }
    var held by remember { mutableStateOf<Int?>(null) }
    val focus = remember {
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build())
            .setOnAudioFocusChangeListener { if (it < 0 && ready) { p.pause(); plays = false; bars = true } }.build()
    }
    val sound = remember { c.getSystemService(AudioManager::class.java) }
    fun play(on: Boolean) {
        if (!ready) return
        if (on) { sound.requestAudioFocus(focus); p.start() } else { p.pause(); Watched.put(store, i.path, at, of) }
        plays = on
    }
    fun jump(to: Int) { if (ready) { at = to.coerceIn(0, of); waits = true; p.seekTo(at * 1000L, MediaPlayer.SEEK_CLOSEST_SYNC) } }
    DisposableEffect(i) {
        a.wide(true)
        p.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build())
        p.setOnPreparedListener {
            ready = true; waits = false; of = p.duration / 1000
            Watched.all(store).firstOrNull { it.first == i.path }?.let { jump(it.second) }
            play(true)
        }
        p.setOnVideoSizeChangedListener { _, w, h -> if (w > 0 && h > 0) shape = w / h.toFloat() }
        p.setOnInfoListener { _, what, _ ->
            if (what == MediaPlayer.MEDIA_INFO_BUFFERING_START) waits = true
            if (what == MediaPlayer.MEDIA_INFO_BUFFERING_END || what == MediaPlayer.MEDIA_INFO_VIDEO_RENDERING_START) waits = false
            false
        }
        p.setOnSeekCompleteListener { waits = false }
        p.setOnCompletionListener { if (ready) { at = of; Watched.put(store, i.path, of, of); plays = false; bars = true } }
        p.setOnErrorListener { _, _, _ -> ready = false; plays = false; bad = film.why.ifEmpty { "This phone cannot play this video by itself." }; true }
        runCatching { p.setDataSource(film); p.prepareAsync() }.onFailure { bad = "This video cannot be opened." }
        onDispose {
            if (ready) Watched.put(store, i.path, at, of)
            ready = false
            sound.abandonAudioFocusRequest(focus)
            // Whoever still waits for data is let go first. Both can take a moment.
            film.close()
            Laptop.pool.execute { p.release() }
            a.wide(false)
        }
    }
    // Somebody who leaves the app wants no sound from it.
    val owner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val o = androidx.lifecycle.LifecycleEventObserver { _, e -> if (e == androidx.lifecycle.Lifecycle.Event.ON_STOP && plays) play(false) }
        owner.lifecycle.addObserver(o)
        onDispose { owner.lifecycle.removeObserver(o) }
    }
    LaunchedEffect(plays) { var n = 0; while (plays) { if (!waits && held == null) at = p.currentPosition / 1000; if (++n % 20 == 0) Watched.put(store, i.path, at, of); delay(500) } }
    LaunchedEffect(bars, plays, held) { if (bars && plays && held == null) { delay(3500); bars = false } }
    Box(Modifier.fillMaxSize().background(Color.Black).pointerInput(i) {
        detectTapGestures(onDoubleTap = { o -> jump(at + if (o.x > size.width / 2) 10 else -10) }) { bars = !bars }
    }) {
        AndroidView({ x ->
            TextureView(x).apply {
                surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                    override fun onSurfaceTextureAvailable(s: SurfaceTexture, w: Int, h: Int) { runCatching { p.setSurface(Surface(s)) } }
                    override fun onSurfaceTextureSizeChanged(s: SurfaceTexture, w: Int, h: Int) {}
                    override fun onSurfaceTextureUpdated(s: SurfaceTexture) {}
                    override fun onSurfaceTextureDestroyed(s: SurfaceTexture): Boolean { runCatching { p.setSurface(null) }; return true }
                }
            }
        }, Modifier.align(Alignment.Center).aspectRatio(shape))
        if (waits && bad.isEmpty()) Box(Modifier.align(Alignment.Center)) { Working() }
        val glass = Color(0xD9191D33)
        AnimatedVisibility(bars || bad.isNotEmpty(), Modifier.fillMaxSize(), fadeIn(), fadeOut()) {
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color(0xB3000000), Color.Transparent, Color(0xCC000000)))).windowInsetsPadding(WindowInsets.safeDrawing).padding(16.dp)) {
                Row(Modifier.align(Alignment.TopCenter).fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    Round(Draw.CLOSE, "Close", back = glass, act = close)
                    T(title(i.name), Modifier.weight(1f), size = 17f, weight = 600, lines = 1)
                    Round(Draw.TURN, "Turn", back = glass) { a.turn() }
                    if (bad.isEmpty()) Btn("Another player", height = 44.dp) { play(false); a.lend(i) }
                }
                if (bad.isNotEmpty()) Column(Modifier.align(Alignment.Center).padding(24.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
                    T(bad, size = 17f, weight = 600, align = TextAlign.Center)
                    T("A player such as VLC knows more kinds. It streams from the laptop too.", color = Ink.soft, align = TextAlign.Center)
                    Btn("Open in another player", kind = Kind.STRONG) { a.lend(i) }
                }
                else if (ready) {
                    Row(Modifier.align(Alignment.Center), Arrangement.spacedBy(28.dp), Alignment.CenterVertically) {
                        Skip("-10", "Back 10 seconds") { jump(at - 10) }
                        Round(if (plays) Draw.PAUSE else Draw.PLAY, if (plays) "Pause" else "Play", size = 76.dp, back = Ink.accent, ink = Ink.ink) { play(!plays) }
                        Skip("+10", "Forward 10 seconds") { jump(at + 10) }
                    }
                    Row(Modifier.align(Alignment.BottomCenter).fillMaxWidth(), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                        val shown = held ?: at
                        T(span(shown), size = 14f)
                        Line(if (of > 0) shown / of.toFloat() else 0f, Modifier.weight(1f)) { f, end -> val s = (f * of).toInt(); if (end) { jump(s); held = null } else held = s }
                        T(span(of), size = 14f, color = Ink.soft)
                    }
                }
            }
        }
    }
}

@Composable
private fun Skip(text: String, label: String, act: () -> Unit) =
    Box(Modifier.background(Color(0xD9191D33), RoundedCornerShape(28.dp)).press(label, RoundedCornerShape(28.dp), act = act).padding(18.dp, 16.dp).semantics { contentDescription = label }, Alignment.Center) { T(text, size = 16f, weight = 650) }

/** Where the video is, to be dragged or tapped. */
@Composable
private fun Line(part: Float, m: Modifier, set: (Float, Boolean) -> Unit) = androidx.compose.foundation.Canvas(m.height(48.dp).semantics { contentDescription = "Position, ${(part * 100).toInt()} percent" }.pointerInput(Unit) {
    detectTapGestures { set((it.x / size.width).coerceIn(0f, 1f), true) }
}.pointerInput(Unit) {
    var f = 0f
    detectHorizontalDragGestures(onDragEnd = { set(f, true) }, onDragCancel = { set(f, true) }) { ch, _ -> f = (ch.position.x / size.width).coerceIn(0f, 1f); set(f, false) }
}) {
    val y = size.height / 2
    val r = androidx.compose.ui.geometry.CornerRadius(3.dp.toPx())
    val h = 6.dp.toPx()
    drawRoundRect(Color(0x55FFFFFF), androidx.compose.ui.geometry.Offset(0f, y - h / 2), androidx.compose.ui.geometry.Size(size.width, h), r)
    drawRoundRect(Ink.accent, androidx.compose.ui.geometry.Offset(0f, y - h / 2), androidx.compose.ui.geometry.Size(size.width * part.coerceIn(0f, 1f), h), r)
    drawCircle(Color.White, 9.dp.toPx(), androidx.compose.ui.geometry.Offset(size.width * part.coerceIn(0f, 1f), y))
}
