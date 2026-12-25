package app.linkagent

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** One line of the history. [until] is when a waiting command expires (milliseconds), or 0 once it is settled. */
class Entry(
    val id: String, val said: String, @Volatile var answer: String, @Volatile var ok: Boolean, val at: Long,
    @Volatile var until: Long = 0, @Volatile var offline: Boolean = false,
) {
    val waiting get() = until > 0
    /** Sent instead of the text, for messages that are not a sentence. Not kept: it is sent right away. */
    var msg: JSONObject? = null
    /** The answer is the laptop's clipboard. */
    @Volatile var copy = false
    /** The laptop's question {id, options, until (seconds)}, until it is answered. */
    @Volatile var ask: JSONObject? = null
    val open get() = ask?.let { it.getLong("until") * 1000 > System.currentTimeMillis() } ?: false
    /** Called once when the command is settled, if the app still runs then. */
    var then: ((Entry) -> Unit)? = null
}

/** Everything the app remembers. The phone's private key is encrypted by a key that cannot leave this phone. */
class Store private constructor(c: Context) {
    private val p = c.getSharedPreferences("linkagent", Context.MODE_PRIVATE)
    private val list = load()

    @Volatile private var changed: (() -> Unit)? = null

    /** [f] is told of every change of the history. */
    fun listen(f: () -> Unit) { changed = f }

    /** Someone looks at the app right now. */
    @Volatile var visible = false

    private fun wrapper(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey("wrap", null) as SecretKey?)?.let { return it }
        val spec = KeyGenParameterSpec.Builder("wrap", KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance("AES", "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    private var plain: String? = null

    /** This phone's private key, made on first use. Kept while the app runs, because every message needs it. */
    @Synchronized fun key(): String = plain ?: read().also { plain = it }

    private fun read(): String {
        p.getString("key", null)?.let { saved ->
            val (iv, data) = saved.split(":").map { Base64.decode(it, Base64.NO_WRAP) }
            val c = Cipher.getInstance("AES/GCM/NoPadding")
            c.init(Cipher.DECRYPT_MODE, wrapper(), GCMParameterSpec(128, iv))
            return String(c.doFinal(data))
        }
        val key = Native.ask("keygen").getString("key")
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, wrapper())
        val enc = listOf(c.iv, c.doFinal(key.toByteArray())).joinToString(":") { Base64.encodeToString(it, Base64.NO_WRAP) }
        p.edit().putString("key", enc).commit()
        return key
    }

    /** {laptop, id, name, addrs, port, relay: {url, room, token, ttl}} of the paired laptop. */
    var laptop: JSONObject?
        get() = p.getString("laptop", null)?.let(::JSONObject)
        set(v) = p.edit().putString("laptop", v?.toString()).apply()

    /** Small facts, such as the push address already reported to the relay. */
    operator fun get(name: String): String? = p.getString(name, null)
    operator fun set(name: String, value: String?) = p.edit().putString(name, value).apply()

    private fun load(): MutableList<Entry> {
        val a = JSONArray(p.getString("history", "[]"))
        return MutableList(a.length()) {
            val o = a.getJSONObject(it)
            Entry(o.optString("id"), o.getString("said"), o.getString("answer"), o.getBoolean("ok"), o.getLong("at"),
                o.optLong("until"), o.optBoolean("offline")).apply { copy = o.optBoolean("copy"); ask = o.optJSONObject("ask") }
        }
    }

    @Synchronized fun entries(): List<Entry> = list.toList()

    // Whoever listens takes locks of its own, so it is only told when this one is free again. Otherwise two threads can wait for each other for ever.
    fun add(e: Entry) { synchronized(this) { list.add(e); keep() }; changed?.invoke() }

    fun clear() { synchronized(this) { list.removeAll { !it.waiting }; keep() }; changed?.invoke() }

    /** Settles a command once. Returns null if it was settled before, so nobody is told twice. */
    fun settle(id: String, ok: Boolean, answer: String, ask: JSONObject? = null): Entry? {
        val e = synchronized(this) {
            val e = list.find { it.id == id && it.waiting } ?: return null
            e.ok = ok; e.answer = answer; e.until = 0; e.ask = ask
            keep()
            e
        }
        changed?.invoke()
        e.then?.invoke(e)
        return e
    }

    /** Remembers the id of a message, and says whether it is new. */
    @Synchronized fun firstTime(id: String): Boolean {
        val seen = (p.getString("seen", "") ?: "").split(",")
        if (id in seen) return false
        p.edit().putString("seen", (seen + id).takeLast(200).joinToString(",")).apply()
        return true
    }

    fun save() { synchronized(this) { keep() }; changed?.invoke() }

    private fun keep() {
        while (list.size > 50) list.removeAt(0)
        val a = JSONArray()
        for (e in list) {
            a.put(JSONObject().put("id", e.id).put("said", e.said).put("answer", e.answer).put("ok", e.ok).put("at", e.at)
                .put("until", e.until).put("offline", e.offline).put("copy", e.copy).put("ask", e.ask))
        }
        p.edit().putString("history", a.toString()).apply()
    }

    companion object {
        @Volatile private var it: Store? = null
        fun get(c: Context): Store = it ?: synchronized(this) { it ?: Store(c.applicationContext).also { s -> it = s } }
    }
}
