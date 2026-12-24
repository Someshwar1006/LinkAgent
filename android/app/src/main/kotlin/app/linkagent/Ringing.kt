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
        val (ok, text) = run(c, what, m.getString("ring"))
        // Good news about ringing arrives there by itself.
        if (!ok || what == "mute" || what == "unmute") say(c, text)
    }

    fun say(c: Context, text: String) = Laptop.pool.execute {
        Laptop.get(c).news(JSONObject().put("t", "said").put("id", UUID.randomUUID().toString()).put("text", text))
    }

    /** Does it, and says how it went. [ring] is empty for "whatever rings". */
    fun run(c: Context, what: String, ring: String = ""): Pair<Boolean, String> {
        val audio = c.getSystemService(AudioManager::class.java)
        return when (what) {
            "find" -> if (Finder.start(c)) true to c.getString(R.string.find_on) else false to c.getString(R.string.find_off)
            // Only asks. Nothing is heard until somebody here says yes.
            "listen" -> { SoundService.ask(c); true to c.getString(R.string.sound_asked) }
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
 * alarm rings. It looks at nothing but alarms, and stops them by pressing the notification's own buttons.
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
        // If Android stopped this app while an alarm was turned down, the next alarm must be loud again.
        if (runCatching { activeNotifications.forEach(::onNotificationPosted) }.isSuccess) loud()
    }

    private fun loud() {
        val store = Store.get(this)
        if (seen.isEmpty()) store["alarm_turned_down"]?.toIntOrNull()?.let {
            runCatching { getSystemService(AudioManager::class.java).setStreamVolume(AudioManager.STREAM_ALARM, it, 0) }
            store["alarm_turned_down"] = null
        }
    }

    override fun onNotificationPosted(s: StatusBarNotification) {
        if (!ringing(s)) return onNotificationRemoved(s)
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

    override fun onNotificationRemoved(s: StatusBarNotification) {
        val id = seen.remove(s.key) ?: return
        loud()
        Ringing.ended(applicationContext, id)
    }

    companion object {
        private val STOP = Regex("dismiss|stop|turn off|^off$|^end$|^ok$|^done$", RegexOption.IGNORE_CASE)
        private val SNOOZE = Regex("snooze|later", RegexOption.IGNORE_CASE)
    }
}
