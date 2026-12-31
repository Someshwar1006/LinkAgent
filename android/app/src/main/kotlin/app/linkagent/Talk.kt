package app.linkagent

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.os.BatteryManager
import android.os.Build
import android.os.SystemClock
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
    val ask: Question? = null, val picked: String? = null, val jobs: List<String> = emptyList(), val picture: Picture? = null,
    val buttons: List<Say> = emptyList(), val steps: List<Stage> = emptyList(), val ping: Boolean = false,
)

/** One part of a request with several. [state] is null until its turn has come. */
data class Stage(val text: String, val state: String? = null, val note: String = "")

/** What an AI agent or a build on the laptop says about its work. [phase] is "running", "waiting", "done" or "failed". */
data class Report(val from: String, val task: String, val text: String, val phase: String, val percent: Int?, val at: Long) {
    /** At work, or waiting for somebody. One that has said nothing for an hour has probably died. */
    val active get() = phase == "waiting" || phase == "running" && System.currentTimeMillis() / 1000 - at < 3600
}

/** How hot, how busy and how full the laptop is. */
data class Vitals(
    val cpu: Int? = null, val gpu: Int? = null, val drive: Int? = null, val fans: List<Int> = emptyList(), val load: Int? = null,
    val memory: Long = 0, val of: Long = 0, val up: Long = 0, val wifi: String = "", val signal: Int? = null,
    /** Who works hardest while it is busy, minutes the battery lasts or takes, and the free GB if there are few. */
    val top: String = "", val part: Int = 0, val closes: Boolean = false, val lasts: Int? = null, val room: Int? = null, val saver: Boolean = false,
    /** In MB, like the memory. */
    val swap: Long = 0, val swapOf: Long = 0, val video: Long = 0, val videoOf: Long = 0,
) {
    val hot get() = listOfNotNull(cpu, gpu).maxOrNull()
}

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

/** A program on the laptop that plays something. [at] is the place in it in seconds or, while it plays, the moment at which it would have begun. */
data class Player(
    val name: String, val title: String = "", val playing: Boolean = false, val skips: Boolean = true, val volume: Int? = null, val muted: Boolean = false,
    val long: Long = 0, val at: Long = 0,
) {
    fun place(now: Long = System.currentTimeMillis() / 1000) = (if (playing) now - at else at).coerceIn(0, long)
}

data class Machine(
    val name: String = "", val battery: Int? = null, val charging: Boolean = false, val volume: Int? = null, val muted: Boolean = false,
    val brightness: Int? = null, val song: String = "", val playing: Boolean = false, val headphones: String = "",
    val players: List<Player> = emptyList(), val quiet: Boolean = false, val vitals: Vitals? = null, val lights: Lamps? = null, val front: String = "",
)

/** How well this phone hears its Wi-Fi, in percent. Null without one. */
@Suppress("DEPRECATION")
fun signal(c: Context): Int? = runCatching {
    val w = c.applicationContext.getSystemService(android.net.wifi.WifiManager::class.java).connectionInfo ?: return null
    if (w.rssi < -120) null else android.net.wifi.WifiManager.calculateSignalLevel(w.rssi, 101)
}.getOrNull()

private fun JSONArray?.all(): List<JSONObject> = this?.let { a -> List(a.length()) { a.getJSONObject(it) } } ?: emptyList()
private fun JSONObject.int(k: String) = if (isNull(k)) null else getInt(k)

/** A picture of the laptop's screen, which is fetched when it is shown. */
/** A picture in the conversation, or a sound if [secs] says how long it plays. [wave] is how loud it is, from 0 to 100. */
data class Picture(val name: String, val size: Long, val screens: List<Area> = emptyList(), val secs: Float = 0f, val wave: List<Int> = emptyList())

fun areas(a: JSONArray?) = a.all().map { Area(it.getString("name"), it.getDouble("x").toFloat(), it.getDouble("y").toFloat(), it.getDouble("w").toFloat(), it.getDouble("h").toFloat()) }

/** What a program on the laptop announced. Only for the page in the app. */
data class Notice(val id: Long, val rev: Long, val at: Long, val app: String, val title: String, val text: String)

/** Something the laptop does by itself, with its switch. */
data class Auto(val name: String, val text: String, val on: Boolean)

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
    /** What programs on the laptop announced, newest first, and how many of them nobody has looked at. */
    var notices by mutableStateOf<List<Notice>>(emptyList()); private set
    var auto by mutableStateOf<List<Auto>>(emptyList())
    var unread by mutableStateOf(0); private set
    /** What agents and builds on the laptop say about their work, newest first. */
    var reports by mutableStateOf<List<Report>>(emptyList())
    /** When the laptop was last heard, in seconds. */
    var heard by mutableStateOf(0L); private set
    /** By which way it is reached, if it is near. */
    var via by mutableStateOf<Via?>(null)
    /** The laptop said that it goes to sleep, and nothing since. It knocks when it is back. */
    @Volatile var asleep = false

    /** Everything up to this revision is known. Only answers to a request count, because single messages may get lost. */
    private var synced = 0L

    init {
        runCatching {
            val o = JSONObject(file.readText())
            synced = o.getLong("rev")
            heard = o.optLong("heard")
            for (l in o.getJSONArray("lines").all()) raw[l.getString("id")] = l
            o.optJSONObject("laptop")?.let { laptop = machine(it) }
            announced(o.optJSONArray("notices").all(), true)
        }
        rebuild()
        store.listen { rebuild() }
    }

    private fun machine(o: JSONObject) = Machine(o.optString("name"), o.int("battery"), o.optBoolean("charging"), o.int("volume"),
        o.optBoolean("muted"), o.int("brightness"), o.optString("song"), o.optBoolean("playing"), o.optString("headphones"),
        o.optJSONArray("players").all().map {
            Player(it.getString("name"), it.optString("title"), it.optBoolean("playing"), it.optBoolean("skips"), it.int("volume"), it.optBoolean("muted"), it.optLong("long"), it.optLong("at"))
        }, o.optBoolean("quiet"), o.optJSONObject("vitals")?.let { v ->
            Vitals(v.int("cpu"), v.int("gpu"), v.int("drive"), v.optJSONArray("fans")?.let { a -> List(a.length()) { a.getInt(it) } } ?: emptyList(), v.int("load"), v.optLong("memory"), v.optLong("of"), v.optLong("up"), v.optString("wifi"), v.int("signal"), v.optString("top"), v.optInt("part"), v.optBoolean("closes"), v.int("lasts"), v.int("room"), v.optBoolean("saver"),
                v.optLong("swap"), v.optLong("swap_of"), v.optLong("video"), v.optLong("video_of"))
        }, o.optJSONObject("lights")?.let { l ->
            fun colour(k: String) = l.optJSONArray(k)?.let { (it.getInt(0) shl 16) or (it.getInt(1) shl 8) or it.getInt(2) }
            Lamps(l.optBoolean("out"), l.optBoolean("dark"), l.optBoolean("keyboard"), l.optInt("mode"), colour("colour"), l.optInt("bright"), l.int("mouse"), l.int("dpi"), l.optBoolean("asks"),
                l.optBoolean("bar", true), colour("bar_colour"), l.optString("bar_style", "fill"), l.optBoolean("mouse_stays"),
                l.optBoolean("heat"), l.optJSONArray("limits")?.let { a -> List(a.length()) { a.getInt(it) } } ?: emptyList(),
                l.optJSONArray("signals")?.let { a -> List(a.length()) { a.getJSONObject(it) }.map { s -> val c = s.getJSONArray("colour"); Sign(s.getString("what"), s.optBoolean("on"), (c.getInt(0) shl 16) or (c.getInt(1) shl 8) or c.getInt(2)) } } ?: emptyList(),
                l.optBoolean("mouse_tells"), l.optInt("glow"), l.optString("keys"), l.optBoolean("total"))
        }, o.optString("front"))

    private fun announced(l: List<JSONObject>, whole: Boolean) {
        val new = l.map { Notice(it.getLong("id"), it.optLong("rev"), it.getLong("at"), it.optString("app"), it.optString("title"), it.optString("text")) }
        val all = LinkedHashMap<Long, Notice>()
        for (n in (if (whole) emptyList() else notices) + new) all[n.id] = n
        notices = all.values.sortedByDescending { it.rev }.take(60)
        count()
    }

    private fun count() { val seen = store["notices"]?.toLongOrNull() ?: 0; unread = notices.count { it.rev > seen } }

    fun looked() { notices.firstOrNull()?.let { store["notices"] = it.rev.toString() }; unread = 0 }

    /** The laptop is told separately. */
    fun clearNotices() { synchronized(this) { notices = emptyList(); unread = 0; save(null) } }

    /** What this phone is called on the laptop. What was written here needs no name. */
    private val mine = android.provider.Settings.Global.getString(context.contentResolver, android.provider.Settings.Global.DEVICE_NAME) ?: android.os.Build.MODEL

    private fun line(o: JSONObject): Line {
        val card = o.optJSONObject("card")
        return Line(
            o.getString("id"), o.getLong("at"), o.optBoolean("me"), o.getString("text"), o.optString("state", "done"), o.optString("from").let { if (it == mine) "" else it },
            o.optJSONObject("ask")?.let(::question), o.optString("picked").ifEmpty { null },
            card?.optJSONArray("ids")?.let { a -> List(a.length()) { a.getString(it) } } ?: emptyList(),
            card?.takeIf { it.getString("t") == "picture" }?.let { Picture(it.getString("name"), it.getLong("size"), areas(it.optJSONArray("screens")), it.optDouble("secs", 0.0).toFloat(), it.optJSONArray("wave")?.let { w -> List(w.length()) { i -> w.getInt(i) } } ?: emptyList()) },
            o.optJSONArray("buttons").all().map { Say(it.getString("label"), it.getString("say")) },
            card?.takeIf { it.getString("t") == "steps" }?.optJSONArray("list").all().map { Stage(it.getString("text"), it.optString("state").ifEmpty { null }, it.optString("note")) },
            o.optBoolean("ping"),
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
                // Answered somewhere else, so there is nothing left to tap here.
                if (old?.has("ask") == true && now.ask == null) Progress.gone(context, id)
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
            n.optJSONObject("laptop")?.let {
                laptop = machine(it)
                it.optJSONArray("paper").let { p -> Wall.take(context, p?.getString(0) ?: "", p?.getLong(1) ?: 0) }
                if (way == Way.LOCAL) it.optJSONArray("voices")?.let { p -> Voices.take(context, p.getString(0), p.getLong(1)) }
                it.optString("blue").ifEmpty { null }?.let { b -> if (store["blue"] != b) store["blue"] = b }
            }
            n.optJSONArray("reports")?.let { l -> reports = l.all().map { Report(it.optString("from"), it.optString("task"), it.optString("text"), if (it.optString("phase") == "paused") "waiting" else it.optString("phase"), it.int("percent"), it.optLong("at")) }.sortedByDescending { it.at } }
            heard = System.currentTimeMillis() / 1000
            n.optJSONObject("notices")?.let { announced(it.optJSONArray("list").all(), it.optBoolean("whole")) }
            if (whole) synced = n.getLong("rev")
            save(n.optJSONObject("laptop"))
        }
        if (whole) asleep = n.optBoolean("asleep")
        n.optJSONArray("auto")?.let { l -> auto = l.all().map { Auto(it.getString("name"), it.getString("text"), it.getBoolean("on")) } }
        // Ready to paste. Android lets apps write there at any time, but only read while they are open.
        n.optString("clip").ifEmpty { null }?.let { runCatching { context.getSystemService(android.content.ClipboardManager::class.java).setPrimaryClip(android.content.ClipData.newPlainText("LinkAgent", it)) } }
        rebuild()
        // Reminders ring from this phone's own list, so it has to know every change.
        val rems = n.optLong("reminders").toString()
        if (whole && rems != "0" && rems != store["rems"]) Laptop.pool.execute {
            runCatching { Laptop.get(context).sync(true) }.onSuccess { store["rems"] = rems }.onFailure { Log.i("LinkAgent", "reminders later: $it") }
        }
        for (o in n.optJSONArray("orders").all()) Ringing.act(context, o)
        if (whole && way == Way.LOCAL) Laptop.pool.execute { runCatching { People.tell(context, Laptop.get(context)) }.onFailure { Log.i("LinkAgent", "people later: $it") } }
        n.optLong("app").let { if (it > 0 && it.toString() != store["app_there"]) store["app_there"] = it.toString() }
        if (whole && way == Way.LOCAL && Later.any(context)) Laptop.pool.execute { runCatching { Later.send(context, Laptop.get(context)) } }
        if (n.optBoolean("files")) Laptop.pool.execute { runCatching { Laptop.get(context).offers() } }
        if (n.has("jobs") && !n.isNull("jobs")) Progress.show(context, this)
        Widget.update(context)
        // After a while without a connection only the newest, instead of a pile.
        for (l in fresh.filter { System.currentTimeMillis() / 1000 - it.at < 12 * 3600 && (it.ping || watchers == 0 && worth(it)) }.takeLast(5)) Progress.say(context, l)
    }

    /** Answers to what somebody said on the laptop itself are not news here. */
    private fun worth(l: Line): Boolean {
        val q = l.id.removeSuffix("-a")
        return q == l.id || store.entries().any { it.id == q }
    }

    private var saved: JSONObject? = null
    private val writer = java.util.concurrent.Executors.newSingleThreadExecutor { Thread(it, "talk").apply { priority = Thread.MIN_PRIORITY } }
    private val due = AtomicBoolean()

    /** Written a moment later and away from here, so that nobody waits for the storage while it holds the lock. */
    private fun save(m: JSONObject?) {
        if (m != null) saved = m
        if (due.compareAndSet(false, true)) writer.execute { Thread.sleep(400); due.set(false); write(synchronized(this) { text() }) }
    }

    private fun text(): String {
        val o = JSONObject().put("rev", synced).put("heard", heard).put("lines", JSONArray(raw.values)).put("laptop", saved).put("notices", JSONArray(notices.map {
            JSONObject().put("id", it.id).put("rev", it.rev).put("at", it.at).put("app", it.app).put("title", it.title).put("text", it.text)
        }))
        return o.toString()
    }

    private fun write(s: String) { runCatching { File(file.path + ".new").let { it.writeText(s); it.renameTo(file) } }.onFailure { Log.w("LinkAgent", "talk: $it") } }

    private val version = Update.mine(context)

    /** For the pictures of the pages. */
    fun pretend(heard: Long, reports: List<Report>) { this.heard = heard; this.reports = reports }

    /** How long the laptop may keep an answer back while there is no news, in seconds. In a pocket the phone sleeps meanwhile. */
    fun hold() = when { watchers > 0 -> 25; LinkService.lit(context) -> 60; else -> POCKET }

    /** The laptop only says what matters at once: this phone is in a pocket. */
    @Volatile var calm = false
        private set

    /** Asks for everything newer than what is known. The laptop answers when there is something, at the latest after [hold] seconds. */
    fun request(hold: Int): JSONObject {
        val b = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val phone = JSONObject()
        if (b != null) phone.put("battery", b.getIntExtra(BatteryManager.EXTRA_LEVEL, 0) * 100 / b.getIntExtra(BatteryManager.EXTRA_SCALE, 100).coerceAtLeast(1))
            .put("charging", b.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0)
        phone.put("locked", LinkService.locked(context)).put("door", LinkService.door).put("nap", Step.AWAKE.missing(context))
            .put("spot", Hotspot.state(context) ?: JSONObject.NULL).put("dead", Hotspot.dead(context)).put("fresh", auto.isEmpty()).put("app", version)
        signal(context)?.let { phone.put("signal", it) }
        phone.put("off", JSONArray(Step.entries.filter { it != Step.NEW && it.missing(context) }.map { it.title }))
        runCatching { context.getSystemService(android.app.AlarmManager::class.java).nextAlarmClock?.let { phone.put("alarm", it.triggerTime / 1000) } }
        calm = hold == POCKET
        return JSONObject().put("t", "chat").put("id", "s").put("since", synchronized(this) { synced }).put("wait", hold > 0).put("hold", hold)
            .put("calm", calm).put("phone", phone)
    }

    /** Shows at once what was chosen, before the laptop says so. */
    @Synchronized fun picked(ask: String, what: String) {
        raw.values.find { it.optJSONObject("ask")?.optString("id") == ask }?.let { it.remove("ask"); it.put("picked", what) }
        rebuild()
    }

    @Synchronized fun clear() { raw.clear(); jobs = emptyList(); after = ""; save(null); store.clear(); rebuild() }

    /** Nothing of the laptop stays on a phone that was locked out. */
    @Synchronized fun forget() { synced = 0; saved = null; laptop = Machine(); notices = emptyList(); unread = 0; store["blue"] = null; store["rems"] = null; Told.clear(context); clear(); Progress.show(context, this) }

    private val looking = java.util.concurrent.atomic.AtomicInteger()
    val watchers get() = looking.get()
    private val following = AtomicBoolean()

    /** Someone looks, or a download is followed: stay connected. Each call needs one [leave]. */
    fun watch() { looking.incrementAndGet(); if (calm || !here) poke() else follow() }
    fun leave() { looking.decrementAndGet() }

    @Volatile private var until = 0L

    /** Stays connected for [ms], to hear quickly what somebody does on the laptop. */
    fun listen(ms: Long) { until = System.currentTimeMillis() + ms; follow() }

    private fun wanted() = watchers > 0 || LinkService.on || System.currentTimeMillis() < until

    private val bell = Object()
    private var rung = false

    /** Something changed, such as the network: ask the laptop now instead of waiting any longer. */
    fun poke() = Laptop.pool.execute {
        synchronized(bell) { rung = true; bell.notifyAll() }
        Native.ask("cut")
        follow()
    }

    /** Waits, unless somebody rings. */
    private fun nap(ms: Long): Boolean = synchronized(bell) {
        val end = SystemClock.elapsedRealtime() + ms
        while (!rung) { val left = end - SystemClock.elapsedRealtime(); if (left <= 0) break; bell.wait(left) }
        rung.also { rung = false }
    }

    private fun follow() {
        if (!following.compareAndSet(false, true)) return
        Laptop.pool.execute {
            var first = true
            var pause = SHORT
            var lost = 0L
            try {
                while (wanted()) {
                    if (store.laptop == null) { nap(2000); continue }
                    val start = SystemClock.elapsedRealtime()
                    val ok = runCatching { Laptop.get(context).follow(first) }.onFailure { Log.w("LinkAgent", "follow: $it") }.getOrDefault(false)
                    first = !ok
                    if (ok) {
                        pause = SHORT
                        lost = 0
                        // Never in a tight loop, whatever goes wrong.
                        val took = SystemClock.elapsedRealtime() - start
                        if (took < 150) Thread.sleep(150 - took)
                        continue
                    }
                    if (lost == 0L) lost = start
                    // What a download did minutes ago is no news.
                    if (start - lost > 120_000) Progress.hide(context)
                    // A knock, another network or the screen ends the pause at once, so a phone in a pocket need not try often.
                    val most = when { watchers > 0 -> 5_000L; LinkService.lit(context) -> 30_000L; else -> 300_000L }
                    if (nap(pause.coerceAtMost(most))) pause = SHORT else pause = (pause * 2).coerceAtMost(most)
                }
            } finally {
                following.set(false)
                if (wanted()) follow()
            }
        }
    }

    /** Only for pictures of the screens on the computer. */
    fun pretend(l: List<Line>, j: List<Job>, m: Machine, then: String, w: Way, v: Via = Via.WIFI) { lines = l; jobs = j; laptop = m; after = then; way = w; via = v }
    fun pretend(l: List<Notice>) { notices = l; unread = l.size }

    companion object {
        private const val KEEP = 300
        private const val POCKET = 240
        private const val SHORT = 700L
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
        if (n == null) c.notes().cancel(ID) else c.notes().notify(ID, n)
    }

    fun hide(c: Context) = c.notes().cancel(ID)

    /** Something the laptop said while nobody looked. Can be answered right there. */
    fun say(c: Context, l: Line) {
        Drive.tell(c, News(l.from, l.text, true))
        val open = PendingIntent.getActivity(c, 2, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val n = Notification.Builder(c, Notes.channel(c)).setSmallIcon(R.drawable.ic_note).setColor(Who.colour(l.from).toArgb())
            .setContentTitle(l.from.ifEmpty { Talk.get(c).laptop.name.ifEmpty { "LinkAgent" } }).setContentText(l.text).setStyle(Notification.BigTextStyle().bigText(l.text))
            .setContentIntent(open).setAutoCancel(true).setWhen(l.at * 1000).setShowWhen(true)
        val base = l.id.hashCode() and 0xffff0
        // Whoever finds the locked phone must not answer for its owner.
        fun Notification.Action.Builder.mine() = apply { if (Build.VERSION.SDK_INT >= 31) setAuthenticationRequired(true) }.build()
        l.buttons.take(2).forEachIndexed { i, b -> n.addAction(Notification.Action.Builder(null, b.label, act(c, base + i, Intent().putExtra("say", b.say).putExtra("note", l.id))).mine()) }
        val q = l.ask?.takeIf { it.open }
        q?.options?.take(3)?.forEachIndexed { i, o ->
            n.addAction(Notification.Action.Builder(null, o, act(c, base + i, Intent().putExtra("ask", q.id).putExtra("n", i).putExtra("note", l.id))).mine())
        }
        val reply = Intent().putExtra("note", l.id).setClass(c, ActReceiver::class.java)
        val p = PendingIntent.getBroadcast(c, base + 5, reply, PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        if (q == null) n.addAction(Notification.Action.Builder(null, "Reply", p).addRemoteInput(RemoteInput.Builder("text").setLabel(c.getString(R.string.hint)).build()).mine())
        c.notes().notify(l.id, 1, n.build())
        // Its picture takes a moment, and must not hold up the words.
        l.picture?.takeIf { it.secs <= 0 }?.let { x -> Laptop.pool.execute {
            val b = runCatching { Laptop.get(c).picture(x.name, x.size)?.let { android.graphics.BitmapFactory.decodeFile(it.path) } }.getOrNull() ?: return@execute
            if (c.notes().activeNotifications.any { it.tag == l.id }) c.notes().notify(l.id, 1, n.setOnlyAlertOnce(true).setLargeIcon(b).setStyle(Notification.BigPictureStyle().bigPicture(b).setSummaryText(l.text)).build())
        } }
    }

    fun gone(c: Context, id: String) = c.notes().cancel(id, 1)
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
                i.getStringExtra("ask")?.let { lap.pickNow(it, i.getIntExtra("n", 0)) }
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
