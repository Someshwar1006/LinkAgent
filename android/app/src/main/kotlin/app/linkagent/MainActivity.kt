package app.linkagent

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.text.format.DateUtils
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
import java.util.concurrent.Executors

class MainActivity : Activity() {
    private val work = Executors.newSingleThreadExecutor()
    private lateinit var store: Store
    private lateinit var laptop: Laptop
    private lateinit var entries: MutableList<Entry>

    private fun <T : View> id(i: Int): T = findViewById(i)
    private val quick = listOf(
        "Volume −" to "volume down", "Volume +" to "volume up", "Mute" to "mute", "Unmute" to "unmute",
        "Lock" to "lock", "Reminders" to "reminders",
    )

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        store = Store(this)
        laptop = Laptop(this, store)
        entries = store.history()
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
            b.setOnClickListener { send(command) }
            val size = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, resources.getDimensionPixelSize(R.dimen.touch))
            size.marginEnd = resources.getDimensionPixelSize(R.dimen.gap)
            id<LinearLayout>(R.id.quick).addView(b, size)
        }
        id<ListView>(R.id.history).adapter = rows
        show(store.laptop == null)
    }

    override fun onResume() {
        super.onResume()
        if (store.laptop != null) check()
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
        rows.notifyDataSetChanged()
        id<View>(R.id.empty).visibility = if (entries.isEmpty()) View.VISIBLE else View.GONE
    }

    private fun status(text: Int, color: Int) {
        id<TextView>(R.id.status).setText(text)
        id<View>(R.id.dot).background.mutate().setTint(getColor(color))
    }

    private fun reached(state: String) = when (state) {
        "unreachable" -> status(R.string.away, R.color.bad)
        else -> status(R.string.connected, R.color.good)
    }

    private fun check() {
        status(R.string.looking, R.color.soft)
        later({ laptop.ask(null) }) {
            reached(it.getString("state"))
            // The laptop can say no, for example after this phone was revoked.
            if (it.getString("state") == "refused") id<TextView>(R.id.status).text = it.getString("msg")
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
        val e = Entry(text, getString(R.string.sending), true, System.currentTimeMillis(), pending = true)
        entries.add(e)
        refresh()
        later({ laptop.ask(text) }) { r ->
            val state = r.getString("state")
            reached(state)
            e.pending = false
            e.ok = state == "done" && r.getBoolean("ok")
            e.answer = if (state == "unreachable") "Not sent. The laptop is not reachable." else r.getString("msg")
            store.save(entries)
            refresh()
        }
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
            }
        }
    }

    private fun menu(anchor: View) = PopupMenu(this, anchor).run {
        menu.add(R.string.repair).setOnMenuItemClickListener { show(true); true }
        menu.add(R.string.clear).setOnMenuItemClickListener {
            entries.clear(); store.save(entries); refresh(); true
        }
        menu.add(R.string.forget).setOnMenuItemClickListener { forget(); true }
        show()
    }

    private fun forget() {
        AlertDialog.Builder(this).setMessage(getString(R.string.forget_q, store.laptop?.getString("name")))
            .setPositiveButton(R.string.forget_yes) { _, _ -> store.laptop = null; show(true) }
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
                setTextColor(getColor(if (e.pending) R.color.soft else if (e.ok) R.color.text else R.color.bad))
            }
            return v
        }
    }
}
