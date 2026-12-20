package app.linkagent

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** Talks to the laptop: one short connection per command, so nothing stays open and drains the battery. */
class Laptop(private val context: Context, private val store: Store) {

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
                c.remove("state")
                store.laptop = c
                null
            }
            "unreachable" -> "The laptop did not answer. Check that both are on the same Wi-Fi and that the laptop's firewall allows port ${c.getInt("port")}."
            else -> r.getString("msg")
        }
    }

    /** Sends a command, or only checks that the laptop is there when [text] is null. */
    fun ask(text: String?): JSONObject {
        val l = store.laptop ?: return JSONObject().put("state", "error").put("msg", "No laptop is paired.")
        val id = UUID.randomUUID().toString()
        fun send(addrs: JSONArray, port: Int) = Native.ask(
            "ask", "key" to store.key(), "laptop" to l.getString("laptop"), "addrs" to addrs, "port" to port,
            "id" to id, "at" to System.currentTimeMillis() / 1000, "text" to text,
        )
        val r = send(l.getJSONArray("addrs"), l.getInt("port"))
        // Only when nothing was sent: otherwise a retry could run the command twice.
        if (r.getString("state") != "unreachable") return r
        val (addr, port) = find(l.getString("id")) ?: return r
        val again = send(JSONArray().put(addr), port)
        if (again.getString("state") == "done") store.laptop = l.put("addrs", JSONArray().put(addr)).put("port", port)
        return again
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
}
