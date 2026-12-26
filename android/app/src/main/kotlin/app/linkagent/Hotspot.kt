package app.linkagent

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.BatteryManager
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import java.lang.reflect.Proxy
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Switches this phone's hotspot for the laptop. Android has no public way for apps, but its own one works for any app that
 * may change system settings, which only the user can allow.
 */
object Hotspot {
    private const val WIFI = 0
    private const val CHANGED = "android.net.conn.TETHER_STATE_CHANGED"
    /** Without the laptop in it, one that LinkAgent switched on ends after this time. */
    private const val ALONE = 6 * 60_000L
    private const val EMPTY = 8

    fun allowed(c: Context) = Settings.System.canWrite(c)

    /** Android keeps the last word about it for whoever asks. */
    fun on(c: Context): Boolean {
        val i = runCatching { c.registerReceiver(null, IntentFilter(CHANGED)) }.getOrNull() ?: return false
        // The hotspot's own network, as opposed to sharing over the cable or Bluetooth.
        return i.getStringArrayListExtra("tetherArray").orEmpty().any { n -> listOf("wlan", "swlan", "ap", "softap", "wifi").any(n::startsWith) }
    }

    /** What the laptop is told: null while it may not ask for it. */
    fun state(c: Context): Boolean? = if (allowed(c)) on(c) else null

    private fun find(name: String, signature: String) =
        Native.method("android/net/TetheringManager", name, signature) ?: throw NoSuchMethodException(name)

    /** Android said no: one tap in its own settings does it as well. */
    private fun ask(c: Context): String {
        Handoff.show(c, "Hotspot", "Tap to switch it on in Android's settings", Intent().setClassName("com.android.settings", "com.android.settings.TetherSettings"))
        return c.getString(R.string.spot_failed)
    }

    /** Null if it worked, otherwise what went wrong. */
    fun set(c: Context, on: Boolean): String? {
        if (!allowed(c)) return c.getString(R.string.spot_allow)
        if (on == on(c)) { if (!on) mine(c, false); return null }
        return try {
            val m = c.getSystemService("tethering") ?: return ask(c)
            if (!on) {
                mine(c, false)
                find("stopTethering", "(I)V").invoke(m, WIFI)
                return null
            }
            val back = Class.forName("android.net.TetheringManager\$StartTetheringCallback")
            val done = CountDownLatch(1)
            var error: Int? = null
            val heard = Proxy.newProxyInstance(back.classLoader, arrayOf(back)) { me, f, a ->
                when (f.name) {
                    "onTetheringStarted" -> done.countDown()
                    "onTetheringFailed" -> { error = a?.getOrNull(0) as? Int ?: -1; done.countDown() }
                    "hashCode" -> return@newProxyInstance System.identityHashCode(me)
                    "equals" -> return@newProxyInstance me === a?.getOrNull(0)
                    "toString" -> return@newProxyInstance "hotspot"
                }
                null
            }
            find("startTethering", "(ILjava/util/concurrent/Executor;Landroid/net/TetheringManager\$StartTetheringCallback;)V")
                .invoke(m, WIFI, Laptop.pool, heard)
            if (!done.await(20, TimeUnit.SECONDS) && !on(c)) return ask(c)
            error?.let { Log.w("LinkAgent", "hotspot: error $it"); return ask(c) }
            mine(c, true)
            null
        } catch (e: ReflectiveOperationException) {
            Log.w("LinkAgent", "hotspot: ${e.cause ?: e}")
            if (on) ask(c) else c.getString(R.string.spot_failed)
        }
    }

    /** Whether LinkAgent switched it on, as opposed to the user in Android's settings. */
    private fun mine(c: Context, on: Boolean) {
        Store.get(c)["spot"] = if (on) "1" else null
        if (on) guard(c)
    }

    @Volatile private var guards = false

    /** Ends it when the laptop is not there, or this phone's battery gets low. Nobody pays for a hotspot nobody uses. */
    fun guard(c: Context) {
        if (guards || Store.get(c)["spot"] != "1") return
        guards = true
        Laptop.pool.execute {
            var seen = SystemClock.elapsedRealtime()
            try {
                while (Store.get(c)["spot"] == "1") {
                    Thread.sleep(20_000)
                    if (!on(c)) { Store.get(c)["spot"] = null; break }
                    val now = SystemClock.elapsedRealtime()
                    if (Talk.get(c).here) seen = now
                    val b = c.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
                    val empty = b != null && b.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) == 0 &&
                        b.getIntExtra(BatteryManager.EXTRA_LEVEL, 100) * 100 / b.getIntExtra(BatteryManager.EXTRA_SCALE, 100).coerceAtLeast(1) < EMPTY
                    if (empty) Ringing.say(c, c.getString(R.string.spot_empty))
                    if (empty || now - seen > ALONE) { set(c, false); break }
                }
            } catch (e: InterruptedException) {
                // The app ends. The next start looks after it again.
            } finally {
                guards = false
            }
        }
    }

    /** On Wi-Fi, but Android found no internet behind it. */
    fun dead(c: Context): Boolean = runCatching {
        val n = c.getSystemService(ConnectivityManager::class.java)
        @Suppress("DEPRECATION") // The replacement only tells of changes.
        n.allNetworks.mapNotNull(n::getNetworkCapabilities).filter { it.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) }
            .let { l -> l.isNotEmpty() && l.none { it.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) } }
    }.getOrDefault(false)

    /** Tells the laptop at once when it went on or off. */
    val changes = object : BroadcastReceiver() {
        private var was: Boolean? = null
        override fun onReceive(c: Context, i: Intent) {
            val now = on(c)
            if (was != now) { was = now; Near.get(c).moved(); Talk.get(c).poke() }
        }
    }
    val filter get() = IntentFilter(CHANGED)
}
