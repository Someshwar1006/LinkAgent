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

class Entry(val said: String, var answer: String, var ok: Boolean, val at: Long, var pending: Boolean = false)

/** Everything the app remembers. The phone's private key is encrypted by a key that cannot leave this phone. */
class Store(c: Context) {
    private val p = c.getSharedPreferences("linkagent", Context.MODE_PRIVATE)

    private fun wrapper(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey("wrap", null) as SecretKey?)?.let { return it }
        val spec = KeyGenParameterSpec.Builder("wrap", KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance("AES", "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    /** This phone's private key, made on first use. */
    @Synchronized fun key(): String {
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

    /** {laptop, id, name, addrs, port} of the paired laptop. */
    var laptop: JSONObject?
        get() = p.getString("laptop", null)?.let(::JSONObject)
        set(v) = p.edit().putString("laptop", v?.toString()).apply()

    fun history(): MutableList<Entry> {
        val a = JSONArray(p.getString("history", "[]"))
        return MutableList(a.length()) {
            val o = a.getJSONObject(it)
            Entry(o.getString("said"), o.getString("answer"), o.getBoolean("ok"), o.getLong("at"))
        }
    }

    fun save(h: List<Entry>) {
        val a = JSONArray()
        for (e in h.filter { !it.pending }.takeLast(50)) {
            a.put(JSONObject().put("said", e.said).put("answer", e.answer).put("ok", e.ok).put("at", e.at))
        }
        p.edit().putString("history", a.toString()).apply()
    }
}
