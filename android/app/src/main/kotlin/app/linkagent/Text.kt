package app.linkagent

import android.Manifest.permission.READ_CONTACTS
import android.Manifest.permission.SEND_SMS
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.ContactsContract.CommonDataKinds.Phone
import android.telephony.SmsManager
import android.util.Log
import androidx.compose.ui.graphics.toArgb
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** Sends an SMS that was written and approved on the laptop. */
object Sms {
    private fun has(c: Context, p: String) = c.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED
    fun allowed(c: Context) = has(c, SEND_SMS) && has(c, READ_CONTACTS)

    data class Person(val id: Long, val name: String, val number: String, val mobile: Boolean)

    /** Who is meant by [who]: one person, or what to say instead. */
    fun choose(who: String, l: List<Person>): Pair<Person?, String> {
        val low = who.trim().lowercase()
        fun words(s: String) = s.lowercase().split(Regex("[^\\p{L}\\p{N}]+")).filter { it.isNotEmpty() }
        val exact = l.filter { it.name.trim().lowercase() == low }
        val whole = l.filter { p -> words(low).let { w -> w.isNotEmpty() && words(p.name).containsAll(w) } }
        val fit = exact.ifEmpty { whole }
        val people = fit.groupBy { it.id }
        return when (people.size) {
            0 -> null to "There is no \"$who\" in this phone's contacts, so nothing was sent."
            1 -> fit.sortedByDescending { it.mobile }.first() to ""
            else -> null to "There are ${people.size} people like that: ${people.values.map { it[0].name }.distinct().take(5).joinToString(", ")}. Say the full name. Nothing was sent."
        }
    }

    fun find(c: Context, who: String): List<Person> {
        val first = who.trim().split(' ').first()
        val at = Uri.withAppendedPath(Phone.CONTENT_FILTER_URI, Uri.encode(first))
        val l = ArrayList<Person>()
        c.contentResolver.query(at, arrayOf(Phone.CONTACT_ID, Phone.DISPLAY_NAME, Phone.NUMBER, Phone.TYPE), null, null, null)?.use {
            while (it.moveToNext() && l.size < 200) l += Person(it.getLong(0), it.getString(1) ?: "", it.getString(2) ?: continue, it.getInt(3) == Phone.TYPE_MOBILE)
        }
        return l
    }

    /** The name and the number of [who], or what is wrong. */
    fun number(c: Context, who: String): Triple<String, String?, String> {
        val number = who.filterNot { it in " -()" }
        if (Regex("\\+?\\d{3,15}").matches(number)) return Triple(number, number, "")
        if (!has(c, READ_CONTACTS)) return Triple(who, null, c.getString(R.string.people_off))
        return choose(who, find(c, who)).let { (p, bad) -> if (p == null) Triple(who, null, bad) else Triple(p.name, p.number, "") }
    }

    /** Shows the number, ready to be called. Returns what is wrong, or null. */
    fun dial(c: Context, who: String): String? {
        val (name, to, bad) = number(c, who)
        if (to == null) return bad.replace("nothing was sent", "there is nobody to call").replace(" Nothing was sent.", "")
        Handoff.show(c, "Call $name", to, Intent(Intent.ACTION_DIAL, Uri.fromParts("tel", to, null)))
        return null
    }

    /** Returns how it went. Waits until the network took it. */
    fun send(c: Context, who: String, text: String): String {
        if (!allowed(c)) return c.getString(R.string.people_off)
        val (name, to, wrong) = number(c, who)
        if (to == null) return wrong
        val sms = if (Build.VERSION.SDK_INT >= 31) c.getSystemService(SmsManager::class.java) else @Suppress("DEPRECATION") SmsManager.getDefault()
        val parts = sms.divideMessage(text)
        val what = "app.linkagent.SENT.${SystemClock.elapsedRealtimeNanos()}"
        val all = CountDownLatch(parts.size)
        var bad = 0
        val r = object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) { if (resultCode != android.app.Activity.RESULT_OK) bad = resultCode; all.countDown() }
        }
        if (Build.VERSION.SDK_INT >= 33) c.registerReceiver(r, IntentFilter(what), Context.RECEIVER_NOT_EXPORTED) else c.registerReceiver(r, IntentFilter(what))
        return try {
            val sent = parts.indices.mapTo(ArrayList()) { PendingIntent.getBroadcast(c, 40 + it, Intent(what).setPackage(c.packageName), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_ONE_SHOT) }
            sms.sendMultipartTextMessage(to, null, parts, sent, null)
            val done = all.await(40, TimeUnit.SECONDS)
            when {
                !done -> "The SMS to $name is on its way, but the network has not confirmed it."
                bad != 0 -> "The SMS to $name was not sent. The phone network refused it ($bad)."
                else -> "The SMS to $name was sent."
            }
        } catch (e: Exception) {
            Log.w("LinkAgent", "sms: $e")
            "The SMS to $name was not sent: ${e.message}"
        } finally {
            c.unregisterReceiver(r)
        }
    }
}

/**
 * Messages that came while the laptop was out of reach. It only counts them, so that "how much did I spend" also knows
 * what was paid outside. Kept in a private file for three days at most.
 */
object Later {
    private const val MOST = 300
    private const val KEEP = 3 * 86_400L
    private fun file(c: Context) = File(c.filesDir, "later.json")
    private fun read(c: Context): List<JSONObject> = runCatching { JSONArray(file(c).readText()).let { a -> List(a.length()) { a.getJSONObject(it) } } }.getOrDefault(emptyList())
    private fun write(c: Context, l: List<JSONObject>) { runCatching { if (l.isEmpty()) file(c).delete() else file(c).writeText(JSONArray(l).toString()) } }

    @Synchronized fun put(c: Context, m: JSONObject) {
        if (m.has("code") && !m.isNull("code")) return
        val now = System.currentTimeMillis() / 1000
        write(c, (read(c).filter { now - it.getLong("at") < KEEP && it.getString("id") != m.getString("id") } + (if (m.has("at")) m else m.put("at", now))).takeLast(MOST))
    }

    /** Read or removed on this phone in the meantime. Payments still count, so only answerable ones are dropped. */
    @Synchronized fun gone(c: Context, id: String) { val l = read(c); if (l.any { it.getString("id") == id && it.optBoolean("reply") }) write(c, l.filterNot { it.getString("id") == id }) }

    /** The laptop is near again. */
    @Synchronized fun send(c: Context, lap: Laptop) {
        var l = read(c)
        if (l.isEmpty()) return
        while (l.isNotEmpty() && lap.near(l[0])) l = l.drop(1)
        write(c, l)
    }

    fun any(c: Context) = file(c).exists()
}

/** Goes on here with what was open on the laptop, or the other way round. */
object Handoff {
    /** Those that stand in for YouTube, the preferred one first. */
    private val TUBES = listOf("app.revanced.android.youtube", "app.rvx.android.youtube")
    private fun tube(u: Uri) = u.host?.removePrefix("www.")?.removePrefix("m.").let { it == "youtu.be" || it == "youtube.com" }
    private fun mine(c: Context) = TUBES.firstOrNull { c.packageManager.getLaunchIntentForPackage(it) != null }

    /** Android lets no app in the background open another one, so there it is a notification to tap. */
    fun open(c: Context, title: String, url: String) {
        val u = Uri.parse(url)
        if (u.scheme != "https" && u.scheme != "http") return
        val i = Intent(Intent.ACTION_VIEW, u)
        if (tube(u)) mine(c)?.let(i::setPackage)
        show(c, "Continue on this phone", title.ifEmpty { u.host ?: "" }, i)
    }

    fun show(c: Context, title: String, text: String, i: Intent) {
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Talk.get(c).watchers > 0 && runCatching { c.startActivity(i) }.isSuccess) return
        val notes = c.getSystemService(NotificationManager::class.java)
        notes.createNotificationChannel(NotificationChannel("laptop", c.getString(R.string.channel), NotificationManager.IMPORTANCE_HIGH))
        val go = PendingIntent.getActivity(c, 41, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        notes.notify("go on", 1, Notification.Builder(c, "laptop").setSmallIcon(R.drawable.ic_note).setColor(Ink.accent.toArgb())
            .setContentTitle(title).setContentText(text).setContentIntent(go).setAutoCancel(true).build())
    }

    private fun session(c: Context, app: String): MediaController? = runCatching {
        c.getSystemService(MediaSessionManager::class.java).getActiveSessions(ComponentName(c, AlarmListener::class.java)).firstOrNull { it.packageName == app }
    }.getOrNull()

    /** A shared YouTube link says nothing about the place in the video. The player on this phone does, and it pauses. */
    fun link(c: Context, url: String): String {
        val u = Uri.parse(url)
        val host = u.host?.removePrefix("www.")?.removePrefix("m.") ?: return url
        if (host != "youtu.be" && host != "youtube.com" || u.isOpaque || u.getQueryParameter("t") != null) return url
        val s = (TUBES + "com.google.android.youtube").firstNotNullOfOrNull { session(c, it) } ?: return url
        val p = s.playbackState ?: return url
        val at = p.position + if (p.state == PlaybackState.STATE_PLAYING) ((SystemClock.elapsedRealtime() - p.lastPositionUpdateTime) * p.playbackSpeed).toLong() else 0
        runCatching { s.transportControls.pause() }
        return if (at < 5000) url else u.buildUpon().appendQueryParameter("t", "${at / 1000}s").build().toString()
    }
}
