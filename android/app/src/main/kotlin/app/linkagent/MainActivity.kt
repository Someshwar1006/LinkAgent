package app.linkagent

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.text.format.DateUtils
import android.util.Log
import android.view.ContextThemeWrapper
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.inputmethod.EditorInfo
import android.widget.BaseAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.PopupMenu
import android.widget.TextView
import org.json.JSONArray
import java.util.concurrent.Executors

class MainActivity : Activity() {
    private val work = Executors.newSingleThreadExecutor()
    private lateinit var store: Store
    private lateinit var laptop: Laptop
    private var entries: List<Entry> = emptyList()

    private fun <T : View> id(i: Int): T = findViewById(i)
    private val quick = listOf(
        "Volume −" to "volume down", "Volume +" to "volume up", "Mute" to "mute", "Unmute" to "unmute",
        "Lock" to "lock", "Reminders" to "reminders",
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
        id<ListView>(R.id.history).adapter = rows
        show(store.laptop == null)
    }

    override fun onResume() {
        super.onResume()
        store.changed = { runOnUiThread { refresh() } }
        laptop.reached = { w -> runOnUiThread { reached(w) } }
        refresh()
        if (store.laptop != null) {
            check()
            laptop.follow()
        }
    }

    override fun onPause() {
        store.changed = null
        laptop.reached = null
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
    }

    private fun status(text: Int, color: Int) {
        id<TextView>(R.id.status).setText(text)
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
            laptop.check()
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
            id != text && id.matches(Regex("[0-9a-f]{12}")) -> revoke(id, id)
            Native.ask("parse", "text" to text).getString("state") == "list" -> reminders()
            else -> laptop.send(text)
        }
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
        menu.add(R.string.repair).setOnMenuItemClickListener { show(true); true }
        menu.add(R.string.clear).setOnMenuItemClickListener {
            store.clear(); true
        }
        menu.add(R.string.phones).setOnMenuItemClickListener { phones(); true }
        menu.add(R.string.forget).setOnMenuItemClickListener { forget(); true }
        show()
    }

    private fun forget() {
        AlertDialog.Builder(this).setMessage(getString(R.string.forget_q, store.laptop?.getString("name")))
            .setPositiveButton(R.string.forget_yes) { _, _ -> store.laptop = null; Reminders.get(this).clear(); SyncJob.schedule(this); show(true) }
            .setNegativeButton(R.string.cancel, null).show()
    }

    private val rows = object : BaseAdapter() {
        override fun getCount() = entries.size
        override fun getItem(i: Int) = entries[i]
        override fun getItemId(i: Int) = i.toLong()
        override fun isEnabled(i: Int) = false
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
