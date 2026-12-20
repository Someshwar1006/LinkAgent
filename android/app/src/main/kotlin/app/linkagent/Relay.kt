package app.linkagent

import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

/** Plain HTTPS to the relay. What goes through it is already sealed for the laptop. */
class Relay(private val store: Store) {
    class Refused : IOException("The laptop no longer accepts this phone. Pair it again.")
    /** The request left the phone but the answer did not arrive. */
    class Unsure(e: IOException) : IOException(e)

    class Mail(val online: Boolean, val messages: List<JSONObject>)

    private fun post(access: JSONObject, what: String, body: ByteArray, timeout: Int, head: Map<String, String> = emptyMap()): Pair<HttpURLConnection, ByteArray> {
        val c = URL("${access.getString("url")}/v1/room/${access.getString("room")}/$what").openConnection() as HttpURLConnection
        var sent = false
        try {
            c.requestMethod = "POST"
            c.connectTimeout = 8000
            c.readTimeout = timeout
            c.doOutput = true
            c.setFixedLengthStreamingMode(body.size)
            c.setRequestProperty("X-Device", store["id"])
            c.setRequestProperty("Authorization", "Bearer ${access.getString("token")}")
            c.setRequestProperty("Content-Type", "application/octet-stream")
            for ((k, v) in head) c.setRequestProperty(k, v)
            c.outputStream.use { it.write(body) }
            sent = true
            when (val code = c.responseCode) {
                200 -> return c to c.inputStream.use { it.readBytes() }
                401 -> throw Refused()
                429 -> throw IOException("Too many commands are waiting for the laptop.")
                else -> throw IOException("The relay answered with error $code.")
            }
        } catch (e: Refused) {
            throw e
        } catch (e: IOException) {
            c.disconnect()
            throw if (sent) Unsure(e) else e
        }
    }

    /** Sends [sealed] if there is one, waits up to [wait] seconds for mail and returns what the laptop wrote. */
    fun exchange(sealed: String?, ttl: Long, wait: Int): Mail {
        val l = store.laptop ?: throw Refused()
        val access = l.optJSONObject("relay") ?: throw IOException("The laptop has no relay.")
        val ack = store["ack"] ?: "0"
        val body = sealed?.let(::bytes) ?: ByteArray(0)
        val head = mapOf("X-Ack" to ack, "X-Ttl" to ttl.toString())
        val go = { post(access, "mail?wait=$wait", body, (wait + 10) * 1000, head) }
        // A kept-open connection may have died with the last network. Sending twice is safe: the id is the same.
        val (c, raw) = try { go() } catch (e: Refused) { throw e } catch (e: IOException) { go() }
        val r = Native.ask("open", "key" to store.key(), "laptop" to l.getString("laptop"), "mail" to hex(raw),
            "now" to System.currentTimeMillis() / 1000)
        if (r.getString("state") != "done") throw IOException(r.getString("msg"))
        val m = r.getJSONArray("msgs")
        store["ack"] = r.getLong("last").takeIf { it > 0 }?.toString()
        return Mail(c.getHeaderField("X-Laptop") == "online", List(m.length()) { m.getJSONObject(it) })
    }

    fun reportPush(access: JSONObject, endpoint: String) { post(access, "push", endpoint.toByteArray(), 10_000) }

    fun pushKey(access: JSONObject): String {
        val c = URL("${access.getString("url")}/v1/push-key").openConnection() as HttpURLConnection
        c.connectTimeout = 8000
        c.readTimeout = 10_000
        return c.inputStream.use { it.readBytes() }.decodeToString()
    }

    private fun hex(b: ByteArray) = buildString(b.size * 2) { for (x in b) { append(HEX[x.toInt() shr 4 and 15]); append(HEX[x.toInt() and 15]) } }
    private fun bytes(s: String) = ByteArray(s.length / 2) { s.substring(2 * it, 2 * it + 2).toInt(16).toByte() }

    private companion object { const val HEX = "0123456789abcdef" }
}
