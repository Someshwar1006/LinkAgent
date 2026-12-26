package app.linkagent

import android.Manifest.permission.CALL_PHONE
import android.Manifest.permission.READ_CONTACTS
import android.accessibilityservice.AccessibilityService
import android.annotation.SuppressLint
import android.app.KeyguardManager
import android.content.ClipData
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.provider.ContactsContract
import android.provider.Settings
import android.telecom.TelecomManager
import android.util.Log
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Whom the owner of this phone knows, and how to reach them when the laptop asks for it. The laptop only learns the names,
 * so that "text mum" can be understood there. Numbers stay on this phone.
 */
object People {
    private const val WHATS = "vnd.android.cursor.item/vnd.com.whatsapp.profile"
    private const val PART = 200
    private fun has(c: Context, p: String) = c.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED
    fun allowed(c: Context) = Sms.allowed(c) && has(c, CALL_PHONE)

    private class One(val id: Long, val name: String, val star: Boolean)

    private fun <T> rows(c: Context, at: Uri, what: Array<String>, where: String?, args: Array<String>?, take: (android.database.Cursor) -> T?): List<T> {
        val l = ArrayList<T>()
        runCatching { c.contentResolver.query(at, what, where, args, null)?.use { while (it.moveToNext() && l.size < 8000) take(it)?.let(l::add) } }.onFailure { Log.w("LinkAgent", "people: $it") }
        return l
    }

    /** Contact number to the address WhatsApp has for it. */
    private fun addresses(c: Context): Map<Long, String> = rows(c, ContactsContract.Data.CONTENT_URI, arrayOf(ContactsContract.Data.CONTACT_ID, ContactsContract.Data.DATA1),
        "${ContactsContract.Data.MIMETYPE}=?", arrayOf(WHATS)) { val to = it.getString(1); if (to != null && to.endsWith("@s.whatsapp.net")) it.getLong(0) to to else null }.toMap()

    private var looked = 0L

    /** The laptop is near: it gets the names if they changed. */
    fun tell(c: Context, lap: Laptop) {
        val now = SystemClock.elapsedRealtime()
        synchronized(this) { if (!has(c, READ_CONTACTS) || looked != 0L && now - looked < 600_000) return; looked = now }
        val apps = addresses(c)
        val l = rows(c, ContactsContract.Contacts.CONTENT_URI, arrayOf(ContactsContract.Contacts._ID, ContactsContract.Contacts.DISPLAY_NAME, ContactsContract.Contacts.STARRED),
            "${ContactsContract.Contacts.HAS_PHONE_NUMBER}=1", null) { val n = it.getString(1)?.trim(); if (n.isNullOrEmpty()) null else One(it.getLong(0), n, it.getInt(2) == 1) }
        if (l.isEmpty()) return
        val all = l.map { p -> JSONObject().put("name", p.name.take(80)).apply { if (p.id in apps) put("whats", true); if (p.star) put("star", true) } }
        val store = Store.get(c)
        val hash = "${store.laptop?.optString("id")} ${all.joinToString().hashCode()}"
        if (store["people"] == hash) return
        val parts = all.chunked(PART)
        for ((i, p) in parts.withIndex()) {
            val m = JSONObject().put("t", "people").put("id", "p$i").put("first", i == 0).put("last", i == parts.size - 1).put("list", JSONArray(p))
            if (!lap.near(m)) { synchronized(this) { looked = 0 }; return }
        }
        store["people"] = hash
    }

    private fun locked(c: Context) = c.getSystemService(KeyguardManager::class.java).isKeyguardLocked

    /** The address of [who] in WhatsApp and the name, or what is wrong. */
    private fun address(c: Context, who: String): Triple<String?, String, String> {
        val number = who.filterNot { it in " -()+" }
        if (Regex("\\d{7,15}").matches(number)) return Triple("$number@s.whatsapp.net", who, "")
        if (!has(c, READ_CONTACTS)) return Triple(null, who, c.getString(R.string.people_off))
        val (p, bad) = Sms.choose(who, Sms.find(c, who))
        if (p == null) return Triple(null, who, bad)
        return Triple(addresses(c)[p.id], p.name, "${p.name} has no WhatsApp on the number in your contacts. Say \"sms ${p.name}\" and the words to send it as an SMS. Nothing was sent.")
    }

    /** WhatsApp is on this phone. */
    fun whats(c: Context): Boolean = installed(c) != null

    private fun installed(c: Context) = listOf("com.whatsapp", "com.whatsapp.w4b").firstOrNull { c.packageManager.getLaunchIntentForPackage(it) != null }

    /** Sends [text] to [who] with WhatsApp and says how that went. Waits for it. */
    fun whatsapp(c: Context, who: String, text: String): String {
        // An open or an earlier conversation takes an answer without WhatsApp being opened.
        if (AlarmListener.write(who, text)) return "WhatsApp has it, for $who: \"$text\""
        val app = installed(c) ?: return "WhatsApp is not on this phone, so nothing was sent."
        val (to, name, bad) = address(c, who)
        if (to == null) return bad
        if (name != who && AlarmListener.write(name, text)) return "WhatsApp has it, for $name: \"$text\""
        val i = Intent(Intent.ACTION_VIEW, Uri.parse("https://api.whatsapp.com/send").buildUpon().appendQueryParameter("phone", to.substringBefore('@')).appendQueryParameter("text", text).build()).setPackage(app)
        return open(c, i, text, "Send to $name", text, name)
    }

    /** Opens WhatsApp with everything filled in. Send is pressed by [Hand] if the user allowed that, otherwise by the user. */
    private fun open(c: Context, i: Intent, text: String?, title: String, about: String, name: String): String {
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val shut = locked(c)
        if (Hand.on && !shut) {
            val went = Hand.press(text) { c.startActivity(i) }
            return if (went) "Sent to $name in WhatsApp." else "The chat with $name is open on your phone with everything filled in, but I could not press Send. Tap it there."
        }
        Handoff.show(c, title, about, i)
        return if (shut) "Your phone is locked, so it waits there: tap the notification to send it to $name."
        else "It is ready on your phone. Tap Send there, to $name."
    }

    /** Calls [who] right away. Returns what is wrong, or null. */
    @SuppressLint("MissingPermission")
    fun call(c: Context, who: String): String? {
        val (name, to, bad) = Sms.number(c, who)
        if (to == null) return bad.replace("nothing was sent", "there is nobody to call").replace(" Nothing was sent.", "")
        if (!has(c, CALL_PHONE)) {
            Handoff.show(c, "Call $name", to, Intent(Intent.ACTION_DIAL, Uri.fromParts("tel", to, null)))
            return "LinkAgent may not make calls on this phone yet. The number of $name is ready there, tap it. To allow it for next time: LinkAgent, Settings, Finish setting up."
        }
        CallReceiver.out(c, name)
        return runCatching { c.getSystemService(TelecomManager::class.java).placeCall(Uri.fromParts("tel", to, null), Bundle()) }.exceptionOrNull()?.let {
            CallReceiver.reset(c)
            "Your phone did not make the call: ${it.message}"
        }
    }

    // A file from the laptop that goes on to somebody: its number there, and to whom.
    private val wanted = HashMap<String, String>()
    private val here = LinkedHashMap<String, Pair<Uri, String>>()

    fun share(c: Context, who: String, id: String) {
        val f = synchronized(this) { here.remove(id) ?: run { wanted[id] = who; null } }
        if (f != null) give(c, who, f.first, f.second) else runCatching { Laptop.get(c).offers() }
    }

    /** A file the laptop offered has arrived. */
    fun arrived(c: Context, id: String, uri: Uri, name: String) {
        val who = synchronized(this) { wanted.remove(id) ?: run { here[id] = uri to name; if (here.size > 10) here.remove(here.keys.first()); null } } ?: return
        Laptop.pool.execute { give(c, who, uri, name) }
    }

    private fun give(c: Context, who: String, uri: Uri, file: String) {
        val app = installed(c) ?: return Ringing.say(c, "WhatsApp is not on this phone. $file is in its Download folder.")
        val (to, name, bad) = address(c, who)
        if (to == null) return Ringing.say(c, "$bad $file is in your phone's Download folder.")
        val i = Intent(Intent.ACTION_SEND).setType(kind(file)).putExtra(Intent.EXTRA_STREAM, uri).putExtra("jid", to).setPackage(app).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        i.clipData = ClipData.newRawUri(file, uri)
        Ringing.say(c, open(c, i, null, "Send $file to $name", "Tap to send it with WhatsApp", name))
    }
}

/**
 * Presses Send in WhatsApp, and nothing else: only for some seconds after the user approved a message on the laptop, and only
 * if the words in the chat are the approved ones. Android calls this accessibility. It does nothing until the user turns it on.
 */
class Hand : AccessibilityService() {
    override fun onServiceConnected() { it = this }
    override fun onUnbind(i: Intent?): Boolean { it = null; return false }
    override fun onInterrupt() {}

    override fun onAccessibilityEvent(e: AccessibilityEvent?) = look()

    private fun look() {
        val j = job ?: return
        if (SystemClock.elapsedRealtime() > j.until) { job = null; return }
        val root = rootInActiveWindow ?: return
        val app = root.packageName?.toString() ?: return
        if (app != "com.whatsapp" && app != "com.whatsapp.w4b") return
        fun one(id: String): AccessibilityNodeInfo? = root.findAccessibilityNodeInfosByViewId("$app:id/$id").firstOrNull()
        if (j.text != null && one("entry")?.text?.toString()?.trim() != j.text.trim()) return
        val send = one("send") ?: return
        if (!send.isEnabled || !send.performAction(AccessibilityNodeInfo.ACTION_CLICK)) return
        job = null
        j.done.countDown()
    }

    private class Job(val text: String?, val until: Long) { val done = CountDownLatch(1) }

    companion object {
        @Volatile private var it: Hand? = null
        @Volatile private var job: Job? = null
        val on get() = it != null
        private const val PATIENCE = 12_000L

        /** Whether it is switched on in Android's settings. */
        fun allowed(c: Context) = Settings.Secure.getString(c.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES).orEmpty().split(':')
            .any { ComponentName.unflattenFromString(it) == ComponentName(c, Hand::class.java) }

        /** Does [open], and presses Send as soon as it is there. With [text] only if that is what the chat has. */
        fun press(text: String?, open: () -> Unit): Boolean {
            val me = it ?: return false
            val j = Job(text, SystemClock.elapsedRealtime() + PATIENCE)
            job = j
            if (runCatching(open).onFailure { Log.w("LinkAgent", "open: $it") }.isFailure) { job = null; return false }
            // Some screens settle without another event.
            for (n in 0 until (PATIENCE / 500).toInt()) {
                if (j.done.await(500, TimeUnit.MILLISECONDS)) return true
                me.mainExecutor.execute { me.look() }
            }
            job = null
            return j.done.count == 0L
        }
    }
}
