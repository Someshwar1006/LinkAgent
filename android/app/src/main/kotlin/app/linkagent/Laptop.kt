package app.linkagent

import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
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
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

enum class Way { LOCAL, RELAY, OFFLINE, NO_RELAY, NO_NETWORK, REFUSED }

/**
 * Talks to the laptop: directly on the same Wi-Fi, otherwise through the relay.
 * Nothing stays open in the background, so it does not drain the battery.
 */
class Laptop private constructor(private val context: Context) {
    private val store = Store.get(context)
    private val relay = Relay(store)
    private val reminders = Reminders.get(context)

    /** Set by the screen while it is visible: told how the laptop was last reached. */
    @Volatile var reached: ((Way) -> Unit)? = null

    /** Set by the screen while it is visible: told about a file the laptop offers {id, name, size}. */
    @Volatile var offered: ((JSONObject) -> Unit)? = null

    /** Battery, volume and what is playing, when the laptop last said so. */
    @Volatile var status = ""
        private set

    private fun hasRelay() = store.laptop?.optJSONObject("relay") != null
    private fun said(w: Way) = w.also {
        reached?.invoke(it)
        // A phone that was locked out, perhaps because it was lost, must not go on showing reminders.
        if (w == Way.REFUSED) reminders.clear()
    }

    /** Pairs from the text of a QR code. Returns an error message, or null when paired. */
    fun pair(code: String, phoneName: String): String? {
        val c = Native.ask("code", "code" to code)
        if (c.getString("state") != "done") return c.getString("msg")
        val key = store.key()
        var r = Native.ask("pair", "code" to code, "key" to key, "name" to phoneName)
        if (r.getString("state") == "unreachable") {
            find(c.getString("id"))?.let { (addr, port) ->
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
                store.laptop = c
                null
            }
            "unreachable" -> "The laptop did not answer. Check that both are on the same Wi-Fi and that the laptop's firewall allows port ${c.getInt("port")}."
            else -> r.getString("msg")
        }
    }

    private fun onLocalNetwork(): Boolean {
        val m = context.getSystemService(ConnectivityManager::class.java)
        val c = m.getNetworkCapabilities(m.activeNetwork) ?: return false
        return c.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || c.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)
    }

    /** Straight to the laptop. "unreachable" means nothing was sent. [search] also looks for a new address. */
    private fun direct(id: String, text: String?, search: Boolean, msg: JSONObject? = null): JSONObject {
        val l = store.laptop ?: return JSONObject().put("state", "refused").put("msg", "No laptop is paired.")
        fun send(addrs: JSONArray, port: Int) = Native.ask(
            "ask", "key" to store.key(), "laptop" to l.getString("laptop"), "addrs" to addrs, "port" to port,
            "id" to id, "at" to System.currentTimeMillis() / 1000, "text" to text, "msg" to msg,
        )
        var r = send(l.getJSONArray("addrs"), l.getInt("port"))
        if (r.getString("state") == "unreachable" && search) {
            val (addr, port) = find(l.getString("id")) ?: return r
            r = send(JSONArray().put(addr), port)
            if (r.getString("state") == "done") store.laptop = l.put("addrs", JSONArray().put(addr)).put("port", port)
        }
        if (r.getString("state") == "done" && r.has("name")) {
            store.laptop = l.put("relay", r.optJSONObject("relay")).put("name", r.getString("name"))
            status = r.optString("status")
            r.optJSONArray("offers")?.let { a ->
                for (i in 0 until a.length()) a.getJSONObject(i).let { if (it.getBoolean("ready")) fetch(it) else offered?.invoke(it) }
            }
        }
        return r
    }

    /** How the laptop can be reached right now. */
    fun check(): Way {
        val local = onLocalNetwork()
        if (local) {
            val r = direct("", null, !hasRelay())
            when (r.getString("state")) {
                "done" -> return said(Way.LOCAL).also {
                    runCatching { if (hasRelay()) collect(0, false) }
                    runCatching { sync(true) }
                }
                "refused" -> return said(Way.REFUSED)
            }
        }
        if (!hasRelay()) return said(Way.NO_RELAY)
        // On Wi-Fi also ask for the laptop's current address, so the direct way works again next time.
        return try {
            said(if (collect(0, letter = if (local) seal("", null) else null)) Way.RELAY else Way.OFFLINE).also { runCatching { sync() } }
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
        if (onLocalNetwork()) {
            // On this Wi-Fi the answer to each change comes back at once, and the new list right after.
            for ((id, m) in todo + ("" to ask)) {
                val r = direct(id, null, !hasRelay() && id == todo.firstOrNull()?.first, m)
                when (r.getString("state")) {
                    "done" -> r.optJSONObject("reminders")?.let(reminders::update) ?: reminders.settled(id, r.getBoolean("ok"))
                    "refused" -> { said(Way.REFUSED); return }
                    else -> break
                }
                if (m === ask) return
            }
        }
        if (!hasRelay()) throw IOException("The laptop is not on this network.")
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
            "clipboard" -> return start(entry(text).apply { copy = true; this.then = then })
            "ask" -> return store.add(Entry(UUID.randomUUID().toString(), text, p.getString("msg"), false, now))
        }
        start(entry(text).also { it.then = then })
    }

    private fun entry(said: String): Entry {
        val now = System.currentTimeMillis()
        return Entry(UUID.randomUUID().toString(), said, context.getString(R.string.sending), true, now, now + ttl() * 1000)
    }

    /** Answers the laptop's question in [e]: the number of an option, or null for "no". */
    fun pick(e: Entry, n: Int?) {
        val ask = e.ask ?: return
        e.ask = null
        store.save()
        val options = ask.getJSONArray("options")
        val said = if (n == null) context.getString(R.string.no) else options.getString(n)
        start(entry(said).apply { msg = JSONObject().put("t", "pick").put("id", id).put("ask", ask.getString("id")).put("n", n) })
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
            val r = direct(e.id, e.said.takeIf { e.msg == null }, search, e.msg)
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
        val local = onLocalNetwork()
        if (local && tryDirect(!hasRelay())) return
        if (!hasRelay()) {
            said(Way.NO_RELAY)
            store.settle(e.id, false, unsure ?: "Not sent. The laptop is not reachable.")
            return
        }
        try {
            // The same id: if the direct attempt did arrive, the laptop answers again instead of running it twice.
            val online = collect(20, letter = seal(e.id, e.said, e.msg))
            said(if (online) Way.RELAY else Way.OFFLINE)
            if (!e.waiting) return
            e.offline = !online
            val time = DateFormat.getTimeFormat(context).format(e.until)
            e.answer = if (online) "Waiting for the laptop's answer…"
            else "The laptop is offline. This runs if it is back by $time, otherwise it expires."
            store.save()
            follow()
        } catch (x: Relay.Refused) {
            said(Way.REFUSED)
            store.settle(e.id, false, x.message!!)
        } catch (x: Relay.Unsure) {
            follow()
        } catch (x: IOException) {
            // No internet. The laptop may still be on this Wi-Fi under a new address.
            if (local && tryDirect(true)) return
            said(Way.NO_NETWORK)
            store.settle(e.id, false, unsure ?: "Not sent. This phone has no connection to the laptop or the relay.")
        }
    }

    /** Tells the laptop that something rings here, as long as [active] says so, and acts on its answers. */
    fun ringing(id: String, name: String, kind: String, snooze: Boolean, active: () -> Boolean) {
        val m = JSONObject().put("t", "ringing").put("id", id).put("name", name).put("kind", kind).put("snooze", snooze)
        var told = false
        while (active()) {
            val start = System.currentTimeMillis()
            // Straight to the laptop, the answer is held back until somebody presses a button there.
            val r = if (onLocalNetwork()) direct("", null, !hasRelay(), m) else null
            if (r?.getString("state") == "refused") return
            if (r?.getString("state") == "done") r.optJSONObject("act")?.let { Ringing.act(context, it) }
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
        val r = if (onLocalNetwork()) direct("", null, false, m) else null
        if (r?.getString("state") == "done" || !hasRelay()) return
        runCatching { collect(0, false, seal("", null, m, NEWS_TTL), NEWS_TTL) }.onFailure { Log.w("LinkAgent", "news: $it") }
    }

    private val fetching = Collections.synchronizedSet(HashSet<String>())

    /** A file operation on the laptop's current address, off the main thread. Files never go through the relay. */
    private fun file(op: String, vararg more: Pair<String, Any?>): JSONObject {
        val l = store.laptop ?: throw IOException("No laptop is paired.")
        if (!onLocalNetwork()) throw IOException("Files need the same Wi-Fi as the laptop.")
        val r = Native.ask(op, "key" to store.key(), "laptop" to l.getString("laptop"), "addrs" to l.getJSONArray("addrs"),
            "port" to l.getInt("port"), *more)
        if (r.getString("state") != "done") throw IOException(r.getString("msg"))
        return r
    }

    private fun transfer(said: String, job: (File) -> String) {
        val e = entry(said)
        store.add(e)
        pool.execute {
            val tmp = File.createTempFile("file", null, context.cacheDir)
            try {
                store.settle(e.id, true, job(tmp))
            } catch (x: Exception) {
                store.settle(e.id, false, x.message ?: "$x")
            } finally {
                tmp.delete()
            }
        }
    }

    /** Gets an offered file and puts it into this phone's Download folder. */
    fun fetch(o: JSONObject) {
        val id = o.getString("id")
        if (!fetching.add(id)) return
        val name = o.getString("name")
        transfer(context.getString(R.string.file_get, name)) { tmp ->
            try {
                file("get", "id" to id, "size" to o.getLong("size"), "path" to tmp.path)
                val v = ContentValues().apply {
                    put(MediaStore.Downloads.DISPLAY_NAME, name)
                    put(MediaStore.Downloads.IS_PENDING, 1)
                }
                val r = context.contentResolver
                val to = r.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v) ?: throw IOException("This phone could not save the file.")
                try {
                    r.openOutputStream(to)!!.use { out -> tmp.inputStream().use { it.copyTo(out) } }
                    r.update(to, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
                } catch (x: Exception) {
                    r.delete(to, null, null)
                    throw x
                }
                context.getString(R.string.file_saved)
            } finally {
                fetching.remove(id)
            }
        }
    }

    fun decline(o: JSONObject) = pool.execute {
        direct("", null, false, JSONObject().put("t", "drop").put("id", o.getString("id")).put("got", false))
    }

    fun sendFile(from: Uri, name: String) = transfer(context.getString(R.string.file_send, name)) { tmp ->
        val input = context.contentResolver.openInputStream(from) ?: throw IOException("That file cannot be read.")
        input.use { i ->
            tmp.outputStream().use { o ->
                val b = ByteArray(64 * 1024)
                var n = 0L
                while (true) {
                    val k = i.read(b)
                    if (k < 0) break
                    n += k
                    // Checked here too: not every app says how big its file is.
                    if (n > MAX_FILE) throw IOException(context.getString(R.string.file_big))
                    o.write(b, 0, k)
                }
            }
        }
        file("put", "id" to UUID.randomUUID().toString(), "name" to name, "path" to tmp.path).getString("msg")
    }

    /** Sends live sound from [pipe] until either side ends it. Returns what to tell the user, or null if they stopped it here. */
    fun sound(name: String, channels: Int, pipe: ParcelFileDescriptor): String? {
        val fd: Int
        // From detachFd on, the pipe belongs to the Rust side. Until then it is closed here.
        val l = pipe.use {
            if (!onLocalNetwork()) return context.getString(R.string.sound_wifi)
            // Also learns the laptop's address if it changed.
            val hello = direct("", null, true)
            if (hello.getString("state") == "refused") return hello.getString("msg")
            if (hello.getString("state") != "done") return context.getString(R.string.sound_wifi)
            fd = it.detachFd()
            store.laptop!!
        }
        val r = Native.ask("stream", "key" to store.key(), "laptop" to l.getString("laptop"), "addrs" to l.getJSONArray("addrs"),
            "port" to l.getInt("port"), "id" to UUID.randomUUID().toString(), "name" to name, "channels" to channels, "fd" to fd)
        Log.i("LinkAgent", "sound: $r")
        return when (r.getString("state")) {
            "done", "refused" -> r.getString("msg").ifEmpty { null }
            else -> context.getString(R.string.sound_lost)
        }
    }

    private val following = AtomicBoolean()

    /** Waits for answers while the screen is visible. In the background a push does this. */
    fun follow() {
        if (!following.compareAndSet(false, true)) return
        pool.execute {
            try {
                while (store.changed != null && store.entries().any { it.waiting }) {
                    val start = System.currentTimeMillis()
                    val left = store.entries().filter { it.waiting }.minOf { it.until } + AFTER - start
                    try {
                        said(if (collect((left / 1000).coerceIn(1, 25).toInt())) Way.RELAY else Way.OFFLINE)
                    } catch (e: Relay.Refused) {
                        said(Way.REFUSED)
                        break
                    } catch (e: IOException) {
                        said(Way.NO_NETWORK)
                        Thread.sleep(5000)
                    }
                    if (System.currentTimeMillis() - start < 1000) Thread.sleep(1000)
                }
            } finally {
                following.set(false)
            }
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
            "result" -> if (!reminders.settled(m.getString("id"), m.getBoolean("ok"))) {
                // A repeated or very late answer finds nothing left to settle.
                settle(m.getString("id"), m)?.let {
                    if (store.changed == null) Notes.show(context, it.id, it.said, it.answer)
                }
            }
            "pong" -> store.laptop?.let { l ->
                status = m.optString("status")
                store.laptop = l.put("addrs", m.getJSONArray("addrs")).put("port", m.getInt("port"))
                    .put("name", m.getString("name")).put("relay", m.optJSONObject("relay"))
            }
            "notice" -> if (store.firstTime(m.getString("id"))) {
                store.add(Entry(m.getString("id"), m.getString("title"), m.getString("text"), true, System.currentTimeMillis()))
                Notes.show(context, m.getString("id"), m.getString("title"), m.getString("text"))
            }
        }
        if (settle) {
            // The mailbox was empty after the deadline, so no answer is on its way.
            for (e in store.entries()) if (e.waiting && asked > e.until + AFTER / 2) {
                val text = if (e.offline) "Expired. The laptop was offline, so this did not run."
                else "No answer from the laptop in time. This probably did not run."
                store.settle(e.id, false, text)?.let { if (store.changed == null) Notes.show(context, it.id, it.said, it.answer) }
            }
        }
        // Seen online before the deadline: from then on "it was offline" would be a guess.
        if (mail.online) for (e in store.entries()) if (e.waiting && asked < e.until) e.offline = false
        return mail.online
    }

    /** Looks for the laptop on the local network (mDNS) when its address changed. */
    private fun find(id: String): Pair<String, Int>? {
        val nsd = context.getSystemService(NsdManager::class.java)
        val done = CountDownLatch(1)
        var found: Pair<String, Int>? = null
        val resolver = object : NsdManager.ResolveListener {
            override fun onResolveFailed(s: NsdServiceInfo, e: Int) = done.countDown()
            override fun onServiceResolved(s: NsdServiceInfo) {
                @Suppress("DEPRECATION") // the replacement needs Android 14
                s.host?.hostAddress?.let { found = it to s.port }
                done.countDown()
            }
        }
        val listener = object : NsdManager.DiscoveryListener {
            private var asked = false
            override fun onServiceFound(s: NsdServiceInfo) {
                if (asked || s.serviceName != "LinkAgent-$id") return
                asked = true
                @Suppress("DEPRECATION")
                nsd.resolveService(s, resolver)
            }
            override fun onStartDiscoveryFailed(t: String, e: Int) = done.countDown()
            override fun onStopDiscoveryFailed(t: String, e: Int) {}
            override fun onDiscoveryStarted(t: String) {}
            override fun onDiscoveryStopped(t: String) {}
            override fun onServiceLost(s: NsdServiceInfo) {}
        }
        nsd.discoverServices("_linkagent._tcp", NsdManager.PROTOCOL_DNS_SD, listener)
        done.await(4, TimeUnit.SECONDS)
        runCatching { nsd.stopServiceDiscovery(listener) }
        return found
    }

    companion object {
        /** Leaves the laptop a moment to answer a command that arrived in its last second. */
        private const val AFTER = 10_000L
        /** Changes to reminders may wait a day in the relay (seconds). */
        private const val SYNC_TTL = 86_400L
        private const val NEWS_TTL = 100L
        const val MAX_FILE = 25L * 1024 * 1024
        val pool: ExecutorService = Executors.newCachedThreadPool()
        @Volatile private var it: Laptop? = null
        fun get(c: Context): Laptop = it ?: synchronized(this) { it ?: Laptop(c.applicationContext).also { l -> it = l } }
    }
}
