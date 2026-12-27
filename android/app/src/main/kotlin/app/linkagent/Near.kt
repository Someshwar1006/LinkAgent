package app.linkagent

import android.Manifest
import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothSocket
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import androidx.compose.ui.graphics.toArgb
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

enum class Via { WIFI, CABLE, BLUE }

/** The ways to a laptop that is near: the same network, the cable, Bluetooth. What worked last is tried first. */
class Near private constructor(private val c: Context) {
    private class To(val at: String, val net: Long, val via: Via)
    private class Net(val address: Int, val length: Int, val handle: Long) {
        fun has(ip: Int) = length in 1..32 && (ip xor address) ushr (32 - length) == 0
    }

    private val store = Store.get(c)
    private val net = c.getSystemService(ConnectivityManager::class.java)
    val blue = Blue(c)

    @Volatile private var good: String? = null
    /** Where the laptop just said it is, or was found. */
    @Volatile private var hint: String? = null
    @Volatile private var known = emptyMap<String, Via>()
    /** How the laptop was reached last. */
    @Volatile var via: Via? = null
        private set

    private fun num(ip: String): Int? = ip.split(".").takeIf { it.size == 4 }?.fold(0) { n, p -> (n shl 8) or (p.toIntOrNull()?.takeIf { it in 0..255 } ?: return null) }

    @Volatile private var nets: Pair<Long, List<Net>>? = null

    /** The local networks of this phone, also its own hotspot and a USB connection that shares the internet. Never mobile data. */
    private fun networks(): List<Net> {
        val now = SystemClock.elapsedRealtime()
        // Asked for with every message, so not looked up each time.
        nets?.let { (at, l) -> if (now - at < 5000) return l }
        return read().also { nets = now to it }
    }

    private fun read(): List<Net> = runCatching {
        val names = HashMap<String, Long>()
        @Suppress("DEPRECATION") // The replacement only tells of changes.
        for (n in net.allNetworks) {
            val name = net.getLinkProperties(n)?.interfaceName ?: continue
            val k = net.getNetworkCapabilities(n) ?: continue
            val local = !k.hasTransport(NetworkCapabilities.TRANSPORT_VPN) && LOCAL.any(k::hasTransport)
            names[name] = if (local) n.networkHandle else -1L
        }
        NetworkInterface.getNetworkInterfaces().toList()
            .filter { i -> i.isUp && !i.isLoopback && !i.isPointToPoint && names[i.name] != -1L && NOT_LOCAL.none { i.name.startsWith(it) } }
            .flatMap { i ->
                i.interfaceAddresses.filter { a -> a.address.let { it is Inet4Address && (it.isSiteLocalAddress || it.isLinkLocalAddress) } }
                    .map { Net(num(it.address.hostAddress!!) ?: 0, it.networkPrefixLength.toInt(), names[i.name] ?: 0L) }
            }
    }.onFailure { Log.w("LinkAgent", "networks: $it") }.getOrDefault(emptyList())

    /** This phone is on some local network. */
    fun any() = networks().isNotEmpty()

    /** This phone is on the network where the laptop was last. */
    fun home(): Boolean {
        val ip = store.laptop?.optJSONArray("addrs")?.optString(0)?.let(::num) ?: return false
        return networks().any { it.has(ip) }
    }

    /** Every way that may lead to the laptop, the best one first. */
    fun ways(): JSONArray {
        val l = store.laptop ?: return JSONArray()
        val port = l.getInt("port")
        val nets = networks()
        val out = ArrayList<To>()
        if (nets.isNotEmpty()) {
            val addrs = l.getJSONArray("addrs").let { a -> List(a.length()) { "${a.getString(it)}:$port" } }
            for (at in (listOfNotNull(hint) + addrs).distinct()) {
                val ip = num(at.substringBefore(":")) ?: continue
                val n = nets.find { it.has(ip) }
                out += To(at, (n ?: nets.first()).handle, Via.WIFI)
            }
        }
        // The laptop puts itself here while the cable is in and USB debugging is on.
        out += To("127.0.0.1:$port", 0, Via.CABLE)
        blue.door?.let { out += To("127.0.0.1:$it", 0, Via.BLUE) }
        out.sortBy { if (it.at == good) 0 else 1 }
        known = out.associate { it.at to it.via }
        return JSONArray(out.map { JSONObject().put("at", it.at).put("net", it.net) })
    }

    /** The laptop answered at [at]. */
    fun took(at: String) {
        val v = known[at] ?: return
        good = at
        via = v
        if (v != Via.WIFI) return
        blue.rest()
        val (ip, port) = at.split(":")
        val l = store.laptop ?: return
        if (l.getInt("port") != port.toInt() || l.getJSONArray("addrs").optString(0) != ip)
            store.laptop = l.put("addrs", JSONArray().put(ip)).put("port", port.toInt())
        if (hint == at) hint = null
    }

    /** Networks came or went, or something else changed: everything is worth a new try. */
    fun moved() { good = null; nets = null; searched = 0; blue.again() }

    /** A word on the door: the laptop is back, or somewhere else. Who is there is proven when connecting. */
    fun knocked(word: String, from: String) {
        val w = word.trim().split(" ")
        val port = w.getOrNull(2)?.toIntOrNull()
        if (w[0] != KNOCK || w.getOrNull(1) != store.laptop?.optString("id") || port == null || port !in 1..65535) return
        hint = "$from:$port"
        good = hint
        Talk.get(c).poke()
    }

    private val searching = Any()
    @Volatile private var searched = 0L
    private var last = false

    /** Looks for the laptop in all ways that take a while, and says whether one was found. */
    fun search(): Boolean = synchronized(searching) {
        // Several messages may wait for the same search.
        if (searched != 0L && SystemClock.elapsedRealtime() - searched < 4000) return last
        val id = store.laptop?.optString("id") ?: return false
        val done = CountDownLatch(2)
        val found = AtomicBoolean()
        fun way(f: () -> Boolean) = Laptop.pool.execute {
            if (runCatching(f).onFailure { Log.w("LinkAgent", "search: $it") }.getOrDefault(false)) {
                // The other way need not end first. If it finds the laptop later, that is worth a new try.
                if (!found.getAndSet(true)) done.countDown()
                if (searched != 0L) Talk.get(c).poke()
            }
            done.countDown()
        }
        searched = 0
        way { any() && look(id)?.let { hint = "${it.first}:${it.second}"; true } == true }
        way { blue.reach() }
        done.await(12, TimeUnit.SECONDS)
        last = found.get()
        searched = SystemClock.elapsedRealtime()
        last
    }

    /** Asks the network for the laptop (mDNS). */
    private fun look(id: String): Pair<String, Int>? {
        val nsd = c.getSystemService(NsdManager::class.java)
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

    /** For pairing, when the address in the code does not answer. */
    fun find(id: String) = look(id)

    companion object {
        private const val KNOCK = "LinkAgent1"
        private val LOCAL = listOf(NetworkCapabilities.TRANSPORT_WIFI, NetworkCapabilities.TRANSPORT_ETHERNET, NetworkCapabilities.TRANSPORT_BLUETOOTH)
        /** Names of mobile, VPN and pretended interfaces, in case Android does not list them. */
        private val NOT_LOCAL = listOf("rmnet", "ccmni", "pdp", "tun", "ppp", "dummy", "v4-", "ipsec", "clat")
        @Volatile private var it: Near? = null
        fun get(c: Context): Near = it ?: synchronized(this) { it ?: Near(c.applicationContext).also { n -> it = n } }
    }
}

/**
 * One Bluetooth link to the laptop, for when the two share no network. It carries many connections, each piece with the
 * connection's number and a length before it, as in agent/src/blue.rs. The connections are the same encrypted ones as on
 * the network: they go in at a port that only this phone can reach.
 */
@SuppressLint("MissingPermission") // [ready] checks it
class Blue(private val c: Context) {
    /** Where this phone's own connections go in, while the link is up. */
    @Volatile var door: Int? = null
        private set
    private var link: BluetoothSocket? = null
    private var next = 0L
    private var pause = FIRST

    val allowed get() = Build.VERSION.SDK_INT < 31 || c.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED
    val adapter: BluetoothAdapter? get() = c.getSystemService(BluetoothManager::class.java)?.adapter

    /** The laptop as a Bluetooth device, once it said its address. */
    fun device(): BluetoothDevice? = runCatching {
        val a = Store.get(c)["blue"]?.takeIf(BluetoothAdapter::checkBluetoothAddress) ?: return null
        adapter?.getRemoteDevice(a)
    }.getOrNull()

    val paired get() = allowed && runCatching { device()?.bondState == BluetoothDevice.BOND_BONDED }.getOrDefault(false)

    val pairing get() = allowed && runCatching { device()?.bondState == BluetoothDevice.BOND_BONDING }.getOrDefault(false)

    fun again() = synchronized(this) { next = 0; pause = FIRST }

    /** Connects, unless that failed a moment ago: out of reach, every try costs a little battery. */
    fun reach(): Boolean = synchronized(this) {
        if (door != null) return true
        val now = SystemClock.elapsedRealtime()
        if (now < next || !paired || adapter?.isEnabled != true) return false
        val s = device()!!.createInsecureRfcommSocketToServiceRecord(SERVICE)
        try {
            s.connect()
        } catch (e: IOException) {
            runCatching { s.close() }
            next = SystemClock.elapsedRealtime() + pause
            pause = (pause * 2).coerceAtMost(LONGEST)
            Log.i("LinkAgent", "bluetooth: ${e.message}")
            return false
        }
        pause = FIRST
        carry(s)
        Log.i("LinkAgent", "bluetooth: connected")
        return true
    }

    /** Not needed while there is a better way. */
    fun rest() { link?.let { runCatching { it.close() } } }

    private fun carry(s: BluetoothSocket) {
        val server = ServerSocket(0, 16, InetAddress.getLoopbackAddress())
        val out = DataOutputStream(s.outputStream)
        val open = ConcurrentHashMap<Int, Socket>()
        fun piece(n: Int, b: ByteArray, len: Int) {
            // In one go, or each part would travel on its own.
            val p = ByteArray(3 + len)
            p[0] = n.toByte(); p[1] = (len shr 8).toByte(); p[2] = len.toByte()
            b.copyInto(p, 3, 0, len)
            synchronized(out) { out.write(p); out.flush() }
        }
        fun end() {
            if (link === s) { door = null; link = null }
            runCatching { server.close() }
            runCatching { s.close() }
            open.values.forEach { runCatching { it.close() } }
        }
        link = s
        door = server.localPort
        thread(name = "blue in", isDaemon = true) {
            try {
                val i = DataInputStream(BufferedInputStream(s.inputStream, 16 * 1024))
                while (true) {
                    val n = i.readUnsignedByte()
                    val b = ByteArray(i.readUnsignedShort())
                    i.readFully(b)
                    if (b.isEmpty()) open.remove(n)?.close()
                    else open[n]?.let { t -> runCatching { t.getOutputStream().write(b) }.onFailure { open.remove(n)?.close() } }
                }
            } catch (e: IOException) {
                Log.i("LinkAgent", "bluetooth: over, ${e.message}")
            } finally {
                end()
                Talk.get(c).poke()
            }
        }
        thread(name = "blue door", isDaemon = true) {
            var n = 0
            try {
                while (true) {
                    val t = server.accept()
                    t.tcpNoDelay = true
                    do n = n % 250 + 1 while (open.containsKey(n))
                    val me = n
                    open[me] = t
                    thread(name = "blue $me", isDaemon = true) {
                        val b = ByteArray(4096)
                        try {
                            while (true) { val k = t.getInputStream().read(b); if (k <= 0) break; piece(me, b, k) }
                        } catch (e: IOException) {
                            // The same as an end.
                        }
                        // Only told if the laptop did not end it first.
                        if (open.remove(me, t)) runCatching { piece(me, b, 0) }
                        runCatching { t.close() }
                    }
                }
            } catch (e: IOException) {
                end()
            }
        }
    }

    companion object {
        val SERVICE: UUID = UUID.fromString("6c1f7a52-3b0e-4d8e-9d54-6c696e6b6167")
        private const val FIRST = 10_000L
        private const val LONGEST = 600_000L
    }
}

/**
 * Keeps the line to the laptop while the app is closed and the phone is in a pocket. It sleeps until the laptop has
 * something to say. Android only lets an app do this while a quiet notification shows it.
 */
class LinkService : Service() {
    private lateinit var near: Near
    private lateinit var talk: Talk
    private var socket: DatagramSocket? = null

    override fun onBind(i: Intent?) = null

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        near = Near.get(this)
        talk = Talk.get(this)
        val placed = runCatching { startForeground(ID, note(this), type()) }
            .onFailure { Log.w("LinkAgent", "link: $it") }.isSuccess
        if (!placed || !wanted(this)) { stopSelf(); return START_NOT_STICKY }
        if (!on) begin()
        awake(this)
        talk.poke()
        return START_STICKY
    }

    /** To hear "yeah" in the car with the phone in a pocket, Android wants this said while the app is open. Nothing listens until then. */
    private fun type(): Int {
        ear = Drive.hears(this) && (ear || Store.get(this).visible)
        return ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE or if (ear) ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE else 0
    }

    private fun begin() {
        on = true
        socket = runCatching { DatagramSocket() }.getOrNull()?.also { s ->
            door = s.localPort
            thread(name = "door", isDaemon = true) {
                val b = ByteArray(200)
                var last = 0L
                while (!s.isClosed) {
                    val p = DatagramPacket(b, b.size)
                    if (runCatching { s.receive(p) }.isFailure) break
                    val now = SystemClock.elapsedRealtime()
                    // Whoever knocks a lot is not heard more often for it.
                    if (now - last < 400) continue
                    last = now
                    awake(this)
                    near.knocked(String(p.data, 0, p.length), p.address.hostAddress ?: continue)
                }
            }
        }
        val any = NetworkRequest.Builder().clearCapabilities().addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET).build()
        getSystemService(ConnectivityManager::class.java).registerNetworkCallback(any, networks)
        val f = IntentFilter().apply {
            for (a in listOf(Intent.ACTION_SCREEN_ON, Intent.ACTION_SCREEN_OFF, Intent.ACTION_USER_PRESENT, Intent.ACTION_POWER_CONNECTED, Intent.ACTION_POWER_DISCONNECTED,
                BluetoothAdapter.ACTION_STATE_CHANGED, BluetoothDevice.ACTION_ACL_CONNECTED, "android.hardware.usb.action.USB_STATE")) addAction(a)
        }
        // Only Android itself sends these.
        registerReceiver(events, f)
        registerReceiver(Hotspot.changes, Hotspot.filter)
        Hotspot.guard(this)
    }

    private val networks = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(n: Network) = changed()
        override fun onLost(n: Network) = changed()
        private var links = HashMap<Network, String>()
        override fun onLinkPropertiesChanged(n: Network, l: LinkProperties) {
            val is_ = l.linkAddresses.joinToString()
            if (links.put(n, is_) != is_) changed()
        }
        private fun changed() { awake(this@LinkService); near.moved(); talk.poke() }
    }

    private val events = object : BroadcastReceiver() {
        private var usb = false
        override fun onReceive(c: Context, i: Intent) {
            when (i.action) {
                // While the screen was off the laptop only said what mattered at once.
                Intent.ACTION_SCREEN_ON -> if (talk.calm || !talk.here) talk.poke()
                // The laptop may be waiting for this to show an app.
                Intent.ACTION_USER_PRESENT -> talk.poke()
                Intent.ACTION_SCREEN_OFF -> {}
                Intent.ACTION_POWER_CONNECTED, Intent.ACTION_POWER_DISCONNECTED -> talk.poke()
                "android.hardware.usb.action.USB_STATE" -> {
                    val now = i.getBooleanExtra("connected", false)
                    if (now != usb && !talk.here) { near.moved(); talk.poke() }
                    usb = now
                }
                else -> if (!talk.here) { near.blue.again(); talk.poke() }
            }
        }
    }

    override fun onDestroy() {
        if (on) {
            on = false
            ear = false
            door = null
            socket?.close()
            runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(networks) }
            runCatching { unregisterReceiver(events) }
            runCatching { unregisterReceiver(Hotspot.changes) }
        }
    }

    companion object {
        private const val ID = 9
        @Volatile var on = false
            private set
        @Volatile private var ear = false
        /** Where the laptop can knock. */
        @Volatile var door: Int? = null
            private set

        fun wanted(c: Context) = Store.get(c).let { it.laptop != null && it["link"] != "0" }

        /** Starts or stops it as the user wants. From the background Android may refuse; the next occasion tries again. */
        fun look(c: Context) {
            LinkReceiver.arm(c)
            if (!wanted(c)) { c.stopService(Intent(c, LinkService::class.java)); return }
            if (!on || !ear && Store.get(c).visible && Drive.hears(c)) runCatching { c.startForegroundService(Intent(c, LinkService::class.java)) }.onFailure { Log.i("LinkAgent", "link later: $it") }
        }

        private var lock: PowerManager.WakeLock? = null

        /** A few seconds to deal with what just came, before the phone goes back to sleep. */
        fun awake(c: Context) = synchronized(this) {
            val l = lock ?: c.applicationContext.getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "linkagent:news").also { it.setReferenceCounted(false); lock = it }
            l.acquire(4000)
        }

        private var shown = ""

        private fun text(c: Context): Pair<String, String> {
            val t = Talk.get(c)
            val m = t.laptop
            val name = m.name.ifEmpty { Store.get(c).laptop?.optString("name") ?: "" }
            if (!t.here) return when (t.way) {
                Way.ASLEEP -> c.getString(R.string.link_asleep, name) to c.getString(R.string.link_asleep_text)
                Way.NO_NETWORK -> c.getString(R.string.link_none) to c.getString(R.string.link_none_text)
                else -> c.getString(R.string.link_looking, name) to c.getString(R.string.link_looking_text)
            }
            val how = c.getString(if (t.way == Way.RELAY) R.string.link_away else when (t.via) {
                Via.BLUE -> R.string.link_blue
                Via.CABLE -> R.string.link_cable
                else -> R.string.link_wifi
            })
            return c.getString(R.string.link_on, name) to listOfNotNull(how, m.battery?.let { "$it%" }, m.song.takeIf { it.isNotEmpty() && m.playing }).joinToString(" · ")
        }

        private fun note(c: Context): Notification {
            val notes = c.getSystemService(NotificationManager::class.java)
            notes.createNotificationChannel(NotificationChannel("link", c.getString(R.string.link_channel), NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) })
            val (title, text) = text(c)
            shown = title + text
            val open = PendingIntent.getActivity(c, 9, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            return Notification.Builder(c, "link").setSmallIcon(R.drawable.ic_note).setColor(Ink.accent.toArgb()).setContentTitle(title).setContentText(text)
                .setContentIntent(open).setOngoing(true).setShowWhen(false).setOnlyAlertOnce(true).setCategory(Notification.CATEGORY_SERVICE)
                .setVisibility(Notification.VISIBILITY_SECRET).build()
        }

        /** Shows how it stands, if that is new. */
        fun show(c: Context) {
            if (!on) return
            val (title, text) = text(c)
            if (title + text != shown) c.getSystemService(NotificationManager::class.java).notify(ID, note(c))
        }

        fun locked(c: Context) = c.getSystemService(KeyguardManager::class.java).isDeviceLocked
        fun lit(c: Context) = c.getSystemService(PowerManager::class.java).isInteractive
    }
}

/** The laptop has something for this phone, and Android had put the app to sleep. */
class WakeReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        if (!LinkService.wanted(c)) return
        LinkService.awake(c)
        LinkService.look(c)
        Near.get(c).moved()
        // Also without the service, which Android may not allow to start from here: long enough to get what is new.
        Talk.get(c).listen(20_000)
        Talk.get(c).poke()
    }
}

/** Starts the line after the phone was switched on or the app was updated, and looks after it every quarter of an hour. */
class LinkReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        // After an update the chosen sound is there before the first message.
        Notes.channel(c)
        LinkService.look(c)
        val t = Talk.get(c)
        if (LinkService.on && !t.here) { LinkService.awake(c); Near.get(c).blue.again(); t.poke() }
    }

    companion object {
        private const val EVERY = 15 * 60_000L
        private fun ring(c: Context) = PendingIntent.getBroadcast(c, 10, Intent(c, LinkReceiver::class.java), PendingIntent.FLAG_IMMUTABLE)
        fun arm(c: Context) {
            val a = c.getSystemService(AlarmManager::class.java)
            if (!LinkService.wanted(c)) a.cancel(ring(c))
            else a.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + EVERY, ring(c))
        }
    }
}
