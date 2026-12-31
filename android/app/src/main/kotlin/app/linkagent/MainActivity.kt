package app.linkagent

import android.Manifest
import android.app.WallpaperManager
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.content.BroadcastReceiver
import android.content.ActivityNotFoundException
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ActivityInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.media.projection.MediaProjectionManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.os.SystemClock
import android.provider.OpenableColumns
import android.provider.Settings
import android.speech.RecognizerIntent
import android.util.Log
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException

class MainActivity : ComponentActivity(), Acts {
    private val view = View()
    private lateinit var store: Store
    private lateinit var laptop: Laptop
    private lateinit var talk: Talk

    override fun onCreate(saved: Bundle?) {
        val dark = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(dark, dark)
        super.onCreate(saved)
        if (Wall.pic == null) Laptop.pool.execute { Wall.load(applicationContext) }
        store = Store.get(this)
        laptop = Laptop.get(this)
        talk = Talk.get(this)
        view.paired = store.laptop != null
        // Turning the phone makes a new screen, which must not ask for the finger again.
        view.locked = store["lock"] == "1" && saved?.getBoolean("open") != true
        shade()
        setContent { App(talk, view, this) }
        if (Update.begin(this) && view.paired) view.page = Page.UPDATE
        if (saved == null) came(intent)
        // Only Android itself sends this.
        registerReceiver(bond, IntentFilter(BluetoothDevice.ACTION_BOND_STATE_CHANGED))
    }

    override fun onDestroy() {
        super.onDestroy()
        unregisterReceiver(bond)
    }

    override fun onSaveInstanceState(out: Bundle) {
        super.onSaveInstanceState(out)
        out.putBoolean("open", !view.locked && isChangingConfigurations)
    }

    override fun onNewIntent(i: Intent) {
        super.onNewIntent(i)
        came(i)
    }

    /** From the Quick Settings tile, the home screen or another app's "Share". They only open something here, because other apps can start this too. */
    private fun came(i: Intent) {
        if (store.laptop == null) return
        view.page = Page.MAIN
        when (i.action) {
            SPEAK -> speak()
            LISTEN -> { view.page = Page.SOUND }
            DOWNLOADS -> view.tab = Tab.DOWNLOADS
            // Only content that app may hand out, never a path.
            Intent.ACTION_SEND -> {
                @Suppress("DEPRECATION")
                val uri = i.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
                val text = i.getStringExtra(Intent.EXTRA_TEXT)?.trim()
                if (uri?.scheme == "content") offerFiles(listOf(uri))
                else if (!text.isNullOrEmpty()) shared(text)
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                @Suppress("DEPRECATION")
                val l = i.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)?.filter { it.scheme == "content" }
                if (!l.isNullOrEmpty()) offerFiles(l)
            }
            // A magnet link that was tapped in a browser.
            Intent.ACTION_VIEW -> i.dataString?.takeIf { it.startsWith("magnet:?", true) }?.let(::shared)
            TYPE -> { view.tab = Tab.CHAT; view.type = true }
        }
        if (i.getStringExtra("page") == "files") view.page = Page.FILES
        i.action = null
    }

    /** Text from another app: a link can be downloaded or opened there, anything can go to the clipboard. */
    private fun shared(text: String) {
        Regex("magnet:\\?\\S+", RegexOption.IGNORE_CASE).find(text)?.value?.let { m ->
            ask(Ask("Download this on the laptop?", Uri.decode(m.substringAfter("dn=", "").substringBefore('&')).replace('+', ' ').ifEmpty { "A magnet link" }.take(300), listOf(
                "Download it there" to { say("download $m"); view.page = Page.MAIN; view.tab = Tab.DOWNLOADS },
            )))
            return
        }
        val link = Regex("https?://\\S+").find(text)?.value
        // A reel, a video or a page goes straight into the conversation, where the laptop can open it. A file gets the question.
        if (link != null && !link.substringBefore('?').substringAfter("://").substringAfter('/', "").matches(Regex(".*\\.(?!html?$|php$)[A-Za-z0-9]{1,8}"))) {
            view.page = Page.MAIN; view.tab = Tab.CHAT
            laptop.send(link)
            return
        }
        ask(Ask(if (link != null) "Send this link to the laptop?" else "Send this text to the laptop?", text.take(300), listOfNotNull(
            link?.let { "Go on there" to { say("open ${Handoff.link(this, it)}") } },
            link?.let { "Download it there" to { say("download $it"); view.tab = Tab.DOWNLOADS } },
            "Copy it to its clipboard" to { laptop.sendClipboard(link ?: text) },
        )))
    }

    private fun toast(s: String) = runOnUiThread { Toast.makeText(this, s, Toast.LENGTH_LONG).show() }
    private fun ask(a: Ask) = runOnUiThread { if (!isDestroyed) view.asks.add(a) }

    /** Runs [job] off the main thread and hands its result back, unless the screen is gone by then. */
    private fun <T> later(job: () -> T, then: (T) -> Unit) = Laptop.pool.execute {
        val r = job()
        runOnUiThread { if (!isDestroyed) then(r) }
    }

    // ---- What the screens ask for

    override fun say(text: String) {
        val id = text.removePrefix("revoke ")
        when {
            text.matches(Regex("(?i)(send|copy) (my |the )?clipboard to (my |the )?(laptop|computer|pc)")) -> sendClipboard()
            id != text && id.matches(Regex("[0-9a-f]{12}")) -> revoke(id, id)
            else -> {
                val p = Native.ask("parse", "text" to text)
                when {
                    p.getString("state") == "list" -> reminders()
                    p.optString("act") == "listen" -> view.page = Page.SOUND
                    else -> laptop.send(text)
                }
            }
        }
    }

    private val waiting = LinkedHashMap<String, String>()
    private var telling = false

    /** While a finger moves over a slider only its newest value counts. Every press of a button counts. */
    override fun remote(picture: Boolean) = Remote(laptop, picture)

    override fun dispatchKeyEvent(e: android.view.KeyEvent): Boolean {
        val turn = view.slides
        val next = when (e.keyCode) { android.view.KeyEvent.KEYCODE_VOLUME_UP -> true; android.view.KeyEvent.KEYCODE_VOLUME_DOWN -> false; else -> null }
        if (turn == null || next == null) return super.dispatchKeyEvent(e)
        if (e.action == android.view.KeyEvent.ACTION_DOWN && e.repeatCount == 0) turn(next)
        return true
    }

    override fun quietly(text: String) {
        val slider = text.trimEnd { it.isDigit() }
        synchronized(waiting) {
            waiting[if (slider != text) slider else "$text ${System.nanoTime()}"] = text
            if (telling) return
            telling = true
        }
        Laptop.pool.execute {
            while (true) {
                val next = synchronized(waiting) { waiting.keys.firstOrNull()?.let(waiting::remove).also { if (it == null) telling = false } } ?: break
                runCatching {
                    val r = laptop.command(next)
                    if (r != null && !r.optBoolean("ok")) toast(r.optString("msg").ifEmpty { "The laptop did not answer." })
                    if (r == null && talk.way != Way.RELAY) toast("The laptop cannot be reached.")
                }.onFailure { Log.w("LinkAgent", "quietly: $it") }
            }
        }
    }

    override fun pick(q: Question, n: Int?) = laptop.pick(q, n)

    override fun job(id: String, act: String) = later({
        runCatching { laptop.quiet(JSONObject().put("t", "job").put("id", "j").put("job", id).put("act", act)) }.getOrNull()
    }) { r ->
        if (r != null && !r.optBoolean("ok")) toast(r.optString("msg"))
        else if (r == null && talk.way != Way.RELAY) toast("The laptop cannot be reached.")
    }

    /** Android's own speech recognition. The words land in the box, to be checked before sending. */
    override fun speak() {
        if (Hearing.possible(this)) {
            if (CallReceiver.allowed(this, Manifest.permission.RECORD_AUDIO)) view.page = Page.VOICE else voiceAllowed.launch(arrayOf(Manifest.permission.RECORD_AUDIO))
            return
        }
        val i = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            .putExtra(RecognizerIntent.EXTRA_PROMPT, getString(R.string.hint))
        try { speech.launch(i) } catch (e: ActivityNotFoundException) { toast(getString(R.string.no_speech)) }
    }

    private val voiceAllowed = registerForActivityResult(RequestMultiplePermissions()) { if (it.isNotEmpty() && it.values.all { ok -> ok }) view.page = Page.VOICE else toast("Without the microphone I cannot hear you.") }
    private val speech = registerForActivityResult(StartActivityForResult()) { r ->
        r.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()?.let {
            view.tab = Tab.CHAT
            view.draft = TextFieldValue(it, TextRange(it.length))
        }
    }

    override fun add() = ask(Ask("Send something", options = listOf(
        "Photos or files" to { more(More.FILE_SEND) },
        "A whole folder" to { more(More.FOLDER_SEND) },
        "What I copied on this phone" to { sendClipboard() },
        "Get what I copied on the laptop" to { laptop.send("send my clipboard to my phone") },
    ), strong = false))

    override fun load(name: String, size: Long): ImageBitmap? = laptop.picture(name, size)?.let { BitmapFactory.decodeFile(it.path)?.asImageBitmap() }

    override fun play(x: Picture) = Sounds.tap(this, x)

    override fun look(): Shot? {
        if (!store.visible) return null
        val o = laptop.look()
        val f = laptop.picture(o.getString("name"), o.getLong("size")) ?: throw IOException("The picture did not arrive.")
        // On the graphics chip, because a new one comes every second. The file is of no use any more.
        val b = BitmapFactory.decodeFile(f.path, BitmapFactory.Options().apply { inPreferredConfig = Bitmap.Config.HARDWARE })
        f.delete()
        return Shot(b?.asImageBitmap() ?: throw IOException("The picture is damaged."), areas(o.optJSONArray("screens")))
    }

    override fun kernel(all: Boolean, then: (KernelLog?, String) -> Unit) = later({
        runCatching { KernelLog.read(laptop.kernel(all)) to "" }.getOrElse { null to (it.message ?: "The laptop did not answer.") }
    }) { (l, bad) -> then(l, bad) }

    override fun wide(on: Boolean) {
        requestedOrientation = if (on) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        window.insetsController?.apply {
            systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            if (on) hide(WindowInsets.Type.systemBars()) else show(WindowInsets.Type.systemBars())
        }
        if (on) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }

    override fun turn() {
        requestedOrientation = if (requestedOrientation == ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE) ActivityInfo.SCREEN_ORIENTATION_PORTRAIT else ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
    }

    override fun scan() = code.launch(Intent(this, ScanActivity::class.java))
    private val code = registerForActivityResult(StartActivityForResult()) { r ->
        r.data?.getStringExtra("code")?.let(::pair)
        r.data?.getStringExtra("error")?.let { view.pairing = it; view.pairBad = true }
    }

    override fun paste() = ask(Ask("Type or paste the code", "./linkagent pair --text shows it as text.", listOf("Pair" to {}), field = "LINKAGENT:1:…", typed = ::pair))

    private fun pair(code: String) {
        view.pairing = getString(R.string.pairing)
        view.pairBad = false
        val name = Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL
        later({ laptop.pair(code, name) }) { error ->
            if (error != null) { view.pairing = error; view.pairBad = true; return@later }
            view.pairing = ""
            LinkService.look(this)
            refresh()
            view.page = Page.MAIN
            view.welcome = true
            view.paired = true
        }
    }

    override fun begin() {
        view.tab = Tab.CHAT
        view.welcome = false
        // Needed from Android 13 on, for progress and late answers.
        if (Build.VERSION.SDK_INT >= 33) allow.launch(arrayOf(Manifest.permission.POST_NOTIFICATIONS))
        check()
    }

    // ---- Files and clipboard

    /** Asks before sending what another app shared. */
    private fun offerFiles(l: List<Uri>) {
        var name = "file"
        runCatching { contentResolver.query(l[0], arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) name = it.getString(0) ?: name } }
        ask(Ask("Send this to ${store.laptop?.getString("name")}?", if (l.size == 1) name else "$name and ${l.size - 1} more", listOf("Send" to { sendFiles(l) })))
    }

    private fun sendFiles(l: List<Uri>) { if (l.isNotEmpty()) { Moves.send(this, l); view.page = Page.FILES } }

    private val many = registerForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments()) { sendFiles(it) }
    private val tree = registerForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree()) { u -> if (u != null) Moves.sendFolder(this, u) }

    override fun folder(path: String, then: (Shelf?, String) -> Unit) = later({ laptop.folder(path) }) { (s, bad) -> then(s, bad) }

    override fun getFolder(s: Shelf) = ask(Ask("Get \"${s.name}\"?", "The whole folder goes to Download/LinkAgent on this phone.", listOf("Get it" to {
        later({ laptop.folder(s.path, true) }) { (all, bad) ->
            if (all == null) toast(bad)
            else {
                val size = all.list.sumOf { it.size }
                val free = android.os.StatFs(filesDir.path).availableBytes
                if (size + 500_000_000 > free) toast("That is ${Job.size(size)}, and this phone has ${Job.size(free)} left.")
                else if (size < 300_000_000) Moves.get(this, all.list, s.name)
                else ask(Ask("That is ${Job.size(size)}", "${all.list.size} files", listOf("Get them" to { Moves.get(this, all.list, s.name) })))
            }
        }
        Unit
    })))

    override fun file(i: Item) = ask(Ask(i.name, Job.size(i.size), listOfNotNull(
        if (i.type().startsWith("video/")) "Watch it here" to { watch(i) } else null,
        "Save on this phone" to { Moves.get(this, listOf(i)) },
        if (i.shows) "Open on the laptop" to { later({ laptop.show(i.path) }) { toast(it) } } else null,
    )))

    override fun open(m: Move) {
        val i = Intent(Intent.ACTION_VIEW).setDataAndType(m.uri ?: return, kind(m.name)).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        runCatching { startActivity(i) }.onFailure { toast("No app here opens this kind of file.") }
    }

    override fun watch(i: Item) { view.film = i }

    override fun lend(i: Item) {
        val go = Intent(Intent.ACTION_VIEW).setDataAndType(FilmProvider.uri(i), kind(i.name)).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        runCatching { startActivity(Intent.createChooser(go, null)) }.onFailure { toast("No app here plays this kind of video.") }
    }

    override fun update() {
        if (Update.stage == Update.Stage.FAILED && !Update.allowed(this)) open(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName")))
        Update.start(this)
    }

    override fun again(m: Move) = Moves.again(this, m)

    private val offers = HashSet<String>()

    /** The laptop has a file for this phone. Leaving the question open asks again next time. */
    private fun offered(o: JSONObject) {
        if (isDestroyed || !offers.add(o.getString("id"))) return
        ask(Ask("Save this file from the laptop?", "${o.getString("name")}, ${Job.size(o.getLong("size"))}",
            listOf("Save" to { laptop.fetch(o); Unit }, "No, thanks" to { laptop.decline(o); Unit }), no = null, gone = { offers.remove(o.getString("id")) }))
    }

    private fun sendClipboard() {
        val text = getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString()
        if (text.isNullOrEmpty()) toast(getString(R.string.clip_empty))
        else if (text.toByteArray().size > 30_000) toast(getString(R.string.clip_big))
        else { store["copied"] = "${stamp()}"; view.copied = false; laptop.sendClipboard(text) }
    }

    /** When something was copied here, by another app. Only that is asked, so Android tells nobody that it was read. */
    private fun stamp(): Long = getSystemService(ClipboardManager::class.java).primaryClipDescription?.takeIf { it.label != "LinkAgent" && it.hasMimeType("text/*") }?.timestamp ?: 0

    override fun onWindowFocusChanged(on: Boolean) {
        super.onWindowFocusChanged(on)
        // An hour later nobody means it any more.
        if (on) stamp().let { view.copied = it > System.currentTimeMillis() - 3_600_000 && "$it" != store["copied"] }
    }

    // ---- Everything else

    override fun more(what: More) {
        when (what) {
            More.REMINDERS -> reminders()
            More.CHIME -> chime()
            More.SOUND -> view.page = Page.SOUND
            More.FILE_SEND -> many.launch(arrayOf("*/*"))
            More.FOLDER_SEND -> tree.launch(null)
            More.CLIP_SEND -> sendClipboard()
            More.CLIP_GET -> ask(Ask("Clipboard", options = listOf(
                "Get what I copied on the laptop" to { laptop.send("send my clipboard to my phone"); view.tab = Tab.CHAT },
                "Send what I copied here" to { sendClipboard(); view.tab = Tab.CHAT }), strong = false))
            More.FIND_FILE -> ask(Ask("Find a file on the laptop", options = listOf("Find" to {}), field = "Part of its name", typed = { say("find file $it"); view.tab = Tab.CHAT }))
            More.CALLS -> if (view.switches[what] == true) flip("calls", false) else {
                store["calls"] = null
                if (CallReceiver.NEEDED.all { CallReceiver.allowed(this, it) }) refresh()
                else ask(Ask(getString(R.string.calls), getString(R.string.calls_text), listOf("Go on" to { allow.launch(CallReceiver.NEEDED) })))
            }
            More.ALARMS -> if (listening()) flip("alarms", view.switches[what] != true) else access("alarms", R.string.alarms, R.string.alarms_text)
            More.NOTES -> if (listening()) flip("notes", view.switches[what] != true) else access("notes", R.string.notes, R.string.notes_text)
            More.FILE -> flip("auto_files", view.switches[what] != true)
            More.AI -> { view.page = Page.MAIN; view.tab = Tab.CHAT; laptop.send("ai usage") }
            More.PHONES -> phones()
            More.PAIR -> { view.pairing = ""; view.page = Page.PAIR }
            More.CLEAR -> ask(Ask("Clear the conversation?", "Only on this phone. The laptop keeps its own.", listOf("Clear" to { talk.clear(); view.page = Page.MAIN })))
            More.FORGET -> ask(Ask("Forget ${store.laptop?.getString("name")}?", getString(R.string.forget_q, store.laptop?.getString("name")), listOf("Forget" to {
                store.laptop = null; Reminders.get(this).clear(); talk.forget(); SyncJob.schedule(this); LinkService.look(this); view.paired = false; view.name = ""; view.page = Page.MAIN
            })))
            More.LINK -> { flip("link", view.switches[what] != true); LinkService.look(this) }
            More.LOCK -> if (view.locked) unlock { view.locked = false } else unlock { flip("lock", view.switches[what] != true); shade() }
            More.DESK -> ask(Ask("Charger display", "Android shows it by itself while the phone charges, if LinkAgent is chosen as the screen saver.", listOf(
                "Choose it as screen saver" to { open(Intent(Settings.ACTION_DREAM_SETTINGS)) },
                "Show it now" to { startActivity(Intent(this, DeskActivity::class.java)) })))
            More.WINDOWS -> when {
                !Apps.mayDebug(this) -> ask(Ask("Phone apps without the cable", "This needs the cable once. Connect the phone to the laptop, switch on USB debugging in Android's developer options, and run this on the laptop:\n\n./linkagent phone-apps wifi", listOf("Okay" to {})))
                else -> { flip("windows", view.switches[what] != true); Laptop.pool.execute { Apps.debug(this, true) } }
            }
            More.WALLPAPER -> open(Intent(WallpaperManager.ACTION_CHANGE_LIVE_WALLPAPER)
                .putExtra(WallpaperManager.EXTRA_LIVE_WALLPAPER_COMPONENT, ComponentName(this, ScenePaper::class.java)))
        }
    }

    private fun open(i: Intent) { runCatching { startActivity(i) }.onFailure { toast("This phone has no such setting.") } }
    private fun flip(name: String, on: Boolean) { store[name] = if (on) "1" else "0"; refresh() }
    private fun listening() = AlarmListener.allowed(this)

    /** Android's own switch for reading notifications. */
    private fun access(name: String, title: Int, text: Int) = ask(Ask(getString(title), getString(text), listOf(getString(R.string.open_settings) to {
        store[name] = "1"
        // Straight to LinkAgent's own switch, where Android has that page.
        val mine = Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS)
            .putExtra(Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME, ComponentName(this, AlarmListener::class.java).flattenToString())
        runCatching { startActivity(mine) }.onFailure { open(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)) }
    })))

    // ---- What only the user can allow

    /** Without these the connection breaks or nothing is heard of the laptop, so they do not wait to be found. */
    private fun urge() {
        if (view.locked || view.asks.isNotEmpty() || !view.paired || view.welcome) return
        val s = view.steps.firstOrNull { it.due(this) } ?: return
        ask(Ask(s.title, s.why, listOf((if (s == Step.AWAKE) "Go on" else getString(R.string.open_settings)) to { step(s) }), no = "Later"))
    }

    override fun car(what: String, on: Boolean) {
        store[what] = if (on) "1" else "0"
        if (on && what == "car") {
            if (!Near.get(this).blue.allowed) blueSeen.launch(Manifest.permission.BLUETOOTH_CONNECT) else Drive.first(this)
            if (!listening()) store["car_messages"] = "0"
        }
        if (on && what == "ears" && !Near.get(this).blue.allowed) blueSeen.launch(Manifest.permission.BLUETOOTH_CONNECT)
        if (on && (what == "car_messages" || what == "ears") && !listening()) { store[what] = "0"; access("notes", R.string.notes, R.string.notes_text) }
        if (on && what == "car_voice" && !CallReceiver.allowed(this, Manifest.permission.RECORD_AUDIO)) heard.launch(Manifest.permission.RECORD_AUDIO)
        LinkService.look(this)
        Drive.turn++
    }

    private val blueSeen = registerForActivityResult(RequestPermission()) { Drive.first(this); Drive.turn++ }
    private val heard = registerForActivityResult(RequestPermission()) { ok -> if (!ok) store["car_voice"] = "0"; LinkService.look(this); Drive.turn++ }

    override fun step(s: Step) = when (s) {
        Step.NEW -> { view.page = Page.UPDATE; if (Update.stage != Update.Stage.DONE) update() else Unit }
        Step.SHOW -> open(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName))
        Step.AWAKE -> open(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName")))
        Step.NOTES -> if (listening()) flip("notes", true) else access("notes", R.string.notes, R.string.notes_text)
        Step.SPOT -> open(Intent(Settings.ACTION_MANAGE_WRITE_SETTINGS, Uri.parse("package:$packageName")))
        Step.BLUE -> blue()
        Step.TEXT -> allow.launch(arrayOf(Manifest.permission.READ_CONTACTS, Manifest.permission.SEND_SMS, Manifest.permission.CALL_PHONE))
        Step.ALARM -> open(Intent("android.settings.MANAGE_APP_USE_FULL_SCREEN_INTENT", Uri.parse("package:$packageName")))
    }

    private val blueAllowed = registerForActivityResult(RequestMultiplePermissions()) { refresh(); if (Near.get(this).blue.allowed) blue() }
    private val blueOn = registerForActivityResult(StartActivityForResult()) { if (it.resultCode == RESULT_OK) blue() }

    /** Pairs this phone with the laptop over Bluetooth. Android and the laptop both show a number to compare. */
    private fun blue() {
        val b = Near.get(this).blue
        if (!b.allowed) return blueAllowed.launch(arrayOf(Manifest.permission.BLUETOOTH_CONNECT))
        if (b.adapter == null) return toast("This phone has no Bluetooth.")
        if (b.adapter?.isEnabled != true) return blueOn.launch(Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE))
        // Before the laptop is asked, since it then forgets this phone.
        if (b.paired && !anew) return tried()
        if (b.pairing) return toast("The two are pairing. Confirm the number on both screens.")
        toast("Look at both screens. They show the same number to confirm.")
        later({ laptop.blue() }) { (ok, said) ->
            if (!ok) { anew = false; return@later toast(said) }
            store["blue"] = said
            if (b.paired) return@later if (anew) unpair(b) else tried()
            anew = false
            if (runCatching { b.device()?.createBond() }.getOrNull() != true) toast("Android did not start the pairing. Please try again.")
        }
    }

    /** The two are to be paired from the start, because one of them has forgotten the other. */
    private var anew = false

    override fun pairBlue() {
        if (!Near.get(this).blue.paired) return blue()
        ask(Ask("Pair again?", "The two are paired. Start over only if Bluetooth does not work: phone and laptop forget each other, and you confirm a new number on both.",
            listOf("Start over" to { anew = Near.get(this).blue.paired; blue() })))
    }

    private fun unpair(b: Blue) {
        // Android has no public way for this. Where it refuses, its own settings can do it.
        val ok = runCatching { b.device()!!.let { it.javaClass.getMethod("removeBond").invoke(it) as Boolean } }.getOrDefault(false)
        if (ok) return
        anew = false
        ask(Ask("Remove the laptop first", "In Android's Bluetooth settings tap the wheel beside ${store.laptop?.getString("name") ?: "the laptop"}, then Unpair. After that come back and tap Pair again.",
            listOf("Open the settings" to { startActivity(Intent(Settings.ACTION_BLUETOOTH_SETTINGS)) })))
    }

    /** Whether it works shows only by doing it. */
    private fun tried() = later({ val b = Near.get(this).blue; (0 until 3).any { b.again(); b.reach() || run { Thread.sleep(1500); false } } }) { ok ->
        toast(if (ok) "Bluetooth works. The laptop stays reachable without Wi-Fi." else "Paired, but the laptop did not answer over Bluetooth. If that stays so, tap \u201cHaving trouble?\u201d.")
        refresh()
    }

    private val bond = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            @Suppress("DEPRECATION")
            val d = i.getParcelableExtra<BluetoothDevice>(BluetoothDevice.EXTRA_DEVICE)
            if (d == null || d.address != store["blue"]) return
            val now = i.getIntExtra(BluetoothDevice.EXTRA_BOND_STATE, 0)
            val was = i.getIntExtra(BluetoothDevice.EXTRA_PREVIOUS_BOND_STATE, 0)
            if (now == BluetoothDevice.BOND_NONE && anew) { anew = false; blue() }
            else if (now == BluetoothDevice.BOND_BONDED) tried()
            else if (now == BluetoothDevice.BOND_NONE && was == BluetoothDevice.BOND_BONDING) toast("The pairing was not confirmed on both sides. Please try again.")
        }
    }

    private val allow = registerForActivityResult(RequestMultiplePermissions()) { refresh() }

    private fun refresh() {
        if (!SoundService.on) Share.silence(this, false)
        view.name = store.laptop?.getString("name") ?: ""
        view.switches = mapOf(
            More.CALLS to (store["calls"] != "0" && CallReceiver.NEEDED.all { CallReceiver.allowed(this, it) }),
            More.ALARMS to (listening() && store["alarms"] != "0"), More.NOTES to (listening() && store["notes"] == "1"),
            More.WINDOWS to (Apps.mayDebug(this) && store["windows"] == "1"),
            More.FILE to (store["auto_files"] == "1"), More.LOCK to (store["lock"] == "1"), More.LINK to (store["link"] != "0"),
        )
        view.steps = if (store.laptop == null) emptyList() else Step.entries.filter { it.missing(this) }
        Share.look(this)
    }

    /** Tap one to hear it. It is chosen at once, and the question stays until the last word. */
    private fun chime() {
        val now = Notes.sound(this)
        ask(Ask("Notification sound", "Tap one to hear it. The last one you tap stays.", Notes.SOUNDS.map { (id, name) -> (if (id == now) "$name, chosen" else name) to { Notes.choose(this, id); chime() } }, strong = false, no = "Done"))
    }

    /** The reminders this phone knows. Works without a connection. */
    private fun reminders() = later({
        val r = Reminders.get(this)
        val list = r.upcoming()
        val lines = Native.ask("describe", "list" to JSONArray(list)).getJSONArray("lines")
        list.mapIndexed { i, it -> it.getString("id") to if (r.waiting(it.getString("id"))) getString(R.string.not_yet, lines.getString(i)) else lines.getString(i) }
    }) { list ->
        ask(Ask("Reminders", if (list.isEmpty()) "None yet. Write for example: remind me at 6pm to call home" else "Tap one to cancel it.", list.map { (id, line) ->
            line to {
                ask(Ask("Cancel this reminder on all devices?", line, listOf(getString(R.string.cancel_yes) to {
                    Laptop.pool.execute {
                        Reminders.get(this).cancel(id)
                        SyncJob.schedule(this)
                        runCatching { laptop.sync() }.onFailure { Log.i("LinkAgent", "sync later: $it") }
                    }
                }), no = getString(R.string.keep_it)))
            }
        }, strong = false, no = getString(R.string.close)))
    }

    /** Lists the phones the laptop trusts, so a lost one can be locked out from here. */
    private fun phones() = later({ runCatching { laptop.command("paired phones") }.getOrNull() }) { r ->
        val list = r?.optString("msg").orEmpty().lines().map { it.split("  ") }.filter { it.size >= 2 && it[0].length == 12 }
        if (list.isEmpty()) return@later toast("This works on the same Wi-Fi as the laptop.")
        val names = list.map { if (it[0] == store["id"]) getString(R.string.this_phone, it[1]) else it[1] }
        ask(Ask("Paired phones", "Tap one to lock it out.", list.indices.map { i -> names[i] to { revoke(list[i][0], names[i]) } }, strong = false))
    }

    private fun revoke(id: String, name: String) =
        ask(Ask("Lock out $name?", getString(R.string.remove_q, name), listOf(getString(R.string.remove_yes) to { laptop.send("revoke $id"); Unit })))

    // ---- Sound

    override fun sound(way: Sound) {
        if (way != Sound.HERE) HearService.stop(this)
        if (way != Sound.THERE && SoundService.on) SoundService.stop(this)
        val blue = Near.get(this).blue.paired
        // Also when this phone does not look connected: Android is slow to notice.
        if (way == Sound.NONE && blue) tune(false)
        when (way) {
            // First this phone's sound comes back, or the laptop's would go to the laptop.
            Sound.HERE -> if (!Share.toPhone) {
                if (!blue) HearService.start(this)
                else { toast("Connecting the sound"); later({ laptop.tune(false); Thread.sleep(1200) }) { Share.look(this); HearService.start(this) } }
            }
            Sound.THERE -> if (!Share.toLaptop) {
                // Over Bluetooth Android asks nothing. The other way is for a laptop without it.
                if (blue) tune(true)
                else ask(Ask("This phone's sound on the laptop", "Pair the two over Bluetooth once, and the laptop works like a speaker, without a question from Android.",
                    listOf("Pair over Bluetooth" to { pairBlue() }, "Use the Wi-Fi this time" to { record(true) })))
            }
            Sound.NONE -> {}
        }
    }

    override fun soundBack() {
        HearService.stop(this)
        if (SoundService.on) SoundService.stop(this)
        toast("Bringing the sound back")
        later({ if (Near.get(this).blue.paired) laptop.tune(false); Thread.sleep(1200) }) {
            Share.loud(this)
            Share.look(this)
            toast(if (Share.blue) "Android still sends it to the laptop. Tap the laptop in Android's Bluetooth settings and switch off Media audio." else "The sound is back on this phone.")
        }
    }

    override suspend fun ping(): Int? = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { runCatching { laptop.beat() }.getOrNull() }
    override suspend fun reconnect(): Boolean = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { runCatching { laptop.anew() }.getOrDefault(false) }

    private fun tune(on: Boolean) {
        if (on) toast("Connecting the sound")
        later({ laptop.tune(on).also { if (it == null) Thread.sleep(1500) } }) { wrong ->
            if (wrong != null) toast(wrong)
            Share.look(this)
        }
    }

    override fun share(on: Boolean) {
        Share.setAuto(this, on)
        // Android tells only apps with this permission that headphones connected.
        if (on && Build.VERSION.SDK_INT >= 31) allow.launch(arrayOf(Manifest.permission.BLUETOOTH_CONNECT))
    }

    override fun mic() { if (SoundService.on) SoundService.stop(this) else record(false) }

    private fun record(apps: Boolean) {
        // Turning the phone meanwhile makes a new screen, which must not fall back to the microphone.
        store["record"] = if (apps) "apps" else "mic"
        if (CallReceiver.allowed(this, Manifest.permission.RECORD_AUDIO)) capture() else micAllowed.launch(arrayOf(Manifest.permission.RECORD_AUDIO))
    }

    private val micAllowed = registerForActivityResult(RequestMultiplePermissions()) { if (it.values.all { ok -> ok } && it.isNotEmpty()) capture() else toast(getString(R.string.sound_denied)) }

    private fun capture() {
        if (store["record"] != "apps") return SoundService.start(this)
        projection.launch(getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent())
    }

    private val projection = registerForActivityResult(StartActivityForResult()) { r -> r.data?.takeIf { _ -> r.resultCode == RESULT_OK }?.let { SoundService.start(this, r.resultCode, it) } }

    // ---- The lock

    private var left = 0L

    /** Nothing of the conversation shows in the list of recent apps while the lock is on. */
    private fun shade() {
        val on = store["lock"] == "1"
        if (Build.VERSION.SDK_INT >= 33) setRecentsScreenshotEnabled(!on)
        else if (on) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE) else window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }

    private fun unlock(then: () -> Unit) {
        val prompt = BiometricPrompt.Builder(this).setTitle("LinkAgent").setSubtitle("Your laptop is behind this")
            .setAllowedAuthenticators(Authenticators.BIOMETRIC_WEAK or Authenticators.DEVICE_CREDENTIAL).build()
        prompt.authenticate(CancellationSignal(), mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(r: BiometricPrompt.AuthenticationResult) = then()
            override fun onAuthenticationError(code: Int, why: CharSequence) {
                // Without a screen lock on the phone there is nothing to ask for, and nobody must be locked out by that.
                if (code == BiometricPrompt.BIOMETRIC_ERROR_NO_DEVICE_CREDENTIAL || code == BiometricPrompt.BIOMETRIC_ERROR_NO_BIOMETRICS) {
                    store["lock"] = null; view.locked = false; refresh(); toast("Set a screen lock on this phone first.")
                }
            }
        })
    }

    // ---- Coming and going

    override fun onStart() {
        super.onStart()
        if (store["lock"] == "1" && left > 0 && SystemClock.elapsedRealtime() - left > 30_000) view.locked = true
        store.visible = true
        if (left > 0 && SystemClock.elapsedRealtime() - left > 60_000) view.back++
        LinkService.look(this)
        talk.watch()
        laptop.offered = { o -> runOnUiThread { offered(o) } }
        if (view.locked) unlock { view.locked = false; urge() }
        if (store.laptop != null) check()
    }

    override fun onResume() {
        super.onResume()
        Update.show = { startActivity(it) }
        refresh()
        urge()
    }

    override fun onStop() {
        super.onStop()
        // Nobody could stop it from outside the app.
        Sounds.pause()
        Update.show = null
        left = SystemClock.elapsedRealtime()
        store.visible = false
        talk.leave()
        laptop.offered = null
    }

    private fun check() = Laptop.pool.execute {
        Reminders.get(this).ring()
        // Mail, reminders and offered files. The conversation itself comes with Talk.
        runCatching { laptop.check() }.onFailure { Log.w("LinkAgent", "check: $it") }
        SyncJob.schedule(this)
        runCatching { PushReceiver.register(this) }.onFailure { Log.w("LinkAgent", "push: $it") }
        runCatching { Apps.tell(this) }.onFailure { Log.w("LinkAgent", "apps: $it") }
    }

    companion object {
        const val TYPE = "app.linkagent.TYPE"
        const val LISTEN = "app.linkagent.LISTEN"
        const val SPEAK = "app.linkagent.SPEAK"
        const val DOWNLOADS = "app.linkagent.DOWNLOADS"
    }
}
