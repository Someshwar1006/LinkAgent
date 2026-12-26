package app.linkagent

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.MatrixCursor
import android.graphics.BitmapFactory
import android.media.MediaDataSource
import android.net.Uri
import android.os.Handler
import android.os.HandlerThread
import android.os.ParcelFileDescriptor
import android.os.ProxyFileDescriptorCallback
import android.os.storage.StorageManager
import android.provider.OpenableColumns
import android.system.ErrnoException
import android.system.OsConstants
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import org.json.JSONObject
import java.io.IOException
import java.io.InputStream
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.Semaphore

/** Gives a file from some place on, and later tells why it ended if there is a reason. */
typealias Flow = (Long, (String) -> Unit) -> InputStream

/** The part of a file of the laptop from there on, as it comes in. Nothing is saved on this phone. */
fun flow(c: Context, path: String): Flow = { at, end ->
    val (from, to) = ParcelFileDescriptor.createPipe()
    val id = UUID.randomUUID().toString()
    Thread {
        val r = runCatching { Laptop.get(c).move("pull", JSONObject().put("t", "pull").put("id", id).put("path", path).put("at", at), to.detachFd()) }
        end(r.fold({ if (it.optString("state") == "refused") it.optString("msg") else "" }, { it.message ?: "" }))
    }.apply { isDaemon = true; start() }
    ParcelFileDescriptor.AutoCloseInputStream(from)
}

/**
 * A video on the laptop that can be read anywhere, as if it were here. It comes in one piece from where it is read, and a
 * jump begins a new piece there. What was read last is kept, because players go back a little all the time.
 */
class Film(private val size: Long, private val flow: Flow) : MediaDataSource() {
    private val kept = object : LinkedHashMap<Long, ByteArray>(64, 0.75f, true) {
        override fun removeEldestEntry(e: MutableMap.MutableEntry<Long, ByteArray>?) = size > 96
    }
    private var pipe: InputStream? = null
    /** Where the pipe is. */
    private var at = 0L
    @Volatile private var closed = false
    /** What the laptop says is wrong. */
    @Volatile var why = ""

    override fun getSize() = size

    @Synchronized
    override fun readAt(pos: Long, b: ByteArray, off: Int, n: Int): Int {
        if (n == 0) return 0
        if (pos >= size) return -1
        val d = piece(pos / PIECE)
        val from = (pos % PIECE).toInt()
        val k = minOf(n, d.size - from)
        System.arraycopy(d, from, b, off, k)
        return k
    }

    private fun piece(n: Long): ByteArray {
        kept[n]?.let { return it }
        var tries = 0
        while (true) {
            if (closed) throw IOException("closed")
            try {
                val start = n * PIECE
                // A short way ahead is read over, which is faster than to ask again.
                if (pipe == null || at > start || start - at > 8 * PIECE) {
                    runCatching { pipe?.close() }
                    why = ""
                    pipe = flow(start) { why = it }
                    at = start
                }
                while (true) {
                    val i = at / PIECE
                    val d = ByteArray(minOf(PIECE, size - at).toInt())
                    var have = 0
                    while (have < d.size) {
                        val k = pipe!!.read(d, have, d.size - have)
                        if (k < 0) throw IOException("The connection to the laptop broke.")
                        have += k
                    }
                    at += have
                    kept[i] = d
                    if (i == n) return d
                }
            } catch (e: IOException) {
                runCatching { pipe?.close() }
                pipe = null
                // After a long pause the laptop has hung up, and the Wi-Fi may be away for a moment.
                if (closed || why.isNotEmpty() || ++tries > 5) throw e
                Thread.sleep(300L * tries)
                // The reason comes a moment after the end.
                if (why.isNotEmpty()) throw IOException(why)
            }
        }
    }

    /** May be called while another thread waits for data. */
    override fun close() {
        closed = true
        runCatching { pipe?.close() }
    }

    companion object { const val PIECE = 256L * 1024 }
}

/** The stills of the videos, from the laptop once and then from here. */
object Stills {
    private val near = LruCache<String, ImageBitmap>(60)
    private val some = Semaphore(2)

    fun near(i: Item): ImageBitmap? = near[i.path]

    /** Takes a moment. */
    fun get(c: Context, i: Item): ImageBitmap? {
        near[i.path]?.let { return it }
        val dir = java.io.File(c.cacheDir, "stills").apply { mkdirs() }
        val f = java.io.File(dir, Integer.toHexString(i.path.hashCode()) + "-" + i.at + ".jpg")
        if (!f.exists()) {
            some.acquire()
            try {
                val b = runCatching { flow(c, "still:" + i.path)(0) {}.use { it.readBytes() } }.getOrNull()
                if (b == null || b.isEmpty()) return null
                f.writeBytes(b)
            } finally { some.release() }
        }
        val p = BitmapFactory.decodeFile(f.path)?.asImageBitmap() ?: run { f.delete(); return null }
        near.put(i.path, p)
        return p
    }
}

/** Lends a video of the laptop to another player on this phone, only the one the user opens it with. */
class FilmProvider : ContentProvider() {
    private val thread by lazy { HandlerThread("film").apply { start() } }

    override fun onCreate() = true
    override fun getType(u: Uri) = kind(u.lastPathSegment ?: "")
    override fun query(u: Uri, p: Array<out String>?, s: String?, a: Array<out String>?, o: String?) =
        MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)).apply { addRow(arrayOf<Any?>(u.lastPathSegment, u.getQueryParameter("size")?.toLongOrNull())) }

    override fun openFile(u: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw java.io.FileNotFoundException("Only for reading")
        val c = context!!
        val f = Film(u.getQueryParameter("size")!!.toLong(), flow(c, u.getQueryParameter("path")!!))
        return c.getSystemService(StorageManager::class.java).openProxyFileDescriptor(ParcelFileDescriptor.MODE_READ_ONLY, object : ProxyFileDescriptorCallback() {
            override fun onGetSize() = f.size
            override fun onRead(at: Long, n: Int, b: ByteArray): Int {
                var have = 0
                try {
                    while (have < n) { val k = f.readAt(at + have, b, have, n - have); if (k < 0) break; have += k }
                } catch (e: IOException) { throw ErrnoException("read", OsConstants.EIO) }
                return have
            }
            override fun onRelease() = f.close()
        }, Handler(thread.looper))
    }

    override fun insert(u: Uri, v: ContentValues?) = null
    override fun update(u: Uri, v: ContentValues?, s: String?, a: Array<out String>?) = 0
    override fun delete(u: Uri, s: String?, a: Array<out String>?) = 0

    companion object {
        fun uri(i: Item): Uri = Uri.Builder().scheme("content").authority("app.linkagent.film").appendPath(i.name.substringAfterLast('/')).appendQueryParameter("path", i.path).appendQueryParameter("size", "${i.size}").build()
    }
}
