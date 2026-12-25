package app.linkagent

import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.text.format.DateFormat
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.util.Collections
import java.util.UUID
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/** [LOCAL] is any way that needs no internet: the same network, the cable or Bluetooth. */
enum class Way { LOCAL, RELAY, ASLEEP, OFFLINE, NO_RELAY, NO_NETWORK, REFUSED }

/**
 * Talks to the laptop: straight if it is near in any way, see [Near], otherwise through the relay.
 */
class Laptop private constructor(private val context: Context) {
    private val store = Store.get(context)
    private val relay = Relay(store)
    private val reminders = Reminders.get(context)
    private val roads = Near.get(context)

    /** Set by the screen while it is visible: told about a file the laptop offers {id, name, size}. */
    @Volatile var offered: ((JSONObject) -> Unit)? = null

    /** Battery, volume and what is playing, when the laptop last said so. */
    @Volatile var status = ""
        private set

    private fun hasRelay() = store.laptop?.optJSONObject("relay") != null
    private val talk get() = Talk.get(context)
    private fun said(w: Way) = w.also {
        talk.via = roads.via
        talk.way = it
        // A phone that was locked out, perhaps because it was lost, must not go on showing anything.
        if (w == Way.REFUSED) { reminders.clear(); talk.forget() }
        LinkService.show(context)
    }

    /** Why nothing gets through without a relay. */
    private fun gone() = if (talk.asleep) Way.ASLEEP else if (roads.home()) Way.OFFLINE else Way.NO_RELAY

    /** Pairs from the text of a QR code. Returns an error message, or null when paired. */
    fun pair(code: String, phoneName: String): String? {
        val c = Native.ask("code", "code" to code)
        if (c.getString("state") != "done") return c.getString("msg")
        val key = store.key()
        var r = Native.ask("pair", "code" to code, "key" to key, "name" to phoneName)
        if (r.getString("state") == "unreachable") {
            roads.find(c.getString("id"))?.let { (addr, port) ->
                r = Native.ask("pair", "code" to code, "key" to key, "name" to phoneName, "addrs" to JSONArray().put(addr), "port" to port)
            }
        }
        return when (r.getString("state")) {
            "done" -> {
                c.put("name", r.getString("name")).put("addrs", JSONArray().put(r.getString("addr"))).put("port", r.getInt("port"))
                c.put("relay", r.optJSONObject("relay"))
                c.remove("state")
                store["id"] = r.getString("me")
                store["ack"] = null
                reminders.clear()
                talk.forget()
                Lists.get(context).forget()
                store.laptop = c
                null
            }
            "unreachable" -> "The laptop did not answer. Check that both are on the same Wi-Fi and that the laptop's firewall allows port ${c.getInt("port")}."
            else -> r.getString("msg")
        }
    }

    /**
     * Straight to the laptop, in the first way that works. "unreachable" means nothing was sent. [search] also tries what
     * takes a while: asking the network where it is, and Bluetooth.
     */
    private fun direct(id: String, text: String?, search: Boolean, msg: JSONObject? = null, patience: Int = 20): JSONObject {
        val l = store.laptop ?: return JSONObject().put("state", "refused").put("msg", "No laptop is paired.")
        fun send() = Native.ask(
            "ask", "key" to store.key(), "laptop" to l.getString("laptop"), "to" to roads.ways(), "patience" to patience,
            "id" to id, "at" to System.currentTimeMillis() / 1000, "text" to text, "msg" to msg,
        )
        var r = send()
        if (r.getString("state") == "unreachable" && search && roads.search()) r = send()
        if (r.has("addr")) { roads.took(r.getString("addr")); talk.asleep = false }
        if (r.getString("state") == "done" && r.has("name")) {
            store.laptop = (store.laptop ?: return r).put("relay", r.optJSONObject("relay")).put("name", r.getString("name"))
            status = r.optString("status")
            r.optJSONArray("offers")?.let { a ->
                for (i in 0 until a.length()) a.getJSONObject(i).let { if (it.getBoolean("ready") || store["auto_files"] == "1") fetch(it) else offered?.invoke(it) }
            }
        }
        return r
    }

    /** How the laptop can be reached right now. */
    fun check(): Way {
        when (direct("", null, !hasRelay()).getString("state")) {
            "done" -> return said(Way.LOCAL).also {
                runCatching { if (hasRelay()) collect(0, false) }
                runCatching { sync(true) }
            }
            "refused" -> return said(Way.REFUSED)
        }
        if (!hasRelay()) return said(gone())
        // On Wi-Fi also ask for the laptop's current address, so the direct way works again next time.
        return try {
            said(if (collect(0, letter = if (roads.any()) seal("", null) else null)) Way.RELAY else Way.OFFLINE).also { runCatching { sync() } }
        } catch (e: Relay.Refused) {
            said(Way.REFUSED)
        } catch (e: IOException) {
            said(Way.NO_NETWORK)
        }
    }

    private fun ttl() = store.laptop?.optJSONObject("relay")?.optLong("ttl", 600) ?: 600

    private val syncing = Any()

    /**
     * Brings changes to the reminders to the laptop, and fetches its list when [fetch] is set or the last one is old.
     * Throws if the laptop and the relay are both out of reach.
     */
    fun sync(fetch: Boolean = false): Unit = synchronized(syncing) {
        if (store.laptop == null) return
        fun unsent() = reminders.unsent().map { c ->
            c.getString("id") to JSONObject().put("t", "rem").put("id", c.getString("id")).put("change", c.getJSONObject("change"))
        }
        val todo = unsent()
        val ask = JSONObject().put("t", "sync").put("id", "")
        if (todo.isEmpty() && !fetch && !reminders.stale) return
        // Near the laptop the answer to each change comes back at once, and the new list right after.
        for ((id, m) in todo + ("" to ask)) {
            val r = direct(id, null, !hasRelay() && id == todo.firstOrNull()?.first, m)
            when (r.getString("state")) {
                "done" -> r.optJSONObject("reminders")?.let(reminders::update) ?: reminders.settled(id, r.getBoolean("ok"))
                "refused" -> { said(Way.REFUSED); return }
                else -> break
            }
            if (m === ask) return
        }
        if (!hasRelay()) throw IOException("The laptop is not near.")
        try {
            for ((id, m) in unsent()) {
                collect(0, letter = seal(id, null, m, SYNC_TTL), ttl = SYNC_TTL)
                reminders.sent(id)
            }
            if (fetch || reminders.stale) collect(5, letter = seal("", null, ask, SYNC_TTL), ttl = SYNC_TTL)
        } catch (e: Relay.Refused) {
            said(Way.REFUSED)
        }
    }

    private fun seal(id: String, text: String?, msg: JSONObject? = null, ttl: Long = ttl()): String {
        val r = Native.ask("seal", "key" to store.key(), "laptop" to store.laptop!!.getString("laptop"), "id" to id,
            "at" to System.currentTimeMillis() / 1000, "ttl" to ttl, "text" to text, "msg" to msg)
        if (r.getString("state") != "done") throw IOException(r.getString("msg"))
        return r.getString("sealed")
    }

    /** Looks for files the laptop has for this phone. */
    fun offers() { direct("", null, false) }

    /**
     * Fetches news of the conversation and of downloads. The [first] time it asks for everything new; after that it waits
     * until there is something. Returns false if the laptop was not reached.
     */
    fun follow(first: Boolean): Boolean {
        val hold = if (first) 0 else talk.hold()
        val m = talk.request(hold)
        val r = direct("", null, first, m, hold + 20)
        when (r.getString("state")) {
            "done" -> {
                // Time to say the next word before the phone goes back to sleep.
                LinkService.awake(context)
                r.optJSONObject("chat")?.let { talk.take(it, true) }
                said(if (talk.asleep) Way.ASLEEP else Way.LOCAL)
                return !talk.asleep
            }
            // Somebody wants to know more, or sooner. Nothing is wrong.
            "cut" -> return true
            // The laptop went away in the middle. Where it went shows with the next try.
            "unsure" -> return false
            "refused" -> { said(Way.REFUSED); return false }
        }
        if (!hasRelay()) { said(gone()); return false }
        return try {
            val online = if (first) collect(3, letter = seal("s", null, m)) else collect(25)
            said(if (online) Way.RELAY else Way.OFFLINE)
            true
        } catch (e: Relay.Refused) {
            said(Way.REFUSED); false
        } catch (e: IOException) {
            said(Way.NO_NETWORK); false
        }
    }

    /** A message that does not belong into the conversation, such as from a slider. Returns the answer if there is one at once. */
    fun quiet(m: JSONObject): JSONObject? {
        val id = m.optString("id")
        direct(id, null, false, m).let { if (it.getString("state") != "unreachable") return it }
        if (hasRelay()) runCatching { collect(0, false, seal(id, null, m)) }.onFailure { Log.w("LinkAgent", "quiet: $it") }
        return null
    }

    fun command(text: String) = quiet(JSONObject().put("t", "do").put("id", UUID.randomUUID().toString())
        .put("at", System.currentTimeMillis() / 1000).put("text", text))

    private val parts = java.util.concurrent.ConcurrentHashMap<String, String>()

    /** A picture of the laptop's screen, from this phone's cache or from the laptop. Slow when away from home. */
    fun picture(name: String, size: Long): File? = synchronized(parts) {
        val f = File(File(context.cacheDir, "pictures").apply { mkdirs() }, name.replace(Regex("[^A-Za-z0-9._-]"), "_"))
        if (f.length() == size) return f
        val new = File(f.path + ".part")
        new.outputStream().use { out ->
            var at = 0L
            while (at < size) {
                val id = UUID.randomUUID().toString()
                val m = JSONObject().put("t", "picture").put("id", id).put("name", name).put("at", at)
                var data = direct(id, null, false, m).optString("data").ifEmpty { null }
                if (data == null && hasRelay()) {
                    collect(5, false, seal(id, null, m))
                    for (i in 0 until 4) { data = parts.remove(id); if (data != null) break; collect(5, false) }
                }
                val b = Packed.unpack(data ?: return null)
                if (b.isEmpty()) return null
                out.write(b)
                at += b.size
            }
        }
        // Old ones go, so that they do not pile up.
        f.parentFile?.listFiles()?.sortedByDescending { it.lastModified() }?.drop(20)?.forEach { it.delete() }
        new.renameTo(f)
        f
    }

    private val looks = java.util.concurrent.ConcurrentHashMap<String, JSONObject>()

    /** Lets the laptop make a new picture of its screen: its name, its size and where the monitors are in it. */
    fun look(): JSONObject {
        val id = UUID.randomUUID().toString()
        val m = JSONObject().put("t", "look").put("id", id)
        val r = direct(id, null, false, m)
        when (r.getString("state")) {
            "done" -> { said(Way.LOCAL); return r.optJSONObject("look") ?: throw IOException(r.optString("msg")) }
            "refused" -> { said(Way.REFUSED); throw IOException(r.getString("msg")) }
        }
        if (!hasRelay()) throw IOException("The laptop is not near right now.")
        collect(5, false, seal(id, null, m))
        for (i in 0 until 5) { looks.remove(id)?.let { return it }; collect(5, false) }
        throw IOException("The laptop did not answer.")
    }

    /** For a broadcast, which only lives as long as its thread works: returns when the command is on its way. */
    fun sendNow(text: String) = now(entry(text))

    private fun now(e: Entry) {
        store.add(e)
        CheckReceiver.at(context, e.until + AFTER)
        runCatching { deliver(e) }.onFailure { store.settle(e.id, false, it.message ?: "$it") }
    }

    /** The same for an answer that was tapped in a notification. */
    fun pickNow(ask: String, n: Int) = talk.lines.mapNotNull { it.ask }.find { it.id == ask }?.let { now(picked(it, n)) }

    /** Sends a command and settles its entry in the history, now or later. */
    fun send(text: String, then: ((Entry) -> Unit)? = null) {
        val now = System.currentTimeMillis()
        // Reminders are understood here, so they can be made without a connection. The laptop gets them when it can.
        val p = Native.ask("parse", "text" to text)
        when (p.getString("state")) {
            "remind" -> {
                reminders.add(p.getJSONObject("r"))
                store.add(Entry(UUID.randomUUID().toString(), text, p.getString("msg"), true, now))
                SyncJob.schedule(context)
                pool.execute { runCatching { sync() }.onFailure { Log.i("LinkAgent", "sync later: $it") } }
                return
            }
            "act" -> {
                val (ok, answer) = Ringing.run(context, p.getString("act"))
                return store.add(Entry(UUID.randomUUID().toString(), text, answer, ok, now))
            }
            // The laptop does these when it is near. Otherwise this phone can do them alone.
            "lists" -> if (talk.way != Way.LOCAL && talk.way != Way.RELAY) {
                val (ok, answer) = Lists.get(context).say(text)
                return store.add(Entry(UUID.randomUUID().toString(), text, answer, ok, now))
            }
            "spot" -> if (talk.way != Way.LOCAL) {
                val e = Entry(UUID.randomUUID().toString(), text, context.getString(R.string.sending), true, now, now + 60_000)
                store.add(e)
                pool.execute {
                    val on = p.getBoolean("on")
                    val wrong = Hotspot.set(context, on)
                    store.settle(e.id, wrong == null, wrong ?: if (on) "The hotspot is on. The laptop joins it if it knows it." else "The hotspot is off.", null)
                }
                return
            }
            "clipboard" -> return start(entry(text).apply { copy = true; this.then = then })
            "ask" -> return store.add(Entry(UUID.randomUUID().toString(), text, p.getString("msg"), false, now))
        }
        start(entry(text).also { it.then = then })
    }

    /** Something said, as a message for the conversation that all devices show. */
    private fun entry(said: String): Entry {
        val now = System.currentTimeMillis()
        val e = Entry(UUID.randomUUID().toString(), said, context.getString(R.string.sending), true, now, now + ttl() * 1000)
        e.msg = JSONObject().put("t", "do").put("id", e.id).put("at", now / 1000).put("text", said).put("chat", true)
        return e
    }

    /** Answers the laptop's question: the number of an option, or null for "no". */
    fun pick(ask: Question, n: Int?) = start(picked(ask, n))

    private fun picked(ask: Question, n: Int?): Entry {
        store.entries().find { it.ask?.optString("id") == ask.id }?.let { it.ask = null; store.save() }
        talk.picked(ask.id, if (n == null) context.getString(R.string.not_now) else ask.options[n])
        return entry("").apply { msg = JSONObject().put("t", "pick").put("id", id).put("ask", ask.id).put("n", n).put("chat", true) }
    }

    fun sendClipboard(text: String) = start(entry(context.getString(R.string.clip_send)).apply {
        msg = JSONObject().put("t", "clip").put("id", id).put("text", text)
    })

    /** The laptop's answer to [id]. Its clipboard goes to this phone's clipboard and is not kept anywhere else. */
    private fun settle(id: String, r: JSONObject): Entry? {
        val ok = r.getBoolean("ok")
        val copy = ok && store.entries().any { it.id == id && it.waiting && it.copy }
        if (copy) context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("LinkAgent", r.getString("msg")))
        return store.settle(id, ok, if (copy) context.getString(R.string.clip_got) else r.getString("msg"), r.optJSONObject("ask"))
    }

    private fun start(e: Entry) {
        store.add(e)
        CheckReceiver.at(context, e.until + AFTER)
        pool.execute { runCatching { deliver(e) }.onFailure { store.settle(e.id, false, it.message ?: "$it") } }
    }

    private fun deliver(e: Entry) {
        var unsure: String? = null
        fun tryDirect(search: Boolean): Boolean {
            val r = direct(e.id, null, search, e.msg)
            when (r.getString("state")) {
                "done" -> {
                    said(Way.LOCAL)
                    settle(e.id, r)
                    // The answer may have been "yes, send that file": see what is ready to be fetched.
                    if (e.msg?.getString("t") == "pick" && r.getBoolean("ok")) direct("", null, false)
                }
                "unreachable" -> return false
                "unsure" -> { unsure = r.getString("msg"); return false }
                else -> { said(Way.REFUSED); store.settle(e.id, false, r.getString("msg")) }
            }
            return true
        }
        if (tryDirect(!hasRelay())) return
        if (!hasRelay()) {
            said(gone())
            store.settle(e.id, false, unsure ?: if (talk.asleep) "Not sent. The laptop is asleep." else "Not sent. The laptop is not reachable.")
            return
        }
        try {
            // The same id: if the direct attempt did arrive, the laptop answers again instead of running it twice.
            val online = collect(if (store.visible) 1 else 20, letter = seal(e.id, null, e.msg))
            said(if (online) Way.RELAY else Way.OFFLINE)
            if (!e.waiting) return
            e.offline = !online
            val time = DateFormat.getTimeFormat(context).format(e.until)
            e.answer = if (online) "Waiting for the laptop's answer…"
            else "The laptop is offline. This runs if it is back by $time, otherwise it expires."
            store.save()
        } catch (x: Relay.Refused) {
            said(Way.REFUSED)
            store.settle(e.id, false, x.message!!)
        } catch (x: Relay.Unsure) {
            // The answer comes with the next mail.
        } catch (x: IOException) {
            // No internet. The laptop may still be near, under a new address or over Bluetooth.
            if (tryDirect(true)) return
            said(Way.NO_NETWORK)
            store.settle(e.id, false, unsure ?: "Not sent. This phone has no connection to the laptop or the relay.")
        }
    }

    /** Tells the laptop that something rings here, as long as [active] says so, and acts on its answers. */
    fun ringing(id: String, name: String, kind: String, snooze: Boolean, active: () -> Boolean) {
        val m = JSONObject().put("t", "ringing").put("id", id).put("name", name).put("kind", kind).put("snooze", snooze).put("pause", store["call_pause"] != "0")
        var told = false
        while (active()) {
            val start = System.currentTimeMillis()
            // Straight to the laptop, the answer is held back until somebody presses a button there.
            val r = direct("", null, !hasRelay(), m)
            if (r.getString("state") == "refused") return
            if (r.getString("state") == "done") r.optJSONObject("act")?.let { Ringing.act(context, it) }
            else if (hasRelay()) runCatching {
                if (!told) collect(0, false, seal("", null, m, NEWS_TTL), NEWS_TTL)
                told = true
                if (active()) collect(25, false)
            }
            // Not in a tight loop when nothing can be reached.
            val took = System.currentTimeMillis() - start
            if (took < 2000) Thread.sleep(2000 - took)
        }
    }

    /** A small message that is worth nothing later: tried once each way. */
    fun news(m: JSONObject) {
        if (direct("", null, false, m).getString("state") == "done" || !hasRelay()) return
        runCatching { collect(0, false, seal("", null, m, NEWS_TTL), NEWS_TTL) }.onFailure { Log.w("LinkAgent", "news: $it") }
    }

    /** Moves one file, whose descriptor belongs to the Rust side from now on. */
    fun move(op: String, m: JSONObject, fd: Int): JSONObject {
        val l = store.laptop ?: run { ParcelFileDescriptor.adoptFd(fd).close(); return JSONObject().put("state", "refused").put("msg", "No laptop is paired.") }
        val r = Native.ask(op, "key" to store.key(), "laptop" to l.getString("laptop"), "to" to roads.ways(), "m" to m, "fd" to fd)
        Log.i("LinkAgent", "$op: ${r.getString("state")}")
        return r
    }

    /** Brings [new] entries of the lists, and gets those of the laptop from number [from] on. Null if it is not near. */
    fun lists(new: org.json.JSONArray, from: Int, answer: Boolean): JSONObject? {
        val r = direct("", null, false, JSONObject().put("t", "lists").put("id", "l").put("items", new).put("from", if (answer) from else Int.MAX_VALUE))
        return r.takeIf { it.optJSONArray("items") != null }
    }

    /** The laptop need not keep what it got of this file so far. */
    fun dropped(id: String) { direct("", null, false, JSONObject().put("t", "drop").put("id", id).put("got", false)) }

    /** What is in a folder of the laptop, or what is wrong. With [deep] every file below it. */
    fun folder(path: String, deep: Boolean = false): Pair<Shelf?, String> {
        val all = ArrayList<Item>()
        while (true) {
            val r = direct("", null, true, JSONObject().put("t", "folder").put("id", "f").put("path", path).put("from", all.size).put("deep", deep))
            val f = r.optJSONObject("folder")
                ?: return null to r.optString("msg").takeIf { r.getString("state") == "done" && it.isNotEmpty() }.let { it ?: context.getString(R.string.files_far) }
            val l = f.getJSONArray("list")
            for (i in 0 until l.length()) l.getJSONObject(i).let { all += Item(it.getString("name"), it.getString("path"), it.optBoolean("dir"), it.optLong("size"), it.optLong("at")) }
            if (!f.getBoolean("more") || l.length() == 0) return Shelf(f.getString("name"), path, f.optString("up").takeIf { f.has("up") && !f.isNull("up") }, all) to ""
        }
    }

    fun show(path: String): String = direct("", null, true, JSONObject().put("t", "show").put("id", "s").put("path", path)).optString("msg").ifEmpty { context.getString(R.string.files_far) }

    /** Gets an offered file into this phone's Download folder. */
    fun fetch(o: JSONObject) = Moves.offered(context, o.getString("id"), o.getString("name"), o.getLong("size"))

    fun decline(o: JSONObject) = pool.execute {
        direct("", null, false, JSONObject().put("t", "drop").put("id", o.getString("id")).put("got", false))
    }

    /** A new picture for the widget on the laptop. Not worth a line in the conversation. */
    fun sendPhoto(from: Uri, name: String) {
        val fd = context.contentResolver.openFileDescriptor(from, "r") ?: throw IOException("That photo cannot be read.")
        val m = JSONObject().put("t", "push").put("id", UUID.randomUUID().toString()).put("name", name).put("size", fd.statSize).put("kind", "photo")
        val r = move("push", m, fd.detachFd())
        if (r.getString("state") != "done") throw IOException(r.optString("msg"))
    }

    /** Sends live sound from [pipe] until either side ends it. Returns what to tell the user, or null if they stopped it here. */
    fun sound(name: String, channels: Int, pipe: ParcelFileDescriptor): String? {
        val fd: Int
        // From detachFd on, the pipe belongs to the Rust side. Until then it is closed here.
        val l = pipe.use {
            // Also learns the laptop's address if it changed.
            val hello = direct("", null, true)
            if (hello.getString("state") == "refused") return hello.getString("msg")
            if (hello.getString("state") != "done" || roads.via == Via.BLUE) return context.getString(R.string.sound_wifi)
            fd = it.detachFd()
            store.laptop!!
        }
        val r = Native.ask("stream", "key" to store.key(), "laptop" to l.getString("laptop"), "to" to roads.ways(), "id" to UUID.randomUUID().toString(), "name" to name, "channels" to channels, "fd" to fd)
        Log.i("LinkAgent", "sound: $r")
        return when (r.getString("state")) {
            "done", "refused" -> r.getString("msg").ifEmpty { null }
            else -> context.getString(R.string.sound_lost)
        }
    }

    /** Whether the laptop is near enough for large things: on the same network or the cable. */
    fun near() = (direct("", null, true).getString("state") == "done" && roads.via != Via.BLUE).also { if (it) Apps.debug(context) }

    /** Plays the laptop's sound into [pipe] until either side ends it. Returns what to tell the user, if anything. */
    fun hear(pipe: ParcelFileDescriptor): String? {
        val fd: Int
        val l = pipe.use {
            if (!near()) return context.getString(R.string.hear_wifi)
            fd = it.detachFd()
            store.laptop!!
        }
        val r = Native.ask("hear", "key" to store.key(), "laptop" to l.getString("laptop"), "to" to roads.ways(), "id" to UUID.randomUUID().toString(), "fd" to fd)
        Log.i("LinkAgent", "hear: $r")
        return when (r.getString("state")) {
            "done", "refused" -> r.getString("msg").ifEmpty { null }
            else -> context.getString(R.string.hear_lost)
        }
    }

    /** Shows the laptop's screen, or with [picture] false is only its mouse, until either side ends it. [ready] gets the app's end of the line. */
    fun view(screen: String, picture: Boolean, ready: (ParcelFileDescriptor) -> Unit): String? {
        val l = store.laptop ?: return "No laptop is connected."
        val there = direct("", null, true).getString("state") == "done"
        if (!there || (picture && roads.via == Via.BLUE)) return context.getString(R.string.view_wifi)
        val (ours, theirs) = ParcelFileDescriptor.createSocketPair().let { it[0] to it[1] }
        ready(ours)
        val r = Native.ask("view", "key" to store.key(), "laptop" to l.getString("laptop"), "to" to roads.ways(), "id" to UUID.randomUUID().toString(), "screen" to screen, "picture" to picture, "fd" to theirs.detachFd())
        Log.i("LinkAgent", "view: $r")
        return r.optString("msg").ifEmpty { null } ?: if (r.getString("state") in setOf("done", "refused")) null else "The connection to the laptop was lost."
    }

    /** Sends [m] if the laptop is near, and says whether it arrived. */
    fun near(m: JSONObject): Boolean = direct("", null, false, m).let { it.getString("state") == "done" && it.optBoolean("ok", true) }.also { if (it) Apps.debug(context) }

    /** The laptop lets itself be found over Bluetooth for a moment. Returns its address there, or false and what is wrong. */
    fun blue(): Pair<Boolean, String> = direct("", null, true, JSONObject().put("t", "blue").put("id", "b")).let {
        if (it.getString("state") == "done") it.optBoolean("ok") to it.optString("msg")
        else false to "The laptop did not answer. For this it has to be near once, on the same Wi-Fi or the cable."
    }

    /** Plays this phone's sound on the laptop over Bluetooth, or ends that. Returns what is wrong, or null. */
    fun tune(on: Boolean): String? {
        val name = runCatching { Near.get(context).blue.adapter?.name }.getOrNull().orEmpty()
        val r = direct("", null, true, JSONObject().put("t", "tune").put("id", "t").put("on", on).put("name", name))
        return when {
            r.getString("state") != "done" -> context.getString(R.string.files_far)
            r.optBoolean("ok") -> null
            else -> r.optString("msg")
        }
    }

    /** Fetches mail, acts on it, and settles commands that ran out of time. Returns whether the laptop is online. */
    fun collect(wait: Int, settle: Boolean = true, letter: String? = null, ttl: Long = ttl()): Boolean {
        val asked = System.currentTimeMillis()
        val mail = relay.exchange(letter, ttl, wait)
        for (m in mail.messages) when (m.getString("t")) {
            "reminders" -> reminders.update(m)
            "act" -> Ringing.act(context, m)
            "dismiss" -> reminders.dismissed(m.getString("rid"), m.getLong("due"))
            "chat" -> talk.take(m.getJSONObject("news"), m.getString("id").isNotEmpty())
            "part" -> parts[m.getString("id")] = m.getString("data")
            "look" -> looks[m.getString("id")] = m
            "result" -> if (!reminders.settled(m.getString("id"), m.getBoolean("ok"))) {
                // A repeated or very late answer finds nothing left to settle.
                val asked = store.entries().find { it.id == m.getString("id") }
                settle(m.getString("id"), m)?.let {
                    // What belongs to the conversation is told by Talk.
                    if (!store.visible && asked?.msg?.optBoolean("chat") != true && asked?.copy == true) Notes.show(context, it.id, it.said, it.answer)
                }
            }
            "pong" -> store.laptop?.let { l ->
                status = m.optString("status")
                store.laptop = l.put("addrs", m.getJSONArray("addrs")).put("port", m.getInt("port"))
                    .put("name", m.getString("name")).put("relay", m.optJSONObject("relay"))
            }
            "notice" -> if (store.firstTime(m.getString("id"))) {
                store.add(Entry(m.getString("id"), "", "${m.getString("title")}\n${m.getString("text")}", true, System.currentTimeMillis()))
                Notes.show(context, m.getString("id"), m.getString("title"), m.getString("text"))
            }
        }
        if (settle) {
            // The mailbox was empty after the deadline, so no answer is on its way.
            for (e in store.entries()) if (e.waiting && asked > e.until + AFTER / 2) {
                val text = if (e.offline) "Expired. The laptop was offline, so this did not run."
                else "No answer from the laptop in time. This probably did not run."
                store.settle(e.id, false, text)?.let { if (!store.visible) Notes.show(context, it.id, it.said, it.answer) }
            }
        }
        // Seen online before the deadline: from then on "it was offline" would be a guess.
        if (mail.online) for (e in store.entries()) if (e.waiting && asked < e.until) e.offline = false
        return mail.online
    }

    companion object {
        /** Leaves the laptop a moment to answer a command that arrived in its last second. */
        private const val AFTER = 10_000L
        /** Changes to reminders may wait a day in the relay (seconds). */
        private const val SYNC_TTL = 86_400L
        private const val NEWS_TTL = 100L
        val pool: ExecutorService = Executors.newCachedThreadPool()
        @Volatile private var it: Laptop? = null
        fun get(c: Context): Laptop = it ?: synchronized(this) { it ?: Laptop(c.applicationContext).also { l -> it = l } }
    }
}
