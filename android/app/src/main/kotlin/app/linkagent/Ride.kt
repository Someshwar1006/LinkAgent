package app.linkagent

import android.Manifest
import android.annotation.SuppressLint
import android.app.ActivityOptions
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothSocket
import android.companion.AssociationRequest
import android.companion.BluetoothDeviceFilter
import android.companion.CompanionDeviceManager
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.IntentSender
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.service.notification.StatusBarNotification
import android.util.Log
import org.json.JSONObject
import java.io.BufferedWriter
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** One choice of the dashboard. */
enum class Opt(val key: String, val start: String) {
    ADAPTER("ride_adapter", ""), FUEL("ride_fuel", "auto"), ENGINE("ride_engine", "1.4"), PRICE("ride_price", "0"), FIX("ride_fix", "1"), PACE("ride_pace", "1"),
    FAST("ride_fast", "120"), REV("ride_rev", "3000"), HOT("ride_hot", "105"), BLINK("ride_blink", "1"), COLOUR("ride_colour", "Red"),
    INTRO("ride_intro", "1"), SPARK("ride_spark", "1"), GFORCE("ride_g", "1"), KEYS("ride_keys", "1"), SONG("ride_song", "1"), WORDS("ride_words", "1"), MAIL("ride_mail", "1"),
    TURN("ride_turn", "1"), NEAR("ride_near", "150"), ROUTE("ride_route", "1"), LOG("ride_log", "1"), AUTO("ride_auto", "0"),
    BIG("ride_big", "SPEED,KPL"), SMALL("ride_small", "RPM,COOLANT,FLOW,LOAD"), TILES("ride_tiles", "INTAKE,KPL_AVG,VOLTS,MAF,RAIL,BOOST");

    fun get(c: Context) = Store.get(c)[key] ?: start
    fun on(c: Context) = get(c) == "1"
    fun num(c: Context) = get(c).toDoubleOrNull() ?: start.toDouble()
    fun gauges(c: Context): List<Gauge> { val d = start.split(','); val l = get(c).split(','); return d.indices.map { i -> l.getOrNull(i)?.let { n -> Gauge.entries.firstOrNull { it.name == n } } ?: Gauge.valueOf(d[i]) } }
    fun set(c: Context, v: String) { Store.get(c)[key] = v }

    companion object
}

/** What is known about the car right now, and the trip it is on. */
object Ride {
    const val MAPS = "com.google.android.apps.maps"
    const val SPOTIFY = "com.spotify.music"
    private const val CAM = "com.helge.droiddashcam"
    private val FAST = setOf(Gauge.SPEED, Gauge.RPM, Gauge.LOAD, Gauge.THROTTLE, Gauge.MAF, Gauge.MAP, Gauge.RATE, Gauge.LAMBDA)
    private val main = Handler(Looper.getMainLooper())

    private val at = FloatArray(Gauge.entries.size) { Float.NaN }
    private val stamp = LongArray(Gauge.entries.size)

    @Volatile var link = "Waits for the adapter"
    @Volatile var way = Fuel.Way.NONE
    @Volatile var trip: Trip? = null
    @Volatile var last: Trip? = null
    /** Counts starts of the engine. */
    @Volatile var spark = 0
    @Volatile var sprint = Sprint()
    /** The dashboard is on the screen. */
    @Volatile var visible = false

    /** Nothing old is ever shown as if it were new. */
    fun get(g: Gauge): Float = if (SystemClock.elapsedRealtime() - stamp[g.ordinal] < if (g.pid < 0 || g in FAST) 4000 else 25_000) at[g.ordinal] else Float.NaN
    /** For the dials: without an adapter GPS moves the one for speed. */
    fun face(g: Gauge): Float = get(g).let { if (g == Gauge.SPEED && it.isNaN()) shown else it }
    fun put(g: Gauge, v: Float) { at[g.ordinal] = v; stamp[g.ordinal] = SystemClock.elapsedRealtime() }

    // ---- What Maps, the camera and messengers say in their notifications ----

    @Volatile var next = ""
    @Volatile var cam = false
    @Volatile var mail = ""
    @Volatile var mailAt = 0L
    /** Maps fills the screen: for a turn, or because its page was chosen. */
    @Volatile var big = false
    @Volatile var chosen = false
    private var bigAt = 0L
    private val FAR = Regex("(\\d+(?:[.,]\\d+)?)\\s*(km|m|mi|ft)\\b")

    /** Metres until the next turn, if that is what the words say. */
    fun metres(s: String): Double? = FAR.find(s)?.let { (it.groupValues[1].replace(',', '.').toDoubleOrNull() ?: return null) * when (it.groupValues[2]) { "km" -> 1000.0; "mi" -> 1609.0; "ft" -> 0.3048; else -> 1.0 } }

    fun note(c: Context, s: StatusBarNotification, gone: Boolean, old: Boolean) {
        val n = s.notification
        when (s.packageName) {
            CAM -> cam = !gone && s.isOngoing
            MAPS -> if (s.isOngoing) {
                next = if (gone) "" else listOfNotNull(n.extras.getCharSequence(Notification.EXTRA_TITLE), n.extras.getCharSequence(Notification.EXTRA_TEXT)).joinToString("  ")
                val app = c.applicationContext
                val m = metres(n.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty())
                main.post { if (Opt.TURN.on(app)) { val near = Opt.NEAR.num(app); if (!gone && m != null && m <= near) { if (visible && !big) maps(app) } else if (!chosen && (gone || m != null && m > near)) back(app) } }
            }
            else -> if (!gone && !old && n.category == Notification.CATEGORY_MESSAGE && n.flags and Notification.FLAG_GROUP_SUMMARY == 0) n.extras.getCharSequence(Notification.EXTRA_TITLE)?.let { mail = it.toString(); mailAt = SystemClock.elapsedRealtime() }
        }
    }

    /** Its small window grows to the whole screen. The directions go on. */
    fun maps(c: Context, byHand: Boolean = false) {
        val i = c.packageManager.getLaunchIntentForPackage(MAPS) ?: return
        big = true; chosen = byHand; bigAt = SystemClock.elapsedRealtime()
        runCatching { c.startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), ActivityOptions.makeBasic().toBundle().apply { putInt("android.activity.windowingMode", 1) }) }.onFailure { big = false; Log.w("LinkAgent", "maps: $it") }
    }

    /** With the dashboard in front Maps makes itself small again. */
    fun back(c: Context) {
        if (!big) return
        big = false; chosen = false
        // Whoever has been elsewhere for that long is no longer waiting for the dashboard.
        if (SystemClock.elapsedRealtime() - bigAt > 30 * 60_000) return
        runCatching { c.startActivity(Intent(c, DashActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)) }.onFailure { Log.w("LinkAgent", "dashboard: $it") }
    }

    /** Android lets an app come back to the front by itself only if the user linked it with a Bluetooth device. */
    fun linked(c: Context) = runCatching { c.getSystemService(CompanionDeviceManager::class.java).let { @Suppress("DEPRECATION") it.associations.isNotEmpty() } }.getOrDefault(false)

    fun join(a: Activity, done: (String) -> Unit) {
        val d = Near.get(a).blue.device() ?: return done("Pair the laptop over Bluetooth first")
        runCatching {
            val ask = AssociationRequest.Builder().addDeviceFilter(BluetoothDeviceFilter.Builder().setAddress(d.address).build()).setSingleDevice(true).build()
            @Suppress("DEPRECATION")
            a.getSystemService(CompanionDeviceManager::class.java).associate(ask, object : CompanionDeviceManager.Callback() {
                @Deprecated("Deprecated in Java")
                override fun onDeviceFound(i: IntentSender) { runCatching { a.startIntentSender(i, null, 0, 0, 0) } }
                override fun onFailure(e: CharSequence?) = done("The laptop has to be on and near, with Bluetooth on")
            }, main)
        }.onFailure { done("This phone cannot do that") }
    }

    // ---- The adapter ----

    fun may(c: Context, p: String) = c.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED
    fun blue(c: Context) = Near.get(c).blue.allowed
    fun place(c: Context) = may(c, Manifest.permission.ACCESS_FINE_LOCATION)

    /** Paired boxes, those that sound like an adapter first. */
    @SuppressLint("MissingPermission")
    fun boxes(c: Context): List<BluetoothDevice> = runCatching { Near.get(c).blue.adapter?.bondedDevices.orEmpty().sortedByDescending { OBD.containsMatchIn(it.name.orEmpty()) } }.getOrDefault(emptyList())
    private val OBD = Regex("obd|elm|v-?link|vgate|icar|scan", RegexOption.IGNORE_CASE)

    @SuppressLint("MissingPermission")
    fun box(c: Context): BluetoothDevice? { val a = Opt.ADAPTER.get(c); return boxes(c).let { l -> l.firstOrNull { it.address == a } ?: l.firstOrNull { a.isEmpty() && OBD.containsMatchIn(it.name.orEmpty()) } } }

    private val SPP: UUID = UUID.fromString("00001101-0000-1000-8000-00805F9B34FB")
    private const val FRESH = 2500L

    /** Reads the car and GPS, adds up, and writes down. One per drive. */
    class Driver(private val c: Context) : LocationListener {
        @Volatile private var run = true
        @Volatile private var socket: BluetoothSocket? = null
        @Volatile private var spot: Location? = null
        @Volatile private var spotAt = 0L
        private val pace = Pace(Opt.PACE.num(c))
        private val clock: ScheduledExecutorService = Executors.newSingleThreadScheduledExecutor { Thread(it, "trip") }
        private var log: BufferedWriter? = null
        private var written = 0L
        private var kept = 0L
        private var engine = -60_000L
        private var alive = SystemClock.elapsedRealtime()
        private val opened = alive
        private var aliveWall = 0L
        /** The trip that was ended with a tap. The next one begins with driving. */
        private var byHand = 0L
        private var counted = 0.0 to 0.0
        var over: () -> Unit = {}

        @SuppressLint("MissingPermission")
        fun start() {
            if (blue(c)) thread(name = "obd") { read() } else link = "Bluetooth is not allowed yet"
            if (place(c)) runCatching { c.getSystemService(LocationManager::class.java).requestLocationUpdates(LocationManager.GPS_PROVIDER, 1000, 0f, this, Looper.getMainLooper()) }.onFailure { Log.w("LinkAgent", "gps: $it") }
            clock.scheduleWithFixedDelay({ runCatching { tick() }.onFailure { Log.w("LinkAgent", "trip: $it") } }, 500, 500, TimeUnit.MILLISECONDS)
        }

        override fun onLocationChanged(l: Location) { spot = l; spotAt = SystemClock.elapsedRealtime() }
        @Deprecated("Deprecated in Java") override fun onStatusChanged(p: String?, s: Int, e: android.os.Bundle?) {}
        override fun onProviderEnabled(p: String) {}
        override fun onProviderDisabled(p: String) {}

        private fun nap(ms: Long) { val end = SystemClock.elapsedRealtime() + ms; while (run && SystemClock.elapsedRealtime() < end) Thread.sleep(200) }

        @SuppressLint("MissingPermission")
        private fun read() {
            var wait = 3000L
            var plain = false
            while (run) {
                val d = box(c)
                if (d == null) { link = "No adapter paired with this phone"; nap(3000); continue }
                try {
                    if (link != "The adapter does not answer") link = "Connecting to the adapter"
                    val s = if (plain) d.createInsecureRfcommSocketToServiceRecord(SPP) else d.createRfcommSocketToServiceRecord(SPP)
                    socket = s
                    s.connect()
                    wait = 3000
                    talk(Elm(s.inputStream, s.outputStream))
                } catch (e: Exception) {
                    // Simple boxes only take the second way.
                    plain = !plain
                    link = "The adapter does not answer"
                    Log.i("LinkAgent", "obd: ${e.javaClass.simpleName}")
                } finally {
                    runCatching { socket?.close() }
                }
                nap(wait)
                wait = minOf(wait * 3 / 2, 15_000)
            }
        }

        private fun talk(e: Elm) {
            while (run) {
                if (!e.begin()) { link = "Waits for the engine"; e.volts()?.let { put(Gauge.VOLTS, it) }; nap(3000); continue }
                link = ""
                val diesel = when (Opt.FUEL.get(c)) { "diesel" -> true; "petrol" -> false; else -> Fuel.diesel(e.has, e.type) }
                way = Fuel.way(e.has, diesel)
                val size = Opt.ENGINE.num(c)
                Log.i("LinkAgent", "obd: ${e.has.size} values, ${if (diesel) "diesel" else "petrol"}, fuel by $way")
                val fast = Gauge.READ.filter { it in FAST && it.pid in e.has }
                val slow = Gauge.READ.filter { it !in FAST && it.pid in e.has }
                var turn = 0
                // As the car said it, before any correction.
                var raw = Float.NaN
                var silent = 0
                while (run && silent < 12) {
                    for (g in fast) {
                        val v = e.read(g)
                        if (v == null) silent++ else { silent = 0; if (g == Gauge.RATE) raw = v else put(g, v); if (g == Gauge.SPEED) sprint.add(SystemClock.elapsedRealtime(), (v * pace.factor).toFloat()) }
                    }
                    if (slow.isNotEmpty()) slow[turn % slow.size].let { g -> e.read(g)?.let { put(g, it) } }
                    if (Gauge.VOLTS !in slow && turn % 20 == 0) e.volts()?.let { put(Gauge.VOLTS, it) }
                    turn++
                    if (fast.isEmpty()) nap(300)
                    Fuel.rate(way, diesel, { g -> if (g == Gauge.RATE) raw.also { raw = Float.NaN } else get(g) }, size)?.let { l ->
                        val lph = l * Opt.FIX.num(c)
                        put(Gauge.RATE, lph.toFloat()); put(Gauge.FLOW, (lph * 1000 / 60).toFloat())
                        // About a third of what fuel holds reaches the wheels.
                        put(Gauge.POWER, (lph / 3600 * Fuel.weight(diesel) * (if (diesel) 42.5 * 0.36 else 43.5 * 0.3) / 0.7457).toFloat())
                    }
                    get(Gauge.MAP).let { m -> if (!m.isNaN()) put(Gauge.BOOST, maxOf(0f, (m - (get(Gauge.BARO).takeIf { !it.isNaN() } ?: 100f)) * 0.1450377f)) }
                }
                if (e.has.isNotEmpty() && silent >= 12) link = "Waits for the engine"
            }
        }

        private fun tick() {
            val now = SystemClock.elapsedRealtime()
            val l = spot?.takeIf { now - spotAt < FRESH }
            val gps = l?.takeIf { it.hasSpeed() && (!it.hasSpeedAccuracy() || it.speedAccuracyMetersPerSecond <= 1.5f) }?.let { it.speed * 3.6f } ?: Float.NaN
            val car = get(Gauge.SPEED)
            val rpm = get(Gauge.RPM)
            if (!gps.isNaN()) put(Gauge.GPS, gps)
            val speed = pace.speed(car, gps)
            shown = speed
            val rate = get(Gauge.RATE).toDouble()
            if (!speed.isNaN() && !rate.isNaN()) put(Gauge.KPL, if (speed < 2) 0f else minOf(99.0, speed / maxOf(rate, 0.01)).toFloat())
            val runs = rpm > 300
            if (runs) { if (now - engine > 10_000 && now - opened > 8000) spark++; engine = now }
            val wall = System.currentTimeMillis()
            if (runs || speed > 5) { alive = now; aliveWall = wall }
            var t = trip
            if (t == null && (speed > 5 || runs && byHand == 0L)) {
                // A short stop for petrol, or an empty phone battery, does not split a trip.
                t = Trips.all(c).firstOrNull()?.takeIf { it.started != byHand && wall - it.ended in 0..10 * 60_000L } ?: Trip(wall)
                counted = t.km to t.litres
                trip = t
                if (Opt.LOG.on(c)) log = Trips.open(c, t)
            }
            if (t != null) {
                t.add(wall, speed, rate, rpm, get(Gauge.COOLANT))
                put(Gauge.KM, t.km.toFloat()); put(Gauge.LITRES, t.litres.toFloat()); if (!t.kpl.isNaN()) put(Gauge.KPL_AVG, t.kpl.toFloat())
                if (now - written >= 950) { written = now; log?.let { line(it, t, wall, speed, car, gps, l) } }
                if (now - kept >= 30_000) { kept = now; keep(t) }
            }
            if (now - alive > if (car.isNaN()) 10 * 60_000L else 5 * 60_000L) { end(); alive = now; if (!visible) over() }
        }

        private fun line(w: BufferedWriter, t: Trip, wall: Long, speed: Float, car: Float, gps: Float, l: Location?) {
            fun g(x: Gauge, d: Int = x.digits) = Trips.cell(get(x), d)
            val where = if (l != null && Opt.ROUTE.on(c)) listOf("%.6f".format(java.util.Locale.US, l.latitude), "%.6f".format(java.util.Locale.US, l.longitude), if (l.hasAltitude()) Trips.cell(l.altitude.toFloat(), 0) else "") else listOf("", "", "")
            w.write((listOf(java.time.Instant.ofEpochMilli(wall).truncatedTo(java.time.temporal.ChronoUnit.SECONDS).toString(), ((wall - t.started) / 1000).toString(), Trips.cell(speed, 1), Trips.cell(car, 0), Trips.cell(gps, 1), g(Gauge.RPM), g(Gauge.LOAD, 1), g(Gauge.THROTTLE, 1),
                g(Gauge.COOLANT), g(Gauge.INTAKE), g(Gauge.MAF, 2), g(Gauge.MAP), g(Gauge.BOOST), g(Gauge.RAIL), g(Gauge.VOLTS), g(Gauge.RATE, 3), g(Gauge.KPL), Trips.cell(t.km.toFloat(), 3), Trips.cell(t.litres.toFloat(), 4)) + where).joinToString(","))
            w.newLine()
        }

        private fun keep(t: Trip) {
            log?.flush()
            Trips.keep(c, t)
            val s = Store.get(c)
            s["ride_tank_km"] = ((s["ride_tank_km"]?.toDoubleOrNull() ?: 0.0) + t.fuelKm.coerceAtLeast(t.km) - counted.first).toString()
            s["ride_tank_l"] = ((s["ride_tank_l"]?.toDoubleOrNull() ?: 0.0) + t.litres - counted.second).toString()
            counted = t.fuelKm.coerceAtLeast(t.km) to t.litres
            Opt.PACE.set(c, pace.factor.toString())
        }

        fun end() {
            val t = trip ?: return
            // Parking is not part of it.
            if (aliveWall > t.started) t.ended = aliveWall
            keep(t)
            runCatching { log?.close() }; log = null
            trip = null
            // Out of the garage and back is no trip.
            if (t.km < 0.1) Trips.delete(c, t) else last = t
        }

        fun finish() = clock.execute { runCatching { byHand = trip?.started ?: 0L; end() } }

        fun stop() {
            run = false
            runCatching { socket?.close() }
            runCatching { c.getSystemService(LocationManager::class.java).removeUpdates(this) }
            clock.execute { runCatching { end() }; shown = Float.NaN }; clock.shutdown()
            link = "Waits for the adapter"
        }
    }

    /** The most exact speed there is. */
    @Volatile var shown = Float.NaN
    @Volatile var driver: Driver? = null
}

/** Goes on counting while Maps or another app is in front, and ends by itself after the drive. */
class RideService : Service() {
    override fun onBind(i: Intent?) = null

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        val m = getSystemService(NotificationManager::class.java)
        m.createNotificationChannel(NotificationChannel(ID, "Car dashboard", NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(this, 51, Intent(this, DashActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val n = Notification.Builder(this, ID).setSmallIcon(R.drawable.ic_note).setContentTitle("Car dashboard").setContentText("Counts this trip").setContentIntent(open).setOngoing(true).build()
        val type = (if (Ride.blue(this)) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0) or (if (Ride.place(this)) ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION else 0)
        if (type == 0 || runCatching { startForeground(51, n, type) }.onFailure { Log.w("LinkAgent", "ride: $it") }.isFailure) { stopSelf(); return START_NOT_STICKY }
        if (Ride.driver == null) Ride.driver = Ride.Driver(applicationContext).apply { over = { stopSelf() }; start() }
        return START_NOT_STICKY
    }

    override fun onDestroy() { Ride.driver?.stop(); Ride.driver = null; super.onDestroy() }

    companion object {
        private const val ID = "ride"
        fun start(c: Context) { if (Ride.blue(c) || Ride.place(c)) runCatching { c.startForegroundService(Intent(c, RideService::class.java)) }.onFailure { Log.w("LinkAgent", "ride: $it") } }
        fun stop(c: Context) { c.stopService(Intent(c, RideService::class.java)) }
    }
}
