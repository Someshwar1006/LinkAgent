package app.linkagent

import android.Manifest
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.ContentUris
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.service.dreams.DreamService
import android.service.wallpaper.WallpaperService
import android.util.Base64
import android.util.Log
import android.view.SurfaceHolder
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.RemoteViews
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** Pictures in messages, in the same letters as the laptop: with "-" and "_" and nothing at the end. */
object Packed {
    fun pack(b: ByteArray): String = Base64.encodeToString(b, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
    fun unpack(s: String): ByteArray = Base64.decode(s, Base64.URL_SAFE)
}

/** Tells the laptop which apps this phone has, so that they can stand in its menu. Only names and icons, only at home. */
object Apps {
    @Synchronized fun tell(c: Context) {
        val store = Store.get(c)
        if (store.laptop == null || Talk.get(c).way != Way.LOCAL) return
        val p = c.packageManager
        val list = p.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)
            .map { it.activityInfo }.filter { it.packageName != c.packageName }.distinctBy { it.packageName }.sortedBy { it.packageName }
        // The number goes up when all of it has to be told again: before 2 the icons did not arrive.
        val print = "2 " + (list.joinToString { "${it.packageName} ${it.loadLabel(p)}" } + store.laptop?.getString("laptop")).hashCode()
        if (list.isEmpty() || store["apps_told"] == print) return
        // In parts, because a message to the laptop has a limit.
        for ((n, part) in list.chunked(8).withIndex()) {
            val a = JSONArray()
            for (i in part) a.put(JSONObject().put("package", i.packageName).put("name", i.loadLabel(p).toString()).put("icon", icon(i.loadIcon(p))))
            if (!Laptop.get(c).near(JSONObject().put("t", "apps").put("id", "a").put("first", n == 0).put("last", (n + 1) * 8 >= list.size).put("list", a))) return
        }
        store["apps_told"] = print
    }

    /** The user gave this once over the cable, with "linkagent phone-apps wifi". */
    fun mayDebug(c: Context) = c.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) == android.content.pm.PackageManager.PERMISSION_GRANTED

    /**
     * Keeps Android's wireless debugging on while the laptop is on the same Wi-Fi, so that apps open there without the
     * cable. Android switches it off by itself on other networks. [changed] when the user just flipped the switch.
     */
    fun debug(c: Context, changed: Boolean = false) = runCatching {
        val on = Store.get(c)["windows"] == "1"
        if (Build.VERSION.SDK_INT < 30 || !mayDebug(c) || !on && !changed) return@runCatching
        val name = "adb_wifi_enabled"
        val want = if (on) 1 else 0
        val r = c.contentResolver
        if (android.provider.Settings.Global.getInt(r, name, 0) != want) android.provider.Settings.Global.putInt(r, name, want)
    }.onFailure { Log.w("LinkAgent", "wireless debugging: $it") }

    private fun icon(d: android.graphics.drawable.Drawable): String {
        val b = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
        d.setBounds(0, 0, 96, 96)
        d.draw(Canvas(b))
        val o = ByteArrayOutputStream()
        @Suppress("DEPRECATION")
        b.compress(if (Build.VERSION.SDK_INT >= 30) Bitmap.CompressFormat.WEBP_LOSSY else Bitmap.CompressFormat.WEBP, 80, o)
        return Packed.pack(o.toByteArray())
    }
}

/** Sends new pictures to the laptop while both are at home. Android starts it when a picture is added, so nothing runs in between. */
class PhotoJob : JobService() {
    override fun onStartJob(p: JobParameters): Boolean {
        Laptop.pool.execute {
            runCatching { send(this) }.onFailure { Log.w("LinkAgent", "photos: $it") }
            jobFinished(p, false)
            schedule(this)
        }
        return true
    }

    override fun onStopJob(p: JobParameters) = true

    companion object {
        private const val ID = 4
        val NEEDED = if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_IMAGES else Manifest.permission.READ_EXTERNAL_STORAGE

        fun schedule(c: Context) {
            val store = Store.get(c)
            val s = c.getSystemService(JobScheduler::class.java)
            if (store["photos"] != "1" || store.laptop == null || !CallReceiver.allowed(c, NEEDED)) return s.cancel(ID)
            // Only what comes from now on.
            if (store["photo_last"] == null) store["photo_last"] = (System.currentTimeMillis() / 1000).toString()
            if (s.getPendingJob(ID) != null) return
            s.schedule(JobInfo.Builder(ID, ComponentName(c, PhotoJob::class.java))
                .addTriggerContentUri(JobInfo.TriggerContentUri(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, JobInfo.TriggerContentUri.FLAG_NOTIFY_FOR_DESCENDANTS))
                .setTriggerContentUpdateDelay(2000).setTriggerContentMaxDelay(20_000).build())
        }

        @Synchronized fun send(c: Context) {
            val store = Store.get(c)
            val since = store["photo_last"]?.toLongOrNull() ?: return
            val m = MediaStore.Images.Media.EXTERNAL_CONTENT_URI
            val what = arrayOf(MediaStore.Images.Media._ID, MediaStore.Images.Media.DISPLAY_NAME, MediaStore.Images.Media.DATE_ADDED, MediaStore.Images.Media.SIZE)
            val new = ArrayList<Triple<Long, String, Long>>()
            c.contentResolver.query(m, what, "${MediaStore.Images.Media.DATE_ADDED} > ? AND ${MediaStore.Images.Media.IS_PENDING} = 0 AND ${MediaStore.Images.Media.RELATIVE_PATH} NOT LIKE 'Download/LinkAgent%'", arrayOf("$since"), "${MediaStore.Images.Media.DATE_ADDED} ASC")?.use {
                while (it.moveToNext()) if (it.getLong(3) > 0) new += Triple(it.getLong(0), it.getString(1) ?: "photo.jpg", it.getLong(2))
            }
            for ((id, name, at) in new.takeLast(20)) {
                Laptop.get(c).sendPhoto(ContentUris.withAppendedId(m, id), name)
                store["photo_last"] = "$at"
            }
        }
    }
}

/** The home screen widget: the laptop at a glance, and one tap to write, speak or pause the music. */
class HomeWidget : AppWidgetProvider() {
    override fun onUpdate(c: Context, m: AppWidgetManager, ids: IntArray) = Widget.update(c, true)
    override fun onAppWidgetOptionsChanged(c: Context, m: AppWidgetManager, id: Int, o: Bundle) = Widget.update(c, true)
}

object Widget {
    private var last = ""
    private fun number(text: String): Bitmap {
        val wide = digits(text) { _, _ -> }
        val b = Bitmap.createBitmap(wide * 12, 84, Bitmap.Config.ARGB_8888)
        val g = Canvas(b)
        val p = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFFF2F5F8.toInt() }
        digits(text) { x, y -> g.drawCircle(x * 12f + 6, y * 12f + 6, 5.3f, p) }
        return b
    }

    fun views(c: Context, t: Talk): RemoteViews {
        val v = RemoteViews(c.packageName, R.layout.home)
        val j = t.jobs.firstOrNull { it.active }
        val m = t.laptop
        val asleep = t.way == Way.OFFLINE || t.way == Way.ASLEEP
        v.setTextViewText(R.id.name, j?.name ?: m.name.ifEmpty { "LinkAgent" })
        v.setTextViewText(R.id.sub, when {
            j != null -> j.time() ?: j.detail()
            asleep -> "Asleep or off"
            m.song.isNotEmpty() -> (if (m.playing) "" else "Paused: ") + m.song
            m.battery != null -> "Battery ${m.battery}%" + if (m.charging) ", charging" else ""
            else -> "Tap to say something"
        })
        val n = j?.percent ?: m.battery
        if (n != null) v.setImageViewBitmap(R.id.percent, number("$n"))
        v.setViewVisibility(R.id.percent, if (n != null) View.VISIBLE else View.GONE)
        v.setViewVisibility(R.id.dots, if (n != null) View.VISIBLE else View.GONE)
        if (n != null) v.setImageViewBitmap(R.id.dots, Progress.dots(n.toFloat(), 700))
        v.setImageViewBitmap(R.id.scene, Scene.draw(c, R.drawable.scene_wide, 850, 390, Scene.hour(), false, if (asleep) 0.25f else 0.5f))
        fun open(code: Int, act: String?) = PendingIntent.getActivity(c, code, Intent(c, MainActivity::class.java).setAction(act), PendingIntent.FLAG_IMMUTABLE)
        v.setOnClickPendingIntent(android.R.id.background, open(30, if (j != null) MainActivity.DOWNLOADS else null))
        v.setOnClickPendingIntent(R.id.write, open(31, MainActivity.TYPE))
        v.setOnClickPendingIntent(R.id.speak, open(32, MainActivity.SPEAK))
        v.setOnClickPendingIntent(R.id.music, PendingIntent.getBroadcast(c, 33, Intent(c, ActReceiver::class.java).putExtra("quiet", "play pause"), PendingIntent.FLAG_IMMUTABLE))
        return v
    }

    /** Draws it again if something on it changed. */
    @Synchronized fun update(c: Context, force: Boolean = false) {
        val m = AppWidgetManager.getInstance(c) ?: return
        val me = ComponentName(c, HomeWidget::class.java)
        if (m.getAppWidgetIds(me).isEmpty()) return
        val t = Talk.get(c)
        val j = t.jobs.firstOrNull { it.active }
        val now = "${j?.name} ${j?.percent} ${j?.time()} ${t.laptop.copy(volume = null, brightness = null)} ${t.here} ${Scene.hour().toInt()}"
        if (now == last && !force) return
        last = now
        runCatching { m.updateAppWidget(me, views(c, t)) }.onFailure { Log.w("LinkAgent", "widget: $it") }
    }
}

/** The dotted landscape as a wallpaper, with the light of right now. It gets dark when the laptop goes to sleep. */
class ScenePaper : WallpaperService() {
    override fun onCreateEngine(): Engine = object : Engine() {
        private val main = Handler(Looper.getMainLooper())
        private val again = object : Runnable { override fun run() { paint(); main.postDelayed(this, 5 * 60_000) } }
        private var shown = ""

        override fun onVisibilityChanged(v: Boolean) { main.removeCallbacks(again); if (v) again.run() }
        override fun onSurfaceChanged(h: SurfaceHolder, f: Int, w: Int, he: Int) { shown = ""; paint() }
        override fun onDestroy() { main.removeCallbacks(again); super.onDestroy() }

        private fun paint() {
            val (w, h) = surfaceHolder.surfaceFrame.let { it.width() to it.height() }
            if (w <= 0 || h <= 0) return
            val light = if (Talk.get(this@ScenePaper).way.let { it == Way.OFFLINE || it == Way.ASLEEP }) 0.35f else 0.85f
            val hour = Scene.hour()
            val now = "$w $h $light ${(hour * 12).toInt()}"
            if (now == shown) return
            Laptop.pool.execute {
                val b = Scene.draw(this@ScenePaper, if (w > h) R.drawable.scene_wide else R.drawable.scene_tall, w, h, hour, false, light)
                main.post {
                    runCatching { surfaceHolder.lockCanvas()?.let { it.drawBitmap(b, 0f, 0f, null); surfaceHolder.unlockCanvasAndPost(it); shown = now } }
                    b.recycle()
                }
            }
        }
    }
}

/** What a phone on its charger shows: the time, what the laptop is doing, music, and the next reminder. */
@Composable
fun Desk(t: Talk, now: () -> Long = System::currentTimeMillis, next: String? = null, mine: Pair<Int, Boolean>? = null, quietly: (String) -> Unit, hour: Float? = null) = BoxWithConstraints(Modifier.fillMaxSize().background(Color(0xFF010103))) {
    val c = LocalContext.current
    val (w, h) = with(LocalDensity.current) { maxWidth.roundToPx() to maxHeight.roundToPx() }
    val upright = h > w
    var time by remember { mutableStateOf(now()) }
    LaunchedEffect(Unit) { while (true) { delay(60_000 - System.currentTimeMillis() % 60_000 + 50); time = now() } }
    val pic by produceState<Bitmap?>(null, w, h, time) {
        value = withContext(Dispatchers.Default) {
            val clock = SimpleDateFormat(if (android.text.format.DateFormat.is24HourFormat(c)) "H:mm" else "h:mm", Locale.US).format(Date(time))
            Scene.draw(c, R.drawable.scene_wide, w, if (upright) w * 78 / 100 else h, hour ?: Scene.hour(), false, 0.9f, clock)
        }
    }
    // Moves a little each minute, so that nothing burns into the screen.
    val k = (time / 60_000).toInt()
    val drift = Modifier.offset((k % 5 - 2).dp * 2, (k / 5 % 5 - 2).dp * 2)
    pic?.let { androidx.compose.foundation.Image(it.asImageBitmap(), SimpleDateFormat("h:mm", Locale.US).format(Date(time)), if (upright) Modifier.padding(top = 60.dp) else Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
    val glass = Modifier.background(Color(0xEB0B0D18), RoundedCornerShape(26.dp))
    Box(Modifier.fillMaxSize().padding(24.dp).then(drift)) {
        val list by produceState(next, time) {
            if (next == null) value = withContext(Dispatchers.IO) {
                runCatching {
                    val r = Reminders.get(c).upcoming().firstOrNull() ?: return@runCatching null
                    if (r.getLong("due") * 1000 - time > 86_400_000) null else "${r.getString("text")} at ${android.text.format.DateFormat.getTimeFormat(c).format(Date(r.getLong("due") * 1000))}"
                }.getOrNull()
            }
        }
        Row(Modifier.align(if (upright) Alignment.TopCenter else Alignment.TopStart).then(glass).height(44.dp).padding(16.dp, 0.dp).widthIn(max = 260.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            Icon(Draw.BELL, color = Color(0xFFFFC56B), size = 20.dp)
            T(list ?: "Nothing planned today", size = 15f, weight = 500, lines = 1)
        }
        val power by produceState(mine, time) {
            if (mine == null) value = c.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))?.let { it.getIntExtra(BatteryManager.EXTRA_LEVEL, 0) to (it.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0) }
        }
        if (!upright) Row(Modifier.align(Alignment.TopEnd).then(glass).height(44.dp).padding(18.dp, 0.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            t.laptop.battery?.let { Icon(Draw.LAPTOP, color = Color(0xFFC4B9FA), size = 20.dp); T("$it%", Modifier.padding(end = 10.dp), size = 15f) }
            power?.let { Icon(Draw.PHONE, color = Color(0xFFFFCF9E), size = 20.dp); T("${it.first}%", size = 15f) }
        }
        val j = t.jobs.firstOrNull { it.active }
        Column(Modifier.align(if (upright) Alignment.BottomCenter else Alignment.BottomStart).then(if (upright) Modifier.padding(bottom = 150.dp) else Modifier).width(264.dp)) {
            if (j != null) Column(glass.padding(18.dp, 14.dp, 18.dp, 18.dp), Arrangement.spacedBy(10.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) { T(j.name, size = 15f, weight = 600, lines = 1); T(j.time() ?: j.detail(), size = 14f, color = Ink.soft, lines = 1) }
                    if (j.percent != null) Percent(j.percent.toFloat(), 4.6.dp)
                }
                if (j.percent != null) Dots(j.percent.toFloat(), columns = 25, off = j.phase == "paused")
            }
        }
        val m = t.laptop
        if (m.song.isNotEmpty()) Column(Modifier.align(if (upright) Alignment.BottomCenter else Alignment.BottomEnd).width(264.dp).then(glass).padding(18.dp, 14.dp, 18.dp, 16.dp), Arrangement.spacedBy(10.dp)) {
            val (title, who) = song(m.song)
            Column { T(title, size = 15f, weight = 600, lines = 1); T(who.ifEmpty { if (m.playing) "Playing on the laptop" else "Paused" }, size = 14f, color = Ink.soft, lines = 1) }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val s = RoundedCornerShape(24.dp)
                for ((icon, name, act) in listOf(Triple(Draw.PREV, "Previous", "previous song"), if (m.playing) Triple(Draw.PAUSE, "Pause", "pause") else Triple(Draw.PLAY, "Play", "play"), Triple(Draw.SKIP, "Next", "next song"))) {
                    val big = icon == Draw.PAUSE || icon == Draw.PLAY
                    Box((if (big) Modifier.weight(1f) else Modifier.width(56.dp)).height(48.dp).background(if (big) Ink.accent else Ink.button, s).press(name, s) { quietly(act) }, Alignment.Center) { Icon(icon, color = if (big) Ink.ink else Ink.text, solid = true) }
                }
            }
        }
    }
}

private fun quietly(c: Context): (String) -> Unit = { text -> Laptop.pool.execute { runCatching { Laptop.get(c).command(text) } } }

class DeskActivity : ComponentActivity() {
    private val unplugged = object : BroadcastReceiver() { override fun onReceive(c: Context, i: Intent) = finish() }

    override fun onCreate(saved: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(saved)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.insetsController?.apply { systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE; hide(WindowInsets.Type.systemBars()) }
        registerReceiver(unplugged, IntentFilter(Intent.ACTION_POWER_DISCONNECTED))
        setContent { Box(Modifier.clickable(null, null) { finish() }) { Desk(Talk.get(this@DeskActivity), quietly = quietly(this@DeskActivity)) } }
    }

    override fun onStart() { super.onStart(); Talk.get(this).watch() }
    override fun onStop() { super.onStop(); Talk.get(this).leave() }
    override fun onDestroy() { unregisterReceiver(unplugged); super.onDestroy() }
}

/** The same as Android's screen saver, which starts by itself on the charger. */
class DeskDream : DreamService(), SavedStateRegistryOwner {
    private val life = LifecycleRegistry(this)
    private val saved = SavedStateRegistryController.create(this)
    override val lifecycle: Lifecycle get() = life
    override val savedStateRegistry get() = saved.savedStateRegistry

    override fun onCreate() { super.onCreate(); saved.performRestore(null); life.currentState = Lifecycle.State.CREATED }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        // Buttons work. A tap anywhere else ends it.
        isInteractive = true
        isFullscreen = true
        isScreenBright = false
        setContentView(ComposeView(this).apply {
            setViewTreeLifecycleOwner(this@DeskDream)
            setViewTreeSavedStateRegistryOwner(this@DeskDream)
            setContent { Box(Modifier.clickable(null, null) { wakeUp() }) { Desk(Talk.get(this@DeskDream), quietly = quietly(this@DeskDream)) } }
        })
        window.decorView.setViewTreeLifecycleOwner(this)
        window.decorView.setViewTreeSavedStateRegistryOwner(this)
    }

    override fun onDreamingStarted() { super.onDreamingStarted(); life.currentState = Lifecycle.State.RESUMED; Talk.get(this).watch() }
    override fun onDreamingStopped() { super.onDreamingStopped(); life.currentState = Lifecycle.State.CREATED; Talk.get(this).leave() }
    override fun onDestroy() { life.currentState = Lifecycle.State.DESTROYED; super.onDestroy() }
}
