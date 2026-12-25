package app.linkagent

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.widget.RemoteViews
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.toArgb
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean

data class Say(val label: String, val say: String)
data class Question(val id: String, val options: List<String>, val until: Long) { val open get() = until * 1000 > System.currentTimeMillis() }

/** One bubble. [state] is "sending" while only this phone knows about it, then "working", "done" or "failed". */
data class Line(
    val id: String, val at: Long, val me: Boolean, val text: String, val state: String = "done", val from: String = "",
    val ask: Question? = null, val picked: String? = null, val jobs: List<String> = emptyList(), val picture: Pair<String, Long>? = null,
    val buttons: List<Say> = emptyList(),
)

data class Job(
    val id: String, val name: String, val by: String = "", val phase: String = "running", val percent: Int? = null, val done: Long = 0,
    val total: Long = 0, val speed: Long = 0, val left: Long? = null, val note: String = "", val canPause: Boolean = false, val canCancel: Boolean = false,
) {
    val active get() = phase == "running" || phase == "paused"

    /** What there is to say besides the name and the percentage. */
    fun detail(): String = when (phase) {
        "done" -> if (total > 0) "Finished, ${size(total)}" else "Finished"
        "failed" -> note.ifEmpty { "It did not finish" }
        else -> listOfNotNull(
            "Paused".takeIf { phase == "paused" },
            if (total > 0) "${size(done)} of ${size(total)}" else by.ifEmpty { null },
            speed.takeIf { it > 0 }?.let { "${size(it)}/s" },
        ).joinToString(", ").ifEmpty { "Running" }
    }

    fun time(): String? = left?.takeIf { phase == "running" }?.let {
        when { it < 60 -> "Less than a minute left"; it < 5400 -> "${(it + 30) / 60} min left"; else -> "${(it + 1800) / 3600} hours left" }
    }

    companion object {
        fun size(n: Long): String {
            var v = n.toDouble()
            var i = 0
            while (v >= 1000 && i < 4) { v /= 1000; i++ }
            return (if (i > 1 && v < 100) "%.1f".format(v) else "%.0f".format(v)) + " " + listOf("bytes", "KB", "MB", "GB", "TB")[i]
        }
    }
}

data class Machine(
    val name: String = "", val battery: Int? = null, val charging: Boolean = false, val volume: Int? = null, val muted: Boolean = false,
    val brightness: Int? = null, val song: String = "", val playing: Boolean = false, val headphones: String = "", val routines: List<String> = emptyList(),
)

private fun JSONArray?.all(): List<JSONObject> = this?.let { a -> List(a.length()) { a.getJSONObject(it) } } ?: emptyList()
private fun JSONObject.int(k: String) = if (isNull(k)) null else getInt(k)

/** The conversation with the laptop and what runs there, as this phone last heard. Kept in a private file. */
class Talk private constructor(private val context: Context) {
    private val store = Store.get(context)
    private val file = File(context.filesDir, "talk.json")
    private val raw = LinkedHashMap<String, JSONObject>()

    var lines by mutableStateOf<List<Line>>(emptyList()); private set
    var jobs by mutableStateOf<List<Job>>(emptyList()); private set
    /** What the laptop does when all jobs are done, in words. */
    var after by mutableStateOf(""); private set
    var laptop by mutableStateOf(Machine()); private set
    var way by mutableStateOf<Way?>(null)
    val here get() = way == Way.LOCAL || way == Way.RELAY

    /** Everything up to this revision is known. Only answers to a request count, because single messages may get lost. */
    private var synced = 0L

    init {
        runCatching {
            val o = JSONObject(file.readText())
            synced = o.getLong("rev")
            for (l in o.getJSONArray("lines").all()) raw[l.getString("id")] = l
            o.optJSONObject("laptop")?.let { laptop = machine(it) }
        }
        rebuild()
        store.listen { rebuild() }
    }

    private fun machine(o: JSONObject) = Machine(o.optString("name"), o.int("battery"), o.optBoolean("charging"), o.int("volume"),
        o.optBoolean("muted"), o.int("brightness"), o.optString("song"), o.optBoolean("playing"), o.optString("headphones"),
        o.optJSONArray("routines")?.let { a -> List(a.length()) { a.getString(it) } } ?: emptyList())

    private fun line(o: JSONObject): Line {
        val card = o.optJSONObject("card")
        return Line(
            o.getString("id"), o.getLong("at"), o.optBoolean("me"), o.getString("text"), o.optString("state", "done"), o.optString("from"),
            o.optJSONObject("ask")?.let(::question), o.optString("picked").ifEmpty { null },
            card?.optJSONArray("ids")?.let { a -> List(a.length()) { a.getString(it) } } ?: emptyList(),
            card?.takeIf { it.getString("t") == "picture" }?.let { it.getString("name") to it.getLong("size") },
            o.optJSONArray("buttons").all().map { Say(it.getString("label"), it.getString("say")) },
        )
    }

    private fun question(o: JSONObject) = Question(o.getString("id"), o.getJSONArray("options").let { a -> List(a.length()) { a.getString(it) } }, o.getLong("until"))

    /** The laptop's lines, and what this phone has said or done that the laptop has not heard of (yet). */
    @Synchronized private fun rebuild() {
        val out = raw.values.mapTo(ArrayList(), ::line)
        for (e in store.entries()) {
            if (e.id in raw || "${e.id}-a" in raw) continue
            val at = e.at / 1000
            if (e.said.isNotEmpty()) out += Line(e.id, at, true, e.said, if (e.waiting) "sending" else "done")
            val quiet = e.waiting && e.answer == context.getString(R.string.sending)
            if (!quiet && e.answer.isNotEmpty()) out += Line("${e.id}-a", at, false, e.answer, if (e.waiting) "sending" else if (e.ok) "done" else "failed", ask = e.ask?.let(::question))
        }
        out.sortBy { it.at }
        if (out != lines) lines = out
    }

    /** News from the laptop. [whole] if it is the answer to a request, so that nothing is missing. */
    fun take(n: JSONObject, whole: Boolean) {
        val fresh = ArrayList<Line>()
        val ended = ArrayList<Job>()
        synchronized(this) {
            for (l in n.optJSONArray("lines").all()) {
                val id = l.getString("id")
                val old = raw[id]
                if (old != null && old.optLong("rev") >= l.getLong("rev")) continue
                raw[id] = l
                val now = line(l)
                if (!now.me && now.state != "working" && (old == null || old.optString("state") == "working")) fresh += now
            }
            while (raw.size > KEEP) raw.remove(raw.keys.first())
            n.optJSONArray("jobs")?.let { a ->
                val list = a.all().map {
                    Job(it.getString("id"), it.getString("name"), it.optString("by"), it.getString("phase"), it.int("percent"), it.optLong("done"), it.optLong("total"),
                        it.optLong("speed"), if (it.isNull("left")) null else it.getLong("left"), it.optString("note"), it.optBoolean("can_pause"), it.optBoolean("can_cancel"))
                }
                ended += list.filter { j -> !j.active && jobs.any { it.id == j.id && it.active } }
                jobs = list
                after = n.optString("after")
            }
            n.optJSONObject("laptop")?.let { laptop = machine(it) }
            if (whole) synced = n.getLong("rev")
            save(n.optJSONObject("laptop"))
        }
        rebuild()
        for (o in n.optJSONArray("orders").all()) Ringing.act(context, o)
        if (n.optBoolean("files")) Laptop.pool.execute { runCatching { Laptop.get(context).offers() } }
        if (n.has("jobs") && !n.isNull("jobs")) Progress.show(context, this)
        Widget.update(context)
        if (watchers == 0) for (l in fresh) if (System.currentTimeMillis() / 1000 - l.at < 3600 && worth(l)) Progress.say(context, l)
    }

    /** Answers to what somebody said on the laptop itself are not news here. */
    private fun worth(l: Line): Boolean {
        val q = l.id.removeSuffix("-a")
        return q == l.id || store.entries().any { it.id == q }
    }

    private var saved: JSONObject? = null
    private fun save(m: JSONObject?) {
        if (m != null) saved = m
        val o = JSONObject().put("rev", synced).put("lines", JSONArray(raw.values)).put("laptop", saved)
        runCatching { File(file.path + ".new").let { it.writeText(o.toString()); it.renameTo(file) } }.onFailure { Log.w("LinkAgent", "talk: $it") }
    }

    /** Asks for everything newer than what is known. With [wait] the laptop answers when there is something. */
    fun request(wait: Boolean): JSONObject {
        val b = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val phone = JSONObject()
        if (b != null) phone.put("battery", b.getIntExtra(BatteryManager.EXTRA_LEVEL, 0) * 100 / b.getIntExtra(BatteryManager.EXTRA_SCALE, 100).coerceAtLeast(1))
            .put("charging", b.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0)
        return JSONObject().put("t", "chat").put("id", "s").put("since", synchronized(this) { synced }).put("wait", wait).put("phone", phone)
    }

    /** Shows at once what was chosen, before the laptop says so. */
    @Synchronized fun picked(ask: String, what: String) {
        raw.values.find { it.optJSONObject("ask")?.optString("id") == ask }?.let { it.remove("ask"); it.put("picked", what) }
        rebuild()
    }

    @Synchronized fun clear() { raw.clear(); jobs = emptyList(); after = ""; save(null); store.clear(); rebuild() }

    /** Nothing of the laptop stays on a phone that was locked out. */
    @Synchronized fun forget() { synced = 0; saved = null; laptop = Machine(); clear(); Progress.show(context, this) }

    @Volatile var watchers = 0
        private set
    private val following = AtomicBoolean()

    /** Someone looks, or a download is followed: stay connected. Each call needs one [leave]. */
    @Synchronized fun watch() { watchers++; follow() }
    @Synchronized fun leave() { watchers-- }

    @Volatile private var until = 0L

    /** Stays connected for [ms], to hear quickly what somebody does on the laptop. */
    fun listen(ms: Long) { until = System.currentTimeMillis() + ms; follow() }

    private fun wanted() = watchers > 0 || WatchService.on || System.currentTimeMillis() < until

    private fun follow() {
        if (!following.compareAndSet(false, true)) return
        Laptop.pool.execute {
            var first = true
            var pause = 1000L
            try {
                while (wanted()) {
                    if (store.laptop == null) { Thread.sleep(500); continue }
                    val start = System.currentTimeMillis()
                    val ok = runCatching { Laptop.get(context).follow(first) }.onFailure { Log.w("LinkAgent", "follow: $it") }.getOrDefault(false)
                    first = !ok
                    pause = if (ok) 1000 else (pause * 2).coerceAtMost(15_000)
                    // Never in a tight loop, whatever goes wrong.
                    val took = System.currentTimeMillis() - start
                    if (!ok) Thread.sleep(pause) else if (took < 150) Thread.sleep(150 - took)
                }
            } finally {
                following.set(false)
                if (wanted()) follow()
            }
        }
    }

    /** Only for pictures of the screens on the computer. */
    fun pretend(l: List<Line>, j: List<Job>, m: Machine, then: String, w: Way) { lines = l; jobs = j; laptop = m; after = then; way = w }

    companion object {
        private const val KEEP = 300
        @Volatile private var it: Talk? = null
        fun get(c: Context): Talk = it ?: synchronized(this) { it ?: Talk(c.applicationContext).also { t -> it = t } }
    }
}

/** What runs on the laptop, on the lock screen, with a row of dots. */
object Progress {
    private const val ID = 7
    private fun Context.notes() = getSystemService(NotificationManager::class.java)
    private fun act(c: Context, code: Int, i: Intent) = PendingIntent.getBroadcast(c, code, i.setClass(c, ActReceiver::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

    fun dots(value: Float, width: Int): Bitmap {
        val cell = width / 50f
        val b = Bitmap.createBitmap(width, (cell * 2).toInt(), Bitmap.Config.ARGB_8888)
        val g = Canvas(b)
        val p = Paint(Paint.ANTI_ALIAS_FLAG)
        for (x in 0 until 50) for (y in 0 until 2) {
            p.color = if (x * 2 + y < value) Ink.shade(x / 49f).toArgb() else 0x4D8088A8 // Fits a light and a dark shade.
            g.drawCircle((x + 0.5f) * cell, (y + 0.5f) * cell, cell * 0.36f, p)
        }
        return b
    }

    fun note(c: Context, t: Talk): Notification? {
        val running = t.jobs.filter { it.active }
        val j = running.firstOrNull() ?: return null
        c.notes().createNotificationChannel(NotificationChannel("progress", c.getString(R.string.channel_progress), NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(c, 8, Intent(c, MainActivity::class.java).setAction(MainActivity.DOWNLOADS), PendingIntent.FLAG_IMMUTABLE)
        val then = when { t.after.startsWith("Shut") -> ", then the laptop shuts down"; t.after.isNotEmpty() -> ", then the laptop sleeps"; else -> "" }
        val sub = (j.time() ?: j.detail()) + then
        val name = if (running.size > 1) "${j.name} and ${running.size - 1} more" else j.name
        val n = Notification.Builder(c, "progress").setSmallIcon(R.drawable.ic_note).setColor(Ink.accent.toArgb())
            .setContentTitle(name).setContentText(j.percent?.let { "$it%, $sub" } ?: sub).setContentIntent(open)
            .setOngoing(true).setOnlyAlertOnce(true).setCategory(Notification.CATEGORY_PROGRESS).setVisibility(Notification.VISIBILITY_PRIVATE)
        if (j.percent != null) {
            val v = RemoteViews(c.packageName, R.layout.note)
            v.setTextViewText(R.id.name, name)
            v.setTextViewText(R.id.sub, sub)
            v.setTextViewText(R.id.percent, "${j.percent}%")
            v.setImageViewBitmap(R.id.dots, dots(j.percent.toFloat(), 900))
            n.setCustomBigContentView(v).setStyle(Notification.DecoratedCustomViewStyle())
        }
        if (j.canPause) n.addAction(Notification.Action.Builder(null, if (j.phase == "paused") "Go on" else "Pause",
            act(c, 20, Intent().putExtra("job", j.id).putExtra("act", if (j.phase == "paused") "resume" else "pause"))).build())
        if (t.after.isNotEmpty()) n.addAction(Notification.Action.Builder(null, "Keep it on", act(c, 21, Intent().putExtra("say", "keep it on"))).build())
        return n.build()
    }

    fun show(c: Context, t: Talk) {
        val n = note(c, t)
        if (n == null) c.notes().cancel(ID) else if (!WatchService.on || WatchService.placed) c.notes().notify(ID, n)
    }

    fun start(s: Service, n: Notification) = s.startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)

    /** Something the laptop said while nobody looked. Can be answered right there. */
    fun say(c: Context, l: Line) {
        c.notes().createNotificationChannel(NotificationChannel("laptop", c.getString(R.string.channel), NotificationManager.IMPORTANCE_HIGH))
        val open = PendingIntent.getActivity(c, 2, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val n = Notification.Builder(c, "laptop").setSmallIcon(R.drawable.ic_note).setColor(Ink.accent.toArgb())
            .setContentTitle(Talk.get(c).laptop.name.ifEmpty { "LinkAgent" }).setContentText(l.text).setStyle(Notification.BigTextStyle().bigText(l.text))
            .setContentIntent(open).setAutoCancel(true).setWhen(l.at * 1000).setShowWhen(true)
        val base = l.id.hashCode() and 0xffff0
        l.buttons.take(2).forEachIndexed { i, b -> n.addAction(Notification.Action.Builder(null, b.label, act(c, base + i, Intent().putExtra("say", b.say).putExtra("note", l.id))).build()) }
        val reply = Intent().putExtra("note", l.id).setClass(c, ActReceiver::class.java)
        val p = PendingIntent.getBroadcast(c, base + 5, reply, PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        n.addAction(Notification.Action.Builder(null, "Reply", p).addRemoteInput(RemoteInput.Builder("text").setLabel(c.getString(R.string.hint)).build()).build())
        c.notes().notify(l.id, 1, n.build())
    }
}

/** The buttons of notifications and of the home screen widget. */
class ActReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val text = RemoteInput.getResultsFromIntent(i)?.getCharSequence("text")?.toString() ?: i.getStringExtra("say")
        i.getStringExtra("note")?.let { c.getSystemService(NotificationManager::class.java).cancel(it, 1) }
        val done = goAsync()
        Laptop.pool.execute {
            try {
                val lap = Laptop.get(c)
                i.getStringExtra("job")?.let { lap.quiet(JSONObject().put("t", "job").put("id", "j").put("job", it).put("act", i.getStringExtra("act"))) }
                if (!text.isNullOrBlank()) lap.sendNow(text)
                i.getStringExtra("quiet")?.let(lap::command)
                if (Talk.get(c).watchers == 0) lap.follow(true)
            } catch (e: Exception) {
                Log.w("LinkAgent", "act: $e")
            } finally {
                done.finish()
            }
        }
    }
}

/**
 * Follows a running download on the same Wi-Fi after the app is left, so that the lock screen stays right without any
 * relay. Starts only from the open app, and ends by itself with the last download.
 */
class WatchService : Service() {
    override fun onBind(i: Intent?) = null

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        val t = Talk.get(this)
        val n = Progress.note(this, t)
        if (n == null || i == null) { stopSelf(); return START_NOT_STICKY }
        on = true
        runCatching { Progress.start(this, n); placed = true }.onFailure { Log.w("LinkAgent", "watch: $it"); on = false; stopSelf(); return START_NOT_STICKY }
        t.watch(); t.leave()
        val h = Handler(Looper.getMainLooper())
        h.post(object : Runnable {
            var lost = 0
            override fun run() {
                if (!on) return
                lost = if (t.here) 0 else lost + 1
                // Gone from this Wi-Fi: with a relay the pushes go on from here.
                if (t.jobs.none { it.active } || lost > 12) end() else h.postDelayed(this, 5000)
            }
        })
        return START_NOT_STICKY
    }

    private fun end() {
        on = false; placed = false
        stopForeground(STOP_FOREGROUND_DETACH)
        Progress.show(this, Talk.get(this))
        stopSelf()
    }

    override fun onTimeout(startId: Int, type: Int) = end()
    override fun onDestroy() { on = false; placed = false }

    companion object {
        @Volatile var on = false
        @Volatile var placed = false
        fun start(c: Context) {
            if (on || Talk.get(c).jobs.none { it.phase == "running" }) return
            runCatching { c.startForegroundService(Intent(c, WatchService::class.java)) }.onFailure { Log.w("LinkAgent", "watch: $it") }
        }
    }
}
