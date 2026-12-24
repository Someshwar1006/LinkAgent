package app.linkagent

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.provider.Settings
import android.speech.RecognizerIntent
import android.text.format.DateUtils
import android.text.format.Formatter
import android.util.Log
import android.view.ContextThemeWrapper
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.BaseAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.PopupMenu
import android.widget.TextView
import android.widget.Toast
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.Executors

class MainActivity : Activity() {
    private val work = Executors.newSingleThreadExecutor()
    private lateinit var store: Store
    private lateinit var laptop: Laptop
    private var entries: List<Entry> = emptyList()
    private val asked = HashSet<String>()

    private fun <T : View> id(i: Int): T = findViewById(i)
    private val quick = listOf(
        "Volume −" to "volume down", "Volume +" to "volume up", "Mute" to "mute", "Unmute" to "unmute",
        "Lock" to "lock", "Reminders" to "reminders", "Play/pause" to "play pause", "Next" to "next",
        "Brighter" to "brighter", "Dimmer" to "dimmer", "Battery" to "battery", "Screenshot" to "screenshot",
    )

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        store = Store.get(this)
        laptop = Laptop.get(this)
        setContentView(R.layout.main)
        window.setDecorFitsSystemWindows(false)
        id<View>(R.id.root).setOnApplyWindowInsetsListener { v, all ->
            val i = all.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime())
            v.setPadding(i.left, i.top, i.right, i.bottom)
            WindowInsets.CONSUMED
        }

        id<Button>(R.id.scan).setOnClickListener { scan() }
        id<Button>(R.id.paste).setOnClickListener { paste() }
        id<Button>(R.id.back).setOnClickListener { show(false) }
        id<Button>(R.id.menu).setOnClickListener(::menu)
        id<Button>(R.id.send).setOnClickListener { sendTyped() }
        id<EditText>(R.id.input).setOnEditorActionListener { _, action, _ ->
            (action == EditorInfo.IME_ACTION_SEND).also { if (it) sendTyped() }
        }
        for ((label, command) in quick) {
            val b = Button(ContextThemeWrapper(this, R.style.Chip), null, 0, R.style.Chip)
            b.text = label
            b.setOnClickListener { if (command == "reminders") reminders() else send(command) }
            val size = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, resources.getDimensionPixelSize(R.dimen.touch))
            size.marginEnd = resources.getDimensionPixelSize(R.dimen.gap)
            id<LinearLayout>(R.id.quick).addView(b, size)
        }
        id<View>(R.id.speak).setOnClickListener { speak() }
        id<ListView>(R.id.history).apply {
            adapter = rows
            setOnItemClickListener { _, _, i, _ -> question(entries[i]) }
        }
        show(store.laptop == null)
        if (saved == null) came(intent)
    }

    override fun onNewIntent(i: Intent) {
        super.onNewIntent(i)
        came(i)
    }

    /** From the Quick Settings tile or a home screen shortcut. They only open the command box: other apps can start this too. */
    private fun came(i: Intent) {
        if (store.laptop == null) return
        when (i.action) {
            SPEAK -> speak()
            LISTEN -> sound()
            // Another app's "Share" button. Only content that app may hand out, never a path.
            Intent.ACTION_SEND -> {
                @Suppress("DEPRECATION")
                val uri = i.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
                if (uri?.scheme == "content") offerFile(uri)
            }
            TYPE -> {
                id<EditText>(R.id.input).requestFocus()
                window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE or WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
            }
        }
    }

    /** Android's own speech recognition. The words land in the box, to be checked before sending. */
    private fun speak() {
        val i = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            .putExtra(RecognizerIntent.EXTRA_PROMPT, getString(R.string.hint))
        @Suppress("DEPRECATION")
        try { startActivityForResult(i, 3) } catch (e: ActivityNotFoundException) {
            Toast.makeText(this, R.string.no_speech, Toast.LENGTH_LONG).show()
        }
    }

    /** Asks before sending the file. */
    private fun offerFile(uri: Uri) {
        var name = "file"
        var size = -1L
        runCatching {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use {
                if (it.moveToFirst()) {
                    name = it.getString(0) ?: name
                    if (!it.isNull(1)) size = it.getLong(1)
                }
            }
        }
        if (size > Laptop.MAX_FILE) return Toast.makeText(this, R.string.file_big, Toast.LENGTH_LONG).show()
        val what = if (size < 0) name else "$name (${Formatter.formatShortFileSize(this, size)})"
        AlertDialog.Builder(this).setMessage(getString(R.string.file_send_q, what, store.laptop?.getString("name")))
            .setPositiveButton(R.string.send) { _, _ -> laptop.sendFile(uri, name) }
            .setNegativeButton(R.string.cancel, null).show()
    }

    private val offers = HashSet<String>()

    /** The laptop has a file for this phone. Leaving the question open asks again next time. */
    private fun offered(o: JSONObject) {
        if (isDestroyed || !offers.add(o.getString("id"))) return
        val what = "${o.getString("name")} (${Formatter.formatShortFileSize(this, o.getLong("size"))})"
        AlertDialog.Builder(this).setMessage(getString(R.string.file_get_q, what))
            .setPositiveButton(R.string.file_yes) { _, _ -> laptop.fetch(o) }
            .setNegativeButton(R.string.no) { _, _ -> laptop.decline(o) }
            .setOnCancelListener { offers.remove(o.getString("id")) }.show()
    }

    private var asking: String? = null

    /** Shows the laptop's question in [e], if it is still open. */
    private fun question(e: Entry) {
        val ask = e.ask ?: return
        if (!e.open || asking != null) return
        asking = ask.getString("id")
        val options = ask.getJSONArray("options").let { a -> Array(a.length()) { a.getString(it) } }
        val d = AlertDialog.Builder(this).setOnDismissListener { asking = null }
        if (options.size == 1) d.setMessage(e.answer).setPositiveButton(options[0]) { _, _ -> laptop.pick(e, 0) }
        else d.setTitle(e.answer).setItems(options) { _, i -> laptop.pick(e, i) }
        d.setNegativeButton(R.string.no) { _, _ -> laptop.pick(e, null) }.show()
    }

    override fun onResume() {
        super.onResume()
        store.changed = { runOnUiThread { refresh() } }
        laptop.reached = { w -> runOnUiThread { reached(w) } }
        laptop.offered = { o -> runOnUiThread { offered(o) } }
        refresh()
        if (store.laptop != null) {
            check()
            laptop.follow()
        }
    }

    override fun onPause() {
        store.changed = null
        laptop.reached = null
        laptop.offered = null
        super.onPause()
    }

    override fun onDestroy() {
        work.shutdown()
        super.onDestroy()
    }

    /** Runs [job] off the main thread and hands its result back, unless the screen is gone by then. */
    private fun <T> later(job: () -> T, then: (T) -> Unit) = work.execute {
        val r = job()
        runOnUiThread { if (!isDestroyed) then(r) }
    }

    private fun show(pairing: Boolean) {
        id<View>(R.id.pairing).visibility = if (pairing) View.VISIBLE else View.GONE
        id<View>(R.id.control).visibility = if (pairing) View.GONE else View.VISIBLE
        id<View>(R.id.back).visibility = if (store.laptop != null) View.VISIBLE else View.GONE
        id<TextView>(R.id.pair_status).text = ""
        id<TextView>(R.id.laptop).text = store.laptop?.getString("name")
        refresh()
    }

    private fun refresh() {
        entries = store.entries()
        rows.notifyDataSetChanged()
        id<View>(R.id.empty).visibility = if (entries.isEmpty()) View.VISIBLE else View.GONE
        // The newest question opens by itself, once. Tapping it in the history brings it back.
        entries.lastOrNull { it.open }?.takeIf { it.id !in asked && store.changed != null }?.let { asked.add(it.id); question(it) }
    }

    private fun status(text: Int, color: Int) {
        val more = laptop.status.takeIf { color == R.color.good && it.isNotEmpty() }
        id<TextView>(R.id.status).text = if (more == null) getString(text) else getString(text) + " · " + more
        id<View>(R.id.dot).background.mutate().setTint(getColor(color))
    }

    private fun reached(w: Way) = when (w) {
        Way.LOCAL -> status(R.string.connected, R.color.good)
        Way.RELAY -> status(R.string.by_relay, R.color.good)
        Way.OFFLINE -> status(R.string.offline, R.color.bad)
        Way.NO_RELAY -> status(R.string.away, R.color.bad)
        Way.NO_NETWORK -> status(R.string.no_network, R.color.bad)
        Way.REFUSED -> status(R.string.refused, R.color.bad)
    }

    private fun check() {
        status(R.string.looking, R.color.soft)
        Laptop.pool.execute {
            Reminders.get(this).ring()
            runCatching { laptop.check() }.onFailure { Log.w("LinkAgent", "check: $it") }
            SyncJob.schedule(this)
            runCatching { PushReceiver.register(this) }.onFailure { Log.w("LinkAgent", "push: $it") }
        }
    }

    private fun sendTyped() {
        val box = id<EditText>(R.id.input)
        val text = box.text.toString().trim()
        if (text.isEmpty()) return
        box.text.clear()
        send(text)
    }

    private fun send(text: String) {
        val id = text.removePrefix("revoke ")
        when {
            text.matches(Regex("(?i)(send|copy) (my |the )?clipboard to (my |the )?(laptop|computer|pc)")) -> sendClipboard()
            id != text && id.matches(Regex("[0-9a-f]{12}")) -> revoke(id, id)
            else -> typed(text)
        }
    }

    private fun typed(text: String) {
        val p = Native.ask("parse", "text" to text)
        when {
            p.getString("state") == "list" -> reminders()
            p.optString("act") == "listen" -> sound()
            else -> laptop.send(text)
        }
    }

    private fun sendClipboard() {
        val text = getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString()
        if (text.isNullOrEmpty()) Toast.makeText(this, R.string.clip_empty, Toast.LENGTH_LONG).show()
        else if (text.toByteArray().size > 30_000) Toast.makeText(this, R.string.clip_big, Toast.LENGTH_LONG).show()
        else laptop.sendClipboard(text)
    }

    /** The reminders this phone knows. Works without a connection. */
    private fun reminders() = later({
        val r = Reminders.get(this)
        val list = r.upcoming()
        val lines = Native.ask("describe", "list" to JSONArray(list)).getJSONArray("lines")
        list.mapIndexed { i, it ->
            it.getString("id") to if (r.waiting(it.getString("id"))) getString(R.string.not_yet, lines.getString(i)) else lines.getString(i)
        }
    }) { list ->
        val d = AlertDialog.Builder(this).setTitle(R.string.reminders).setPositiveButton(R.string.close, null)
        if (list.isEmpty()) d.setMessage(R.string.no_reminders)
        else d.setItems(list.map { it.second }.toTypedArray()) { _, i ->
            AlertDialog.Builder(this).setMessage(getString(R.string.cancel_q, list[i].second))
                .setPositiveButton(R.string.cancel_yes) { _, _ ->
                    Laptop.pool.execute {
                        Reminders.get(this).cancel(list[i].first)
                        SyncJob.schedule(this)
                        runCatching { laptop.sync() }.onFailure { Log.i("LinkAgent", "sync later: $it") }
                    }
                }.setNegativeButton(R.string.keep_it, null).show()
        }
        d.show()
    }

    /** Lists the phones the laptop trusts, so a lost one can be locked out from here. */
    private fun phones() = laptop.send("paired phones") { e ->
        val list = e.answer.lines().map { it.split("  ") }.filter { it.size >= 2 && it[0].length == 12 }
        runOnUiThread {
            if (!e.ok || list.isEmpty() || isDestroyed || store.changed == null) return@runOnUiThread
            val names = list.map { if (it[0] == store["id"]) getString(R.string.this_phone, it[1]) else it[1] }
            AlertDialog.Builder(this).setTitle(R.string.remove_which)
                .setItems(names.toTypedArray()) { _, i -> revoke(list[i][0], names[i]) }
                .setNegativeButton(R.string.cancel, null).show()
        }
    }

    private fun revoke(id: String, name: String) {
        AlertDialog.Builder(this).setMessage(getString(R.string.remove_q, name))
            .setPositiveButton(R.string.remove_yes) { _, _ -> laptop.send("revoke $id") }
            .setNegativeButton(R.string.cancel, null).show()
    }

    private fun scan() {
        @Suppress("DEPRECATION") // the replacement needs the AndroidX libraries
        startActivityForResult(Intent(this, ScanActivity::class.java), 1)
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        if (request == 6) {
            if (result == RESULT_OK && data != null) SoundService.start(this, result, data)
            return
        }
        if (request == 4) return data?.data?.let(::offerFile) ?: Unit
        data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()?.let {
            id<EditText>(R.id.input).apply { setText(it); setSelection(it.length) }
        }
        data?.getStringExtra("code")?.let(::pair)
        data?.getStringExtra("error")?.let { id<TextView>(R.id.pair_status).text = it }
    }

    private fun paste() {
        val box = EditText(this).apply { hint = "LINKAGENT:1:…" }
        AlertDialog.Builder(this).setTitle(R.string.paste).setView(box)
            .setPositiveButton(R.string.pair_button) { _, _ -> pair(box.text.toString()) }
            .setNegativeButton(R.string.cancel, null).show()
    }

    private fun pair(code: String) {
        val line = id<TextView>(R.id.pair_status)
        line.setText(R.string.pairing)
        line.setTextColor(getColor(R.color.soft))
        val name = Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL
        later({ laptop.pair(code, name) }) { error ->
            line.setTextColor(getColor(R.color.bad))
            if (error != null) line.text = error else {
                show(false)
                status(R.string.connected, R.color.good)
                // Needed from Android 13 on, for messages and late answers.
                if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 2)
                Laptop.pool.execute { runCatching { PushReceiver.register(this) } }
            }
        }
    }

    private fun menu(anchor: View) = PopupMenu(this, anchor).run {
        menu.add(R.string.clip_send).setOnMenuItemClickListener { sendClipboard(); true }
        menu.add(R.string.clip_get).setOnMenuItemClickListener { laptop.send("send my clipboard to my phone"); true }
        menu.add(R.string.file_pick).setOnMenuItemClickListener {
            val i = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
            @Suppress("DEPRECATION")
            startActivityForResult(i, 4)
            true
        }
        menu.add(R.string.alarms).setOnMenuItemClickListener { alarms(); true }
        menu.add(R.string.calls).setOnMenuItemClickListener { calls(); true }
        if (SoundService.on) menu.add(R.string.sound_stop).setOnMenuItemClickListener { SoundService.stop(this@MainActivity); true }
        else menu.add(R.string.sound).setOnMenuItemClickListener { sound(); true }
        menu.add(R.string.ai_usage).setOnMenuItemClickListener { laptop.send("ai usage"); true }
        menu.add(R.string.repair).setOnMenuItemClickListener { show(true); true }
        menu.add(R.string.clear).setOnMenuItemClickListener {
            store.clear(); true
        }
        menu.add(R.string.phones).setOnMenuItemClickListener { phones(); true }
        menu.add(R.string.forget).setOnMenuItemClickListener { forget(); true }
        show()
    }

    /** Android's own switch for reading notifications. Without it the laptop does not hear about alarms. */
    private fun alarms() {
        AlertDialog.Builder(this).setTitle(R.string.alarms).setMessage(R.string.alarms_text)
            .setPositiveButton(R.string.open_settings) { _, _ -> startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)) }
            .setNegativeButton(R.string.cancel, null).show()
    }

    /** Asked every time, also when the laptop wished for it. */
    private fun sound() {
        if (SoundService.on) return Toast.makeText(this, R.string.sound_on, Toast.LENGTH_LONG).show()
        val which = arrayOf(getString(R.string.sound_mic), getString(R.string.sound_apps))
        AlertDialog.Builder(this).setTitle(getString(R.string.sound_q, store.laptop?.getString("name")))
            .setItems(which) { _, i ->
                apps = i == 1
                if (CallReceiver.allowed(this, Manifest.permission.RECORD_AUDIO)) capture()
                else requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), if (apps) 8 else 7)
            }.setNegativeButton(R.string.cancel, null).show()
    }

    private var apps = false

    private fun capture() {
        if (!apps) return SoundService.start(this)
        @Suppress("DEPRECATION")
        startActivityForResult(getSystemService(MediaProjectionManager::class.java).createScreenCaptureIntent(), 6)
    }

    override fun onRequestPermissionsResult(request: Int, names: Array<out String>, results: IntArray) {
        if (request != 7 && request != 8) return
        // Turning the phone meanwhile makes a new screen, which must not fall back to the microphone.
        apps = request == 8
        if (results.firstOrNull() == PackageManager.PERMISSION_GRANTED) capture()
        else Toast.makeText(this, R.string.sound_denied, Toast.LENGTH_LONG).show()
    }

    private fun calls() {
        if (CallReceiver.NEEDED.all { CallReceiver.allowed(this, it) }) return Toast.makeText(this, R.string.calls_on, Toast.LENGTH_LONG).show()
        AlertDialog.Builder(this).setTitle(R.string.calls).setMessage(R.string.calls_text)
            .setPositiveButton(R.string.next) { _, _ -> requestPermissions(CallReceiver.NEEDED, 5) }
            .setNegativeButton(R.string.cancel, null).show()
    }

    private fun forget() {
        AlertDialog.Builder(this).setMessage(getString(R.string.forget_q, store.laptop?.getString("name")))
            .setPositiveButton(R.string.forget_yes) { _, _ -> store.laptop = null; Reminders.get(this).clear(); SyncJob.schedule(this); show(true) }
            .setNegativeButton(R.string.cancel, null).show()
    }

    companion object {
        const val TYPE = "app.linkagent.TYPE"
        const val LISTEN = "app.linkagent.LISTEN"
        const val SPEAK = "app.linkagent.SPEAK"
    }

    private val rows = object : BaseAdapter() {
        override fun getCount() = entries.size
        override fun getItem(i: Int) = entries[i]
        override fun getItemId(i: Int) = i.toLong()
        override fun isEnabled(i: Int) = entries[i].open
        override fun getView(i: Int, old: View?, parent: ViewGroup): View {
            val v = old ?: layoutInflater.inflate(R.layout.row, parent, false)
            val e = entries[i]
            val time = DateUtils.formatDateTime(this@MainActivity, e.at, DateUtils.FORMAT_SHOW_TIME)
            v.findViewById<TextView>(R.id.said).text = "$time  ${e.said}"
            v.findViewById<TextView>(R.id.answer).apply {
                text = e.answer
                setTextColor(getColor(if (e.waiting) R.color.soft else if (e.ok) R.color.text else R.color.bad))
            }
            return v
        }
    }
}
