package app.linkagent

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.Uri
import android.os.Build
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.system.Os
import android.system.OsConstants
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import org.json.JSONObject
import java.io.IOException
import java.util.UUID
import java.util.concurrent.Executors

/** A file or a folder on the laptop. */
data class Item(val name: String, val path: String, val dir: Boolean = false, val size: Long = 0, val at: Long = 0) {
    val icon get() = when {
        dir -> Draw.FOLDER
        type().startsWith("image/") -> Draw.IMAGE
        type().startsWith("video/") -> Draw.FILM
        type().startsWith("audio/") -> Draw.NOTE
        else -> Draw.FILE
    }
    /** Whether the laptop may open it from far. It decides that itself as well. */
    val shows get() = type().let { it.startsWith("image/") || it.startsWith("video/") || it.startsWith("audio/") || it == "application/pdf" || it.startsWith("text/") }
    fun type() = kind(name)
}

fun kind(name: String): String = when (val e = name.substringAfterLast('.', "").lowercase()) {
    "mkv" -> "video/x-matroska"
    "flac" -> "audio/flac"
    "opus" -> "audio/ogg"
    else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(e) ?: "application/octet-stream"
}

/** A folder of the laptop as it was when it was opened. */
data class Shelf(val name: String, val path: String, val up: String?, val list: List<Item>)

/** A file on its way between the two. */
class Move(val name: String, val size: Long, val up: Boolean, val photo: Boolean = false, val id: String = UUID.randomUUID().toString()) {
    var done by mutableLongStateOf(0L)
    /** waits, goes, done, failed */
    var state by mutableStateOf("waits")
    var note by mutableStateOf("")
    var uri by mutableStateOf<Uri?>(null)
    val over get() = state == "done" || state == "failed"
    val part get() = if (size > 0) (done / size.toFloat()).coerceIn(0f, 1f) else null

    // From the laptop.
    internal var path = ""
    internal var folder = ""
    internal var offer = false
    // From this phone.
    internal var from: Uri? = null
    internal var nth = 1
    internal var of = 1
    @Volatile internal var stopped = false
}

/**
 * Files of any size in both directions, one after the other. If the connection breaks, each goes on where it stopped as
 * soon as the laptop is near again. A service keeps the app running meanwhile.
 */
object Moves {
    val list = mutableStateListOf<Move>()
    private val worker = Executors.newSingleThreadExecutor()
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    /** How long it waits for the laptop to come back. */
    private const val WAIT = 30 * 60_000L

    val busy get() = list.any { !it.over }

    /** Gets files or whole folders. */
    fun get(c: Context, items: List<Item>, folder: String = "") = add(c, items.map { i -> Move(i.name.substringAfterLast('/'), i.size, false).apply { path = i.path; this.folder = listOf(folder, i.name.substringBeforeLast('/', "")).filter { it.isNotEmpty() }.joinToString("/") } })

    /** Gets a file that the laptop offered. */
    fun offered(c: Context, id: String, name: String, size: Long) { if (list.none { it.id == id && !it.over }) add(c, listOf(Move(name, size, false, id = id).apply { offer = true })) }

    fun send(c: Context, uris: List<Uri>) = add(c, uris.map { u -> about(c, u).let { (n, s) -> Move(n, s, true).apply { from = u } } }.number())

    /** One file made here, such as a scan. */
    fun send(c: Context, f: java.io.File, name: String) = add(c, listOf(Move(name, f.length(), true).apply { from = Uri.fromFile(f) }))

    /** Everything in a folder of this phone, with its folders. */
    fun sendFolder(c: Context, tree: Uri) = Laptop.pool.execute {
        val out = ArrayList<Move>()
        val r = c.contentResolver
        fun walk(id: String, folder: String) {
            val kids = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id)
            val want = arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_MIME_TYPE, DocumentsContract.Document.COLUMN_SIZE)
            r.query(kids, want, null, null, null)?.use {
                while (it.moveToNext() && out.size < 5000) {
                    val name = it.getString(1) ?: continue
                    if (it.getString(2) == DocumentsContract.Document.MIME_TYPE_DIR) walk(it.getString(0), "$folder/$name")
                    else out += Move(name, if (it.isNull(3)) -1 else it.getLong(3), true).apply { from = DocumentsContract.buildDocumentUriUsingTree(tree, it.getString(0)); this.folder = folder }
                }
            }
        }
        val top = DocumentsContract.getTreeDocumentId(tree)
        runCatching { walk(top, top.substringAfterLast('/').substringAfterLast(':').ifEmpty { "Folder" }) }.onFailure { Log.w("LinkAgent", "folder: $it") }
        main.post { add(c, out.number()) }
    }

    private fun List<Move>.number() = onEachIndexed { i, m -> m.nth = i + 1; m.of = size }

    private fun about(c: Context, u: Uri): Pair<String, Long> {
        var name = "file"
        var size = -1L
        runCatching {
            c.contentResolver.query(u, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use {
                if (it.moveToFirst()) { name = it.getString(0) ?: name; if (!it.isNull(1)) size = it.getLong(1) }
            }
        }
        return name to size
    }

    private fun add(c: Context, l: List<Move>) {
        if (l.isEmpty()) return
        val app = c.applicationContext
        list.removeAll { it.over }
        list.addAll(l)
        MoveService.start(app)
        for (m in l) worker.execute { run(app, m) }
    }

    fun stop(m: Move) {
        m.stopped = true
        Laptop.pool.execute { Native.ask("halt", "id" to m.id) }
        if (m.state == "waits") end(m, "failed", "Stopped")
    }

    fun again(c: Context, m: Move) {
        list.remove(m)
        val n = Move(m.name, m.size, m.up, m.photo, m.id).apply { path = m.path; folder = m.folder; offer = m.offer; from = m.from; nth = m.nth; of = m.of; uri = m.uri }
        add(c, listOf(n))
    }

    fun clear() { list.removeAll { it.over } }

    private fun end(m: Move, state: String, note: String = "") { main.post { m.note = note; m.state = state } }

    private fun run(c: Context, m: Move) {
        if (m.stopped) return
        main.post { m.state = "goes"; m.note = "" }
        val until = System.currentTimeMillis() + WAIT
        var last = "The laptop is not near."
        while (!m.stopped && System.currentTimeMillis() < until) {
            val r = try { if (m.up) push(c, m) else pull(c, m) } catch (e: Exception) { Log.w("LinkAgent", "file: $e"); return end(m, "failed", e.message ?: "$e") }
            val msg = r.optString("msg")
            when (r.getString("state")) {
                "done" -> { end(m, "done", msg); if (m.offer) m.uri?.let { People.arrived(c, m.id, it, m.name) }; return }
                "cut" -> break
                "refused" -> if ("still busy" !in msg) { drop(c, m); return end(m, "failed", msg) }
                else -> {}
            }
            last = msg.ifEmpty { last }
            main.post { m.note = "Waits for the laptop, then goes on" }
            Thread.sleep(3000)
            Laptop.get(c).near()
        }
        drop(c, m)
        end(m, "failed", if (m.stopped) "Stopped" else last)
    }

    /** Nothing half of it stays behind. */
    private fun drop(c: Context, m: Move) {
        if (m.up) Laptop.get(c).dropped(m.id) else m.uri?.let { u -> runCatching { c.contentResolver.delete(u, null, null) }; main.post { m.uri = null } }
    }

    private fun <T> watched(m: Move, fd: ParcelFileDescriptor, at: (ParcelFileDescriptor) -> Long, job: (Int) -> T): T {
        val eye = fd.dup()
        var on = true
        val t = Thread {
            while (on) {
                runCatching { at(eye) }.onSuccess { n -> main.post { m.done = n } }
                Thread.sleep(400)
            }
        }.apply { isDaemon = true; start() }
        try { return job(fd.detachFd()) } finally {
            on = false
            t.join()
            eye.close()
        }
    }

    private fun pull(c: Context, m: Move): JSONObject {
        val r = c.contentResolver
        val to = m.uri ?: run {
            val v = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, m.name)
                put(MediaStore.Downloads.MIME_TYPE, kind(m.name))
                put(MediaStore.Downloads.RELATIVE_PATH, listOf("Download/LinkAgent", m.folder).filter { it.isNotEmpty() }.joinToString("/"))
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            (r.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, v) ?: throw IOException("This phone could not save the file.")).also { u -> m.uri = u }
        }
        val fd = r.openFileDescriptor(to, "wa") ?: throw IOException("This phone could not save the file.")
        val have = Os.fstat(fd.fileDescriptor).st_size
        val ask = JSONObject().put("t", "pull").put("id", m.id).put("path", m.path).put("at", have)
        val a = watched(m, fd, { Os.fstat(it.fileDescriptor).st_size }) { n -> Laptop.get(c).move("pull", ask, n) }
        if (a.getString("state") == "done") {
            r.update(to, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
            a.put("msg", "In Download/LinkAgent")
        }
        return a
    }

    private fun push(c: Context, m: Move): JSONObject {
        val u = m.from!!
        var fd = if (u.scheme == "file") ParcelFileDescriptor.open(java.io.File(u.path!!), ParcelFileDescriptor.MODE_READ_ONLY)
            else c.contentResolver.openFileDescriptor(u, "r") ?: throw IOException("That file cannot be read.")
        var size = if (m.size >= 0) m.size else fd.statSize
        if (size < 0) {
            // The app that has it does not say how big it is, so it is copied first.
            val tmp = java.io.File.createTempFile("file", null, c.cacheDir)
            ParcelFileDescriptor.AutoCloseInputStream(fd).use { i -> tmp.outputStream().use { i.copyTo(it) } }
            fd = ParcelFileDescriptor.open(tmp, ParcelFileDescriptor.MODE_READ_ONLY)
            tmp.delete()
            size = fd.statSize
        }
        val ask = JSONObject().put("t", "push").put("id", m.id).put("name", m.name).put("folder", m.folder).put("size", size).put("kind", if (m.photo) "photo" else "").put("nth", m.nth).put("of", m.of)
        return watched(m, fd, { Os.lseek(it.fileDescriptor, 0, OsConstants.SEEK_CUR) }) { n -> Laptop.get(c).move("push", ask, n) }
    }
}

/** Keeps the app running while files are on their way, and shows how far they are. */
class MoveService : Service() {
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    override fun onBind(i: Intent?) = null

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        if (i?.action == "stop") Moves.list.filter { !it.over }.forEach(Moves::stop)
        show()
        main.removeCallbacksAndMessages(null)
        main.postDelayed(::look, 700)
        return START_NOT_STICKY
    }

    private fun look() {
        if (!Moves.busy) { stopForeground(STOP_FOREGROUND_REMOVE); stopSelf(); return }
        show()
        main.postDelayed(::look, 1000)
    }

    private fun show() {
        val l = Moves.list
        val now = l.firstOrNull { it.state == "goes" } ?: l.firstOrNull { !it.over }
        val left = l.count { !it.over }
        val open = PendingIntent.getActivity(this, 60, Intent(this, MainActivity::class.java).putExtra("page", "files"), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val stop = PendingIntent.getService(this, 61, Intent(this, MoveService::class.java).setAction("stop"), PendingIntent.FLAG_IMMUTABLE)
        val n = Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.ic_note).setContentIntent(open).setOngoing(true).setOnlyAlertOnce(true)
            .setContentTitle(if (now == null) "Files" else (if (now.up) "Sending " else "Getting ") + now.name)
            .setContentText(now?.note?.ifEmpty { null } ?: if (left > 1) "$left files left" else now?.let { Job.size(it.done) + " of " + Job.size(it.size) })
            .setProgress(1000, ((now?.part ?: 0f) * 1000).toInt(), now?.part == null)
            .addAction(Notification.Action.Builder(null, "Stop", stop).build()).build()
        runCatching {
            if (Build.VERSION.SDK_INT >= 29) startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC) else startForeground(ID, n)
        }.onFailure { Log.w("LinkAgent", "files: $it") }
    }

    override fun onTimeout(startId: Int) { stopSelf() }

    companion object {
        private const val CHANNEL = "files"
        private const val ID = 60

        fun start(c: Context) {
            c.getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel(CHANNEL, "Files on their way", NotificationManager.IMPORTANCE_LOW))
            runCatching { c.startForegroundService(Intent(c, MoveService::class.java)) }.onFailure { Log.w("LinkAgent", "files: $it") }
        }
    }
}

private fun day(at: Long) = java.time.Instant.ofEpochSecond(at).atZone(java.time.ZoneId.systemDefault()).let {
    val now = java.time.LocalDate.now()
    val how = if (it.toLocalDate() == now) "HH:mm" else if (it.year == now.year) "d MMM" else "d MMM yyyy"
    java.time.format.DateTimeFormatter.ofPattern(how).format(it)
}

/** The laptop's folders. Tapping a file asks what to do with it. */
@Composable
fun FilesPage(v: View, a: Acts) {
    var at by remember { mutableStateOf<Shelf?>(null) }
    var bad by remember { mutableStateOf("") }
    var loading by remember { mutableStateOf(true) }
    // Which way the pages slide.
    var deeper by remember { mutableStateOf(true) }
    fun go(path: String, down: Boolean = true) {
        loading = true
        bad = ""
        a.folder(path) { s, e -> loading = false; if (s != null) { deeper = down; at = s } else bad = e }
    }
    LaunchedEffect(Unit) { go(v.folder) }
    val back = { val s = at; if (s == null || s.path.isEmpty()) v.page = Page.MAIN else go(s.up ?: "", false) }
    androidx.activity.compose.BackHandler { back() }
    LaunchedEffect(at) { at?.let { v.folder = it.path } }
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(8.dp, 14.dp, 16.dp, 8.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            Round(Draw.BACK, "Back", back = androidx.compose.ui.graphics.Color.Transparent) { back() }
            Column(Modifier.weight(1f)) {
                T(at?.name ?: "Files", Modifier.semantics { heading() }, size = 24f, weight = 650, lines = 1)
                at?.takeIf { it.path.isNotEmpty() }?.let { s ->
                    val n = s.list.size
                    T(if (n == 1) "1 item" else "$n items", size = 13f, color = Ink.dim)
                }
            }
            val s = at
            if (s != null && s.path.isNotEmpty() && s.list.isNotEmpty()) Round(Draw.DOWN, "Get the whole folder") { a.getFolder(s) }
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            AnimatedContent(at, transitionSpec = {
                val d = if (deeper) 1 else -1
                (slideInHorizontally { it / 5 * d } + fadeIn()) togetherWith (slideOutHorizontally { -it / 5 * d } + fadeOut())
            }, label = "folder") { s ->
                if (s != null) LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(12.dp, 4.dp, 12.dp, 20.dp)) {
                    if (s.list.isEmpty()) item { T("This folder is empty.", Modifier.fillMaxWidth().padding(top = 60.dp), color = Ink.dim, align = TextAlign.Center) }
                    items(s.list, { it.path }) { i ->
                        Row(Modifier.fillMaxWidth().heightIn(min = 62.dp).press(null, RoundedCornerShape(16.dp)) { if (i.dir) go(i.path) else a.file(i) }.padding(10.dp, 8.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                            Box(Modifier.size(44.dp).background(if (i.dir) Ink.button else Ink.card, RoundedCornerShape(14.dp)), Alignment.Center) { Icon(i.icon, color = Ink.accent) }
                            Column(Modifier.weight(1f)) {
                                T(i.name, size = 16f, weight = 500, lines = 2)
                                if (!i.dir) T("${Job.size(i.size)} · ${day(i.at)}", size = 13f, color = Ink.dim)
                            }
                            if (i.dir) Icon(Draw.NEXT, color = Ink.line, size = 18.dp)
                        }
                    }
                }
            }
            if (bad.isNotEmpty() || (at == null && loading)) Column(Modifier.fillMaxSize().background(Ink.back).padding(32.dp), Arrangement.spacedBy(14.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                if (bad.isEmpty()) { Working(); T("Looking at the laptop", color = Ink.soft) }
                else { T(bad, color = Ink.soft, align = TextAlign.Center); Btn("Try again") { go(v.folder) } }
            }
        }
        MovesBar(a)
        Row(Modifier.fillMaxWidth().padding(16.dp, 8.dp, 16.dp, 12.dp), Arrangement.spacedBy(10.dp)) {
            Btn("Send files", Modifier.weight(1f), Kind.STRONG, Draw.SEND, 52.dp) { a.more(More.FILE_SEND) }
            Btn("Send a folder", Modifier.weight(1f), height = 52.dp) { a.more(More.FOLDER_SEND) }
        }
    }
}

/** What is on its way, small enough to stay out of the way. */
@Composable
fun MovesBar(a: Acts) {
    val l = Moves.list
    AnimatedVisibility(l.isNotEmpty()) {
        val m = l.firstOrNull { it.state == "goes" } ?: l.lastOrNull { it.state == "failed" } ?: l.lastOrNull() ?: return@AnimatedVisibility
        val left = l.count { !it.over }
        Column(Modifier.fillMaxWidth().padding(16.dp, 4.dp).background(Ink.card, RoundedCornerShape(20.dp)).padding(16.dp, 10.dp, 8.dp, 12.dp), Arrangement.spacedBy(8.dp)) {
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    T(m.name, size = 15f, weight = 600, lines = 1)
                    val how = when {
                        m.note.isNotEmpty() -> m.note
                        m.state == "done" -> if (m.up) "On the laptop" else "On this phone"
                        else -> Job.size(m.done) + (if (m.size > 0) " of ${Job.size(m.size)}" else "") + if (left > 1) ", ${left - 1} more" else ""
                    }
                    T(how, size = 13f, color = if (m.state == "failed") Ink.bad else Ink.dim, lines = 2)
                }
                if (m.state == "done" && !m.up && m.uri != null) Btn("Open", kind = Kind.OUTLINE, height = 40.dp) { a.open(m) }
                if (m.state == "failed" && m.note != "Stopped") Btn("Again", kind = Kind.OUTLINE, height = 40.dp) { a.again(m) }
                Round(Draw.CLOSE, if (m.over) "Hide" else "Stop", back = androidx.compose.ui.graphics.Color.Transparent) { if (m.over) Moves.clear() else l.filter { !it.over }.forEach(Moves::stop) }
            }
            if (!m.over) Dots((m.part ?: 0f) * 100, Modifier.fillMaxWidth().padding(end = 8.dp).semantics { contentDescription = "${((m.part ?: 0f) * 100).toInt()} percent" }, columns = 50)
        }
    }
}
