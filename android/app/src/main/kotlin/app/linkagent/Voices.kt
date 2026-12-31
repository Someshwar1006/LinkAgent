package app.linkagent

import android.content.Context
import android.net.Uri
import android.util.Log
import org.json.JSONObject
import java.io.File
import java.util.zip.ZipInputStream

/** "Message from Asha." for everybody in the contacts, recorded on the laptop. Kept inside this app only. */
object Voices {
    private fun dir(c: Context) = File(c.filesDir, "voices")
    private val FILE = Regex("[0-9a-f]{16}\\.ogg|index\\.json")
    @Volatile private var index: Map<String, String>? = null

    /** What a name is found by. tools/names.py does the same. */
    fun key(name: String) = name.lowercase().filter { it.isLetterOrDigit() }

    private fun index(c: Context) = index ?: runCatching { JSONObject(File(dir(c), "index.json").readText()).let { o -> o.keys().asSequence().associateWith { o.getString(it) } } }.getOrDefault(emptyMap()).also { index = it }

    fun of(c: Context, name: String): Uri? = index(c)[key(name)]?.takeIf(FILE::matches)?.let { File(dir(c), it) }?.takeIf { it.exists() }?.let(Uri::fromFile)

    /** The laptop has recorded somebody new. It is a big file, so only on the same network. */
    fun take(c: Context, name: String, size: Long) {
        val s = Store.get(c)
        if (name.isEmpty() || s["voices"] == name) return
        Laptop.pool.execute {
            runCatching {
                if (s["voices"] == name) return@execute
                val zip = Laptop.get(c).picture(name, size) ?: return@execute
                val new = File(c.filesDir, "voices.new").apply { deleteRecursively(); mkdirs() }
                ZipInputStream(zip.inputStream().buffered()).use { z ->
                    while (true) { val e = z.nextEntry ?: break; if (FILE.matches(e.name)) File(new, e.name).outputStream().use { z.copyTo(it) } }
                }
                zip.delete()
                dir(c).deleteRecursively()
                if (new.renameTo(dir(c))) { index = null; s["voices"] = name }
            }.onFailure { Log.i("LinkAgent", "voices later: $it") }
        }
    }
}
