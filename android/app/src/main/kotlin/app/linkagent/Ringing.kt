package app.linkagent

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.RingtoneManager
import android.os.Build
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import android.util.Log
import org.json.JSONObject
import java.util.UUID

/** What rings on this phone right now, and how to stop it. The laptop is told, and may answer with "stop" or "snooze". */
object Ringing {
    /** For each ringing, what can be done about it: "stop", "snooze", "answer", "reject" or "hush". */
    private val rings = LinkedHashMap<String, Map<String, () -> Unit>>()
    /** Nothing sensible rings longer. */
    private const val LONGEST = 20 * 60_000L
    private const val LONGEST_CALL = 6 * 3_600_000L

    @Synchronized private fun active(id: String) = id in rings
    val any @Synchronized get() = rings.isNotEmpty()

    /** [kind] is "alarm", "call" for an incoming one, or "talking" once it was answered. */
    fun started(c: Context, id: String, name: String, kind: String, acts: Map<String, () -> Unit>) {
        synchronized(this) { if (rings.put(id, acts) != null) return }
        if (Store.get(c).laptop == null) return
        AwakeJob.start(c)
        val end = System.currentTimeMillis() + if (kind == "talking") LONGEST_CALL else LONGEST
        Laptop.pool.execute {
            runCatching { Laptop.get(c).ringing(id, name, kind, "snooze" in acts) { active(id) && System.currentTimeMillis() < end } }
                .onFailure { Log.w("LinkAgent", "ringing: $it") }
        }
    }

    /** [always] tells the laptop even if this process does not remember the ringing, after a restart of the app. */
    fun ended(c: Context, id: String, always: Boolean = false) {
        synchronized(this) { if (rings.remove(id) == null && !always) return }
        if (Store.get(c).laptop == null) return
        Laptop.pool.execute { Laptop.get(c).news(JSONObject().put("t", "quiet").put("id", id)) }
    }

    /** From the laptop: {id, act, ring}. */
    fun act(c: Context, m: JSONObject) {
        val what = m.getString("act")
        if (what == "wait" || !Store.get(c).firstTime(m.getString("id"))) return
        if (what == "reply" || what == "dismiss") return AlarmListener.answer(m.getString("ring"), if (what == "reply") m.optString("text") else null)
        // The network needs a moment to take an SMS.
        if (what == "text") return Laptop.pool.execute { say(c, Sms.send(c, m.getString("ring"), m.optString("text"))) }
        if (what == "whats") return Laptop.pool.execute { say(c, People.whatsapp(c, m.getString("ring"), m.optString("text"))) }
        if (what == "call") return Laptop.pool.execute { People.call(c, m.getString("ring"))?.let { say(c, it) } }
        if (what == "share") return Laptop.pool.execute { People.share(c, m.getString("ring"), m.optString("text")) }
        if (what == "dial") return Laptop.pool.execute { Sms.dial(c, m.getString("ring"))?.let { say(c, it) } }
        if (what == "awake") return Awake.hold(c, m.optString("text").toLongOrNull() ?: 0)
        if (what == "launch") return launch(c, m.getString("ring"), m.optString("text"))
        if (what == "link") return Handoff.open(c, m.getString("ring"), m.optString("text"))
        // The hotspot takes some seconds, and the line to the laptop does not wait for it.
        if (what.startsWith("spot")) return Laptop.pool.execute { val (ok, text) = run(c, what); if (!ok) say(c, text) else Talk.get(c).poke() }
        val (ok, text) = run(c, what, m.getString("ring"))
        // Good news about ringing arrives there by itself.
        if (!ok || what == "mute" || what == "unmute") say(c, text)
    }

    /** The laptop's sound comes out here. Android may want a tap first while the app is not on the screen. */
    private fun hear(c: Context): Pair<Boolean, String> {
        if (!Laptop.get(c).near()) return false to "The laptop's sound needs the same Wi-Fi or the cable."
        return try {
            HearService.start(c)
            true to c.getString(R.string.done)
        } catch (e: IllegalStateException) {
            Handoff.show(c, "Hear the laptop here", "Tap to start", Intent(c, MainActivity::class.java).putExtra("act", "listen"))
            true to c.getString(R.string.done)
        }
    }

    /** An app that was asked for in the conversation. While LinkAgent is on the screen it may open one, otherwise a tap does. */
    private fun launch(c: Context, app: String, name: String) {
        val i = c.packageManager.getLaunchIntentForPackage(app) ?: return say(c, "$name is not on this phone any more.")
        Handoff.show(c, "Open $name", "Tap to open it", i)
    }

    fun say(c: Context, text: String) = Laptop.pool.execute {
        Laptop.get(c).news(JSONObject().put("t", "said").put("id", UUID.randomUUID().toString()).put("text", text))
    }

    /** Does it, and says how it went. [ring] is empty for "whatever rings". */
    fun run(c: Context, what: String, ring: String = ""): Pair<Boolean, String> {
        val audio = c.getSystemService(AudioManager::class.java)
        return when (what) {
            "find" -> if (Finder.start(c)) true to c.getString(R.string.find_on) else false to c.getString(R.string.find_off)
            "spoton", "spotoff" -> Hotspot.set(c, what == "spoton").let { bad -> (bad == null) to (bad ?: c.getString(R.string.done)) }
            "quieton", "quietoff" -> if (AlarmListener.quiet(what == "quieton")) true to c.getString(R.string.done) else false to c.getString(R.string.quiet_access)
            // Only asks. Nothing is heard until somebody here says yes.
            "listen" -> { SoundService.ask(c); true to c.getString(R.string.sound_asked) }
            "hear" -> hear(c)
            "unhear" -> { HearService.stop(c); true to c.getString(R.string.stopped) }
            "unlisten" -> if (SoundService.stop(c)) true to c.getString(R.string.stopped) else false to c.getString(R.string.sound_none)
            // "Vibrate" is allowed without a permission; full silence would need access to Do Not Disturb.
            "mute", "unmute" -> try {
                audio.ringerMode = if (what == "mute") AudioManager.RINGER_MODE_VIBRATE else AudioManager.RINGER_MODE_NORMAL
                true to c.getString(if (what == "mute") R.string.muted else R.string.unmuted)
            } catch (e: SecurityException) {
                false to c.getString(R.string.dnd)
            }
            else -> {
                val jobs = synchronized(this) { rings.filterKeys { ring.isEmpty() || it == ring }.values.mapNotNull { it[what] } }
                val call = what == "answer" || what == "reject" || what == "hush"
                try {
                    jobs.forEach { it() }
                    if (jobs.isEmpty()) false to c.getString(if (call) R.string.no_call else R.string.no_alarm)
                    else true to c.getString(if (call) R.string.done else if (what == "snooze") R.string.snoozed else R.string.stopped)
                } catch (e: SecurityException) {
                    false to c.getString(R.string.calls_missing)
                }
            }
        }
    }
}

/**
 * From Android 12 on, an app in the background is frozen after some seconds and could not hear the laptop's answer. While
 * something rings, this job keeps it running. Android limits it to a few minutes, which is enough for all but long calls.
 */
class AwakeJob : JobService() {
    override fun onStartJob(p: JobParameters): Boolean {
        Laptop.pool.execute {
            while (Ringing.any && !stopped) Thread.sleep(1000)
            if (!stopped) jobFinished(p, false)
        }
        return true
    }

    @Volatile private var stopped = false
    override fun onStopJob(p: JobParameters): Boolean { stopped = true; return false }

    companion object {
        private const val ID = 3
        fun start(c: Context) {
            if (Build.VERSION.SDK_INT < 31) return
            val s = c.getSystemService(JobScheduler::class.java)
            // Scheduling it again would stop the one that runs.
            if (s.getPendingJob(ID) != null) return
            runCatching {
                s.schedule(JobInfo.Builder(ID, ComponentName(c, AwakeJob::class.java)).setExpedited(true)
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).build())
            }.onFailure { Log.w("LinkAgent", "awake: $it") }
        }
    }
}

/**
 * "Find my phone". A notification that repeats an alarm sound until it is stopped: Android itself plays it, so no
 * service has to run. Alarm sounds also play when the phone is on silent.
 */
object Finder {
    private const val NOTE = 3
    private const val LONGEST = 3 * 60_000L
    private const val ID = "find"

    fun start(c: Context): Boolean {
        val notes = c.getSystemService(NotificationManager::class.java)
        val store = Store.get(c)
        val sound = RingtoneManager.getActualDefaultRingtoneUri(c, RingtoneManager.TYPE_ALARM)
            ?: RingtoneManager.getActualDefaultRingtoneUri(c, RingtoneManager.TYPE_RINGTONE)
        val attributes = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM)
            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build()
        notes.createNotificationChannel(NotificationChannel(ID, c.getString(R.string.find), NotificationManager.IMPORTANCE_HIGH).apply {
            setSound(sound, attributes)
            enableVibration(true)
        })
        if (!notes.areNotificationsEnabled() || notes.getNotificationChannel(ID).importance < NotificationManager.IMPORTANCE_DEFAULT) return false
        val audio = c.getSystemService(AudioManager::class.java)
        // Not overwritten when asked twice, or "loud" would be restored as the old volume.
        if (store["alarm_volume"] == null) store["alarm_volume"] = audio.getStreamVolume(AudioManager.STREAM_ALARM).toString()
        try {
            audio.setStreamVolume(AudioManager.STREAM_ALARM, audio.getStreamMaxVolume(AudioManager.STREAM_ALARM), 0)
        } catch (e: SecurityException) {
            Log.w("LinkAgent", "volume: $e")
        }
        val stop = PendingIntent.getBroadcast(c, 6, Intent(c, FindReceiver::class.java), PendingIntent.FLAG_IMMUTABLE)
        val n = Notification.Builder(c, ID).setSmallIcon(R.drawable.ic_note).setColor(c.getColor(R.color.accent))
            .setContentTitle(c.getString(R.string.find_here)).setContentText(c.getString(R.string.find_text))
            .setCategory(Notification.CATEGORY_ALARM).setOngoing(true).setContentIntent(stop)
            .addAction(Notification.Action.Builder(null, c.getString(R.string.stop), stop).build()).build()
        n.flags = n.flags or Notification.FLAG_INSISTENT
        notes.notify(NOTE, n)
        c.getSystemService(AlarmManager::class.java).setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, System.currentTimeMillis() + LONGEST, stop)
        val app = c.applicationContext
        Ringing.started(app, store["find_id"] ?: UUID.randomUUID().toString().also { store["find_id"] = it }, c.getString(R.string.find), "alarm", mapOf("stop" to { stop(app) }))
        return true
    }

    fun stop(c: Context) {
        c.getSystemService(NotificationManager::class.java).cancel(NOTE)
        c.getSystemService(AlarmManager::class.java)
            .cancel(PendingIntent.getBroadcast(c, 6, Intent(c, FindReceiver::class.java), PendingIntent.FLAG_IMMUTABLE))
        val store = Store.get(c)
        store["alarm_volume"]?.toIntOrNull()?.let {
            runCatching { c.getSystemService(AudioManager::class.java).setStreamVolume(AudioManager.STREAM_ALARM, it, 0) }
        }
        store["alarm_volume"] = null
        val id = store["find_id"] ?: return
        store["find_id"] = null
        Ringing.ended(c, id, true)
    }
}

/** The Stop button of [Finder], and its time limit. */
class FindReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) = Finder.stop(c.applicationContext)
}

/**
 * Notices alarms of the phone's clock app, if the user allows it. Android has no other way for an app to learn that an
 * alarm rings. It stops them by pressing the notification's own buttons. If the user also switched that on, it shows the
 * phone's other notifications on the laptop, straight over the Wi-Fi and never through the relay.
 */
class AlarmListener : NotificationListenerService() {
    /** Notification key to the ringing's id. */
    private val seen = HashMap<String, String>()

    private fun ringing(s: StatusBarNotification): Boolean {
        val n = s.notification
        if (s.packageName == packageName) return false
        val clock = n.category == Notification.CATEGORY_ALARM || "clock" in s.packageName || "alarm" in s.packageName
        // Without its text. Shows what an unknown clock app does: tools/adb.sh logcat -s LinkAgent
        if (clock) Log.i("LinkAgent", "alarm note: ${s.packageName} ${n.category} full screen ${n.fullScreenIntent != null}, " +
            "buttons ${n.actions?.map { it.title }}")
        // "Upcoming alarm" and "snoozed" notes do not take over the screen; a ringing alarm does.
        return clock && n.fullScreenIntent != null
    }

    private fun button(n: Notification, words: Regex) = n.actions?.firstOrNull { words.containsMatchIn(it.title ?: "") }?.actionIntent

    override fun onListenerConnected() {
        it = this
        // If Android stopped this app while an alarm was turned down, the next alarm must be loud again.
        if (runCatching { activeNotifications.forEach { s -> posted(s, true) } }.isSuccess) loud()
    }

    private fun loud() {
        val store = Store.get(this)
        if (seen.isEmpty()) store["alarm_turned_down"]?.toIntOrNull()?.let {
            runCatching { getSystemService(AudioManager::class.java).setStreamVolume(AudioManager.STREAM_ALARM, it, 0) }
            store["alarm_turned_down"] = null
        }
    }

    override fun onListenerDisconnected() { it = null }

    /** What was written in a conversation: when, and the words. In a group with the name before them. Empty if the app does not say. */
    private fun said(n: Notification): List<Pair<Long, String>> {
        @Suppress("DEPRECATION")
        val l = n.extras.getParcelableArray(Notification.EXTRA_MESSAGES) ?: return emptyList()
        val group = n.extras.getBoolean(Notification.EXTRA_IS_GROUP_CONVERSATION)
        return Notification.MessagingStyle.Message.getMessagesFromBundleArray(l).mapNotNull { m ->
            // Without a sender it is the owner's own answer.
            val who = m.senderPerson?.name?.toString() ?: return@mapNotNull null
            m.timestamp to (if (group) "$who: " else "") + (m.text ?: "").toString().ifEmpty { "sent something" }
        }
    }

    /** With [old] it was already there when this app started, so the laptop only takes note of it. */
    private fun tell(s: StatusBarNotification, old: Boolean) {
        val store = Store.get(this)
        val car = !old && Drive.wants(this)
        if (store["notes"] != "1" && !car || store.laptop == null || s.packageName == packageName) return
        val n = s.notification
        // What stays, sums up others, or plays music is no news.
        if (s.isOngoing || n.flags and (Notification.FLAG_GROUP_SUMMARY or Notification.FLAG_FOREGROUND_SERVICE) != 0 || n.category == Notification.CATEGORY_TRANSPORT) return
        val rank = Ranking()
        if (currentRanking.getRanking(s.key, rank) && (rank.importance < NotificationManager.IMPORTANCE_DEFAULT || rank.isSuspended)) return
        val title = (n.extras.getCharSequence(Notification.EXTRA_CONVERSATION_TITLE) ?: n.extras.getCharSequence(Notification.EXTRA_TITLE))?.toString().orEmpty().replace(COUNT, "")
        val was = Told.of(this, s.key)
        val chat = said(n)
        // Messengers post every conversation again when one of them has something new. Only words that came since then count.
        val new = if (was != null) chat.filter { it.first > was.at } else chat.filter { it.first > s.postTime - 60_000 }.ifEmpty { chat.takeLast(1) }
        if (chat.isNotEmpty() && new.isEmpty()) return
        val text = if (chat.isNotEmpty()) new.joinToString("\n") { it.second }.takeLast(600)
            else (n.extras.getCharSequence(Notification.EXTRA_BIG_TEXT) ?: n.extras.getCharSequence(Notification.EXTRA_TEXT))?.toString().orEmpty().take(600)
        if (title.isEmpty() && text.isEmpty()) return
        val again = "$title\n$text"
        // Apps post the same again and again, for example to change an icon.
        if (chat.isEmpty() && was?.hash == again.hashCode()) return
        val id = was?.id?.ifEmpty { null } ?: UUID.randomUUID().toString().take(12)
        Told.put(this, s.key, Told.One(id, again.hashCode(), chat.lastOrNull()?.first ?: s.postTime))
        // In the car only what people write to its owner, and never a code.
        if (car && (chat.isNotEmpty() || n.category == Notification.CATEGORY_MESSAGE) && !n.extras.getBoolean(Notification.EXTRA_IS_GROUP_CONVERSATION) && code(again) == null) Drive.tell(this, News(title, text, false, s.packageName))
        if (store["notes"] != "1") return
        val name = runCatching { packageManager.run { getApplicationLabel(getApplicationInfo(s.packageName, 0)).toString() } }.getOrDefault(s.packageName)
        val m = JSONObject().put("t", "note").put("id", id).put("app", s.packageName).put("name", name).put("title", title).put("text", text)
            .put("reply", reply(n) != null).put("code", if (old) null else code(again))
        if (old) m.put("at", s.postTime / 1000)
        Laptop.pool.execute {
            if (runCatching { Laptop.get(this).near(m) }.getOrDefault(false)) Talk.get(this).listen(if (reply(n) != null) 600_000 else 120_000)
            else Later.put(this, m)
        }
    }

    /** Keeps the way to answer each WhatsApp chat, so that it can still be written to when its notification is gone. */
    private fun remember(s: StatusBarNotification) {
        if (s.packageName != "com.whatsapp" && s.packageName != "com.whatsapp.w4b") return
        val x = s.notification.extras
        if (x.getBoolean(Notification.EXTRA_IS_GROUP_CONVERSATION)) return
        val who = x.getCharSequence(Notification.EXTRA_TITLE)?.toString()?.replace(COUNT, "")?.trim()?.lowercase() ?: return
        val a = reply(s.notification) ?: return
        synchronized(chats) { chats.remove(who); chats[who] = a; if (chats.size > 60) chats.remove(chats.keys.first()) }
    }

    private fun fill(a: Notification.Action, text: String): Boolean {
        val i = Intent()
        android.app.RemoteInput.addResultsToIntent(a.remoteInputs, i, android.os.Bundle().apply { a.remoteInputs.forEach { putCharSequence(it.resultKey, text) } })
        return runCatching { a.actionIntent.send(this, 0, i) }.onFailure { Log.w("LinkAgent", "reply: $it") }.isSuccess
    }

    private fun reply(n: Notification) = n.actions?.firstOrNull { a -> a.remoteInputs?.any { it.allowFreeFormInput } == true }

    /** From the laptop: an answer to a message, or "I have seen it" if there is no [text]. */
    private fun answered(id: String, text: String?) {
        val key = Told.key(this, id) ?: return
        val s = runCatching { getActiveNotifications(arrayOf(key)) }.getOrNull()?.firstOrNull() ?: return
        if (text == null) return cancelNotification(key)
        if (!fill(reply(s.notification) ?: return, text)) Ringing.say(applicationContext, "The answer could not be sent. That message is probably gone by now.")
    }

    override fun onNotificationPosted(s: StatusBarNotification) = posted(s, false)

    private fun posted(s: StatusBarNotification, old: Boolean) {
        remember(s)
        Ride.note(this, s, false, old)
        if (Store.get(this)["alarms"] == "0" || !ringing(s)) { tell(s, old); return onNotificationRemoved(s, true) }
        if (s.key in seen) return
        val id = UUID.randomUUID().toString()
        seen[s.key] = id
        val n = s.notification
        val name = listOfNotNull(n.extras.getCharSequence(Notification.EXTRA_TITLE), n.extras.getCharSequence(Notification.EXTRA_TEXT))
            .joinToString(" · ").ifEmpty { getString(R.string.alarm) }
        val snooze = button(n, SNOOZE)
        val stop = button(n, STOP)
        val acts = HashMap<String, () -> Unit>()
        acts["stop"] = { press(id, stop) }
        if (snooze != null) acts["snooze"] = { press(id, snooze) }
        Ringing.started(applicationContext, id, name, "alarm", acts)
    }

    private fun press(id: String, p: PendingIntent?) {
        val sent = p != null && runCatching { p.send() }.isSuccess
        if (sent) mainExecutor.execute { android.os.Handler(mainLooper).postDelayed({ if (id in seen.values) quieten(id) }, 3000) }
        else mainExecutor.execute { quieten(id) }
    }

    /** The clock app has no button that works. Android lets nobody else stop its alarm, but the volume can go down. */
    private fun quieten(id: String) {
        if (id !in seen.values) return
        val audio = getSystemService(AudioManager::class.java)
        val store = Store.get(this)
        if (store["alarm_turned_down"] == null) store["alarm_turned_down"] = audio.getStreamVolume(AudioManager.STREAM_ALARM).toString()
        runCatching { audio.setStreamVolume(AudioManager.STREAM_ALARM, audio.getStreamMinVolume(AudioManager.STREAM_ALARM), 0) }
        Ringing.say(applicationContext, getString(R.string.turned_down))
    }

    override fun onNotificationRemoved(s: StatusBarNotification) = onNotificationRemoved(s, false)

    /** With [stays] it only stopped ringing. */
    private fun onNotificationRemoved(s: StatusBarNotification, stays: Boolean) {
        if (!stays) Ride.note(this, s, true, false)
        if (!stays) Told.gone(this, s.key)?.let { id ->
            Laptop.pool.execute { Later.gone(this, id); runCatching { Laptop.get(this).near(JSONObject().put("t", "gone").put("id", id)) } }
        }
        val id = seen.remove(s.key) ?: return
        loud()
        Ringing.ended(applicationContext, id)
    }

    companion object {
        @Volatile private var it: AlarmListener? = null

        /** What Maps and the camera said before the dashboard was open. */
        fun again(c: Context) { runCatching { it?.activeNotifications?.forEach { s -> Ride.note(c, s, false, true) } } }

        /** Whether the user switched on Android's "notification access". */
        fun allowed(c: Context) = c.getSystemService(NotificationManager::class.java).isNotificationListenerAccessGranted(ComponentName(c, AlarmListener::class.java))

        /** Do not disturb. Who may read the notifications may switch this, too. */
        fun quiet(on: Boolean): Boolean {
            val l = it ?: return false
            return runCatching { l.requestInterruptionFilter(if (on) INTERRUPTION_FILTER_PRIORITY else INTERRUPTION_FILTER_ALL) }.isSuccess
        }

        private val chats = LinkedHashMap<String, Notification.Action>()

        /** Writes to a WhatsApp chat that had a notification since this app runs. False if there was none. */
        fun write(who: String, text: String): Boolean {
            val l = it ?: return false
            val a = synchronized(chats) { chats[who.trim().lowercase()] } ?: return false
            return l.fill(a, text)
        }

        fun answer(id: String, text: String?) { it?.let { l -> l.mainExecutor.execute { l.answered(id, text) } } }

        private val CODE = Regex("(?<![\\d.,/:-])(?:[A-Z]{1,3}-)?(\\d{3}[ -]\\d{3}|\\d{4,8})(?![\\d.,/:-]\\d|\\d)")
        private val ABOUT = Regex("\\b(code|otp|passcode|one.?time|verification|verify|2fa|pin)\\b", RegexOption.IGNORE_CASE)

        /** A one-time code in a message, so that the laptop can offer to copy it. */
        fun code(s: String): String? = if (ABOUT.containsMatchIn(s)) CODE.find(s)?.groupValues?.get(1)?.filter { it.isDigit() } else null

        private val COUNT = Regex(" *\\(\\d+ (new )?messages?\\)$")
        private val STOP = Regex("dismiss|stop|turn off|^off$|^end$|^ok$|^done$", RegexOption.IGNORE_CASE)
        private val SNOOZE = Regex("snooze|later", RegexOption.IGNORE_CASE)
    }
}

/**
 * What the laptop was told about each notification. Kept over a restart of this app: Android then hands over everything that
 * is still in the bar, and the laptop would show it all again.
 */
object Told {
    private const val MOST = 150
    /** Its number on the laptop, empty once it is gone, what it said, and when the newest words in it were written. */
    class One(val id: String, val hash: Int, val at: Long)
    private fun p(c: Context) = c.getSharedPreferences("told", Context.MODE_PRIVATE)
    fun of(c: Context, key: String): One? = p(c).getString(key, null)?.split("|")?.let { One(it[0], it[1].toInt(), it[2].toLong()) }

    fun put(c: Context, key: String, o: One) {
        val e = p(c).edit().putString(key, "${o.id}|${o.hash}|${o.at}")
        val all = p(c).all
        if (all.size > MOST) all.entries.sortedBy { it.value.toString().substringAfterLast('|').toLongOrNull() ?: 0 }.take(20).forEach { e.remove(it.key) }
        e.apply()
    }

    fun key(c: Context, id: String): String? = p(c).all.entries.find { it.value.toString().startsWith("$id|") }?.key

    /** Its number, if the laptop knows it. How far the conversation was told stays, because messengers show old words again. */
    fun gone(c: Context, key: String): String? = of(c, key)?.takeIf { it.id.isNotEmpty() }?.let { put(c, key, One("", 0, it.at)); it.id }

    fun clear(c: Context) = p(c).edit().clear().apply()
}

/**
 * While an app of this phone is in a window on the laptop, the phone must not go to sleep: it would lock itself, and Android
 * shows no apps of a locked phone. The screen gets dim after its usual time, and a touch makes it bright again.
 */
object Awake {
    private var lock: android.os.PowerManager.WakeLock? = null
    @Suppress("DEPRECATION")
    @Synchronized fun hold(c: Context, seconds: Long) {
        val l = lock ?: c.getSystemService(android.os.PowerManager::class.java)
            .newWakeLock(android.os.PowerManager.SCREEN_DIM_WAKE_LOCK, "LinkAgent:window").apply { setReferenceCounted(false) }.also { lock = it }
        if (seconds > 0) l.acquire(seconds.coerceAtMost(600) * 1000) else if (l.isHeld) l.release()
    }
}
