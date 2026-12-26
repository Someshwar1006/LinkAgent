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
import android.net.Uri
import android.os.Build
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/**
 * This phone's own copy of the reminders. It rings from the phone's own alarm, so neither the network nor the
 * laptop has to be up. The laptop's list is the reference; changes made here wait in [changes] until the laptop
 * has taken them into account.
 */
class Reminders private constructor(private val context: Context) {
    private val store = Store.get(context)
    private val data = JSONObject(store["reminders"] ?: "{}")

    /** The laptop's list, and what it has rung but nobody dismissed. */
    private fun list() = data.optJSONArray("list").items() + data.optJSONArray("rung").items()
    /** [{id, change, sent (seconds, 0 if never), settled}] */
    private fun changes() = data.optJSONArray("changes").items()
    /** Reminder id to the latest time that rang or was dismissed here. */
    private val fired: JSONObject get() = data.optJSONObject("fired") ?: JSONObject().also { data.put("fired", it) }

    /** Reminder id to the time its notification is about. */
    private val shown: JSONObject get() = data.optJSONObject("shown") ?: JSONObject().also { data.put("shown", it) }

    private fun save() { store["reminders"] = data.toString() }

    /** What is still to ring on this phone, soonest first. */
    @Synchronized fun upcoming(): List<JSONObject> {
        val all = list().toMutableList()
        val gone = HashSet<String>()
        for (c in changes().map { it.getJSONObject("change") }) when (c.getString("op")) {
            "add" -> all.add(c.getJSONObject("r"))
            "cancel" -> gone.add(c.getString("rid"))
            "snooze" -> all.add(JSONObject().put("id", "${c.getString("rid")}-${c.getLong("due")}")
                .put("text", c.getString("text")).put("due", c.getLong("until"))
                .put("ring", all.any { it.getString("id") == c.getString("rid") && it.optBoolean("ring") }))
        }
        val out = LinkedHashMap<String, JSONObject>()
        for (r in all) {
            val id = r.getString("id")
            if (id in gone) continue
            val due = after(r, fired.optLong(id)) ?: continue
            out.putIfAbsent("$id $due", JSONObject(r.toString()).put("due", due))
        }
        return out.values.sortedBy { it.getLong("due") }
    }

    /** The first time of [r] later than [last], or null if it has none. */
    private fun after(r: JSONObject, last: Long): Long? {
        val due = r.getLong("due")
        if (due > last) return due
        if (r.isNull("rule")) return null
        val n = Native.ask("next", "r" to r, "due" to last, "tz" to data.optString("tz"))
        return if (n.isNull("next")) null else n.getLong("next")
    }

    fun waiting(id: String) = synchronized(this) { changes().any { it.getJSONObject("change").optJSONObject("r")?.getString("id") == id && !it.optBoolean("settled") } }

    fun add(r: JSONObject) = change(JSONObject().put("op", "add").put("r", r))
    fun cancel(rid: String) {
        hide(rid)
        change(JSONObject().put("op", "cancel").put("rid", rid))
    }
    fun done(rid: String, due: Long) {
        hide(rid)
        change(JSONObject().put("op", "done").put("rid", rid).put("due", due))
    }
    fun snooze(rid: String, due: Long, text: String) {
        hide(rid)
        change(JSONObject().put("op", "snooze").put("rid", rid).put("due", due).put("text", text).put("until", now() + 600))
    }

    @Synchronized private fun change(c: JSONObject) {
        val a = data.optJSONArray("changes") ?: JSONArray().also { data.put("changes", it) }
        a.put(JSONObject().put("id", UUID.randomUUID().toString()).put("change", c).put("sent", 0))
        save()
        schedule()
    }

    /** Changes the laptop has not been sent. In the relay they keep for a day, after that they go again. */
    @Synchronized fun unsent(): List<JSONObject> = changes().filter { !it.optBoolean("settled") && now() - it.getLong("sent") > DAY }

    @Synchronized fun sent(id: String) {
        changes().find { it.getString("id") == id }?.put("sent", now())
        save()
    }

    /**
     * The laptop answered. The change stays in effect here until a list that includes it arrives. One it did not
     * accept, for example because the clocks differ, still rings here and is offered again a day later.
     */
    @Synchronized fun settled(id: String, ok: Boolean): Boolean {
        val c = changes().find { it.getString("id") == id } ?: return false
        if (ok) c.put("settled", true) else c.put("sent", now())
        save()
        return true
    }

    /** The laptop's list arrived. */
    @Synchronized fun update(m: JSONObject) {
        if (m.getLong("rev") < data.optLong("rev")) return
        data.put("rev", m.getLong("rev")).put("list", m.getJSONArray("list")).put("rung", m.getJSONArray("rung")).put("tz", m.getString("tz"))
        data.put("changes", JSONArray(changes().filter { !it.optBoolean("settled") }))
        data.put("synced", now())
        // Forget old times of reminders that no longer exist.
        val known = (list() + changes().mapNotNull { it.getJSONObject("change").optJSONObject("r") }).map { it.getString("id") }.toSet()
        for (id in fired.keys().asSequence().toList()) if (id !in known && now() - fired.getLong(id) > 2 * DAY) fired.remove(id)
        save()
        ring()
    }

    /** Whether its notification still shows. */
    @Synchronized fun rings(rid: String) = shown.has(rid)

    val stale @Synchronized get() = now() - data.optLong("synced") > DAY / 2

    /** Dismissed on another device: it must not ring here, or stop showing. */
    @Synchronized fun dismissed(rid: String, due: Long) {
        if (fired.optLong(rid) < due) fired.put(rid, due)
        // An older time than the one showing does not concern it.
        if (shown.optLong(rid) <= due) hide(rid)
        save()
        schedule()
    }

    /** Paired with another laptop, or locked out by this one. */
    @Synchronized fun clear() {
        for (id in shown.keys().asSequence().toList()) hide(id)
        for (k in data.keys().asSequence().toList()) data.remove(k)
        save()
        schedule()
    }

    /** Rings everything that is due and sets the alarm for the next one. */
    @Synchronized fun ring() {
        val now = now()
        for (r in upcoming().filter { it.getLong("due") <= now }) {
            // After a long time off, a repeating reminder shows once and not once per day.
            fired.put(r.getString("id"), if (r.isNull("rule")) r.getLong("due") else now)
            shown.put(r.getString("id"), r.getLong("due"))
            save()
            show(r, now - r.getLong("due") > 60)
        }
        schedule()
    }

    private fun schedule() {
        val alarms = context.getSystemService(AlarmManager::class.java)
        val p = PendingIntent.getBroadcast(context, 3, Intent(context, ReminderReceiver::class.java).setAction(RING), FLAGS)
        val at = (upcoming().firstOrNull() ?: return alarms.cancel(p)).getLong("due") * 1000
        when {
            // Before Android 12, Doze lets an app ring only every 9 minutes unless it is an alarm clock.
            Build.VERSION.SDK_INT < 31 -> alarms.setAlarmClock(AlarmManager.AlarmClockInfo(at, open()), p)
            alarms.canScheduleExactAlarms() -> alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, p)
            else -> alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, p)
        }
    }

    private fun open() = PendingIntent.getActivity(context, 2, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
    private fun notes() = context.getSystemService(NotificationManager::class.java)
    @Synchronized private fun hide(rid: String) {
        shown.remove(rid)
        notes().cancel(rid, NOTE)
    }

    private fun show(r: JSONObject, missed: Boolean) {
        val (rid, due, text) = Triple(r.getString("id"), r.getLong("due"), r.getString("text"))
        val m = notes()
        m.createNotificationChannel(NotificationChannel("reminders", context.getString(R.string.reminders), NotificationManager.IMPORTANCE_HIGH)
            .apply { enableVibration(true) })
        fun button(what: String, label: Int): Notification.Action {
            val i = ReminderReceiver.intent(context, what, rid, due, text)
            return Notification.Action.Builder(null, context.getString(label), PendingIntent.getBroadcast(context, 4, i, FLAGS)).build()
        }
        val time = android.text.format.DateUtils.formatDateTime(context, due * 1000, android.text.format.DateUtils.FORMAT_SHOW_TIME or
            if (now() - due > DAY / 2) android.text.format.DateUtils.FORMAT_SHOW_DATE else 0)
        // An alarm is loud, over the lock screen, and goes on until somebody stops it. One that is long over does not start.
        if (r.optBoolean("ring") && now() - due < 900) {
            val aloud = android.media.AudioAttributes.Builder().setUsage(android.media.AudioAttributes.USAGE_ALARM).setContentType(android.media.AudioAttributes.CONTENT_TYPE_SONIFICATION).build()
            m.createNotificationChannel(NotificationChannel("alarms", context.getString(R.string.channel_alarms), NotificationManager.IMPORTANCE_HIGH).apply {
                enableVibration(true); vibrationPattern = longArrayOf(0, 600, 400, 600, 900)
                setSound(android.media.RingtoneManager.getDefaultUri(android.media.RingtoneManager.TYPE_ALARM), aloud)
                lockscreenVisibility = Notification.VISIBILITY_PUBLIC
            })
            val face = Intent(context, AlarmActivity::class.java).setData(Uri.fromParts("alarm", "$rid/$due", null)).putExtra("rid", rid).putExtra("due", due).putExtra("text", text)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_USER_ACTION)
            val full = PendingIntent.getActivity(context, 6, face, FLAGS)
            val stop = button(DONE, R.string.stop)
            val n = Notification.Builder(context, "alarms").setSmallIcon(R.drawable.ic_note).setColor(context.getColor(R.color.accent))
                .setContentTitle(text.ifEmpty { context.getString(R.string.alarm) }).setContentText(time).setCategory(Notification.CATEGORY_ALARM).setVisibility(Notification.VISIBILITY_PUBLIC)
                .setWhen(due * 1000).setShowWhen(true).setContentIntent(full).setFullScreenIntent(full, true).setDeleteIntent(stop.actionIntent)
                .setOngoing(true).setTimeoutAfter(10 * 60_000).addAction(stop).addAction(button(SNOOZE, R.string.snooze)).build()
            n.flags = n.flags or Notification.FLAG_INSISTENT
            return m.notify(rid, NOTE, n)
        }
        val done = button(DONE, R.string.done)
        val n = Notification.Builder(context, "reminders").setSmallIcon(R.drawable.ic_note).setColor(context.getColor(R.color.accent))
            .setContentTitle(text).setContentText(if (missed) context.getString(R.string.missed, time) else time)
            .setCategory(Notification.CATEGORY_REMINDER).setWhen(due * 1000).setShowWhen(true).setContentIntent(open())
            .setDeleteIntent(done.actionIntent).addAction(done).addAction(button(SNOOZE, R.string.snooze)).build()
        m.notify(rid, NOTE, n)
    }

    companion object {
        private const val DAY = 86_400L
        private const val NOTE = 2
        private const val FLAGS = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        const val RING = "app.linkagent.RING"
        const val DONE = "app.linkagent.DONE"
        const val SNOOZE = "app.linkagent.SNOOZE"
        fun now() = System.currentTimeMillis() / 1000
        fun JSONArray?.items(): List<JSONObject> = if (this == null) emptyList() else List(length()) { getJSONObject(it) }
        @Volatile private var it: Reminders? = null
        fun get(c: Context): Reminders = it ?: synchronized(this) { it ?: Reminders(c.applicationContext).also { r -> it = r } }
    }
}

/** The alarm, the buttons, and everything that makes Android forget or shift alarms: restart, update, clock and time zone. */
class ReminderReceiver : BroadcastReceiver() {
    companion object {
        /** What the buttons of [rid] send. */
        fun intent(c: Context, what: String, rid: String, due: Long, text: String): Intent = Intent(c, ReminderReceiver::class.java).setAction(what)
            .setData(Uri.fromParts("reminder", "$rid/$due", null)).putExtra("rid", rid).putExtra("due", due).putExtra("text", text)
    }

    override fun onReceive(c: Context, i: Intent) {
        val done = goAsync()
        Laptop.pool.execute {
            try {
                if (i.action == Intent.ACTION_BOOT_COMPLETED) runCatching {
                    CallReceiver.reset(c)
                    if (Store.get(c)["find_id"] != null) Finder.stop(c)
                }
                val r = Reminders.get(c)
                val rid = i.getStringExtra("rid")
                when (i.action) {
                    Reminders.DONE -> r.done(rid!!, i.getLongExtra("due", 0))
                    Reminders.SNOOZE -> r.snooze(rid!!, i.getLongExtra("due", 0), i.getStringExtra("text")!!)
                    else -> r.ring()
                }
                // Before the network call: if this process is stopped meanwhile, the job still delivers the change.
                SyncJob.schedule(c)
                if (rid != null) Laptop.get(c).sync()
            } catch (e: Exception) {
                Log.w("LinkAgent", "reminder: $e")
            } finally {
                done.finish()
            }
        }
    }
}

/** Brings changes to the laptop once there is a network, and fetches its list twice a day in case a push got lost. */
class SyncJob : JobService() {
    override fun onStartJob(p: JobParameters): Boolean {
        Laptop.pool.execute {
            val r = Reminders.get(this)
            val ok = runCatching { Laptop.get(this).sync() }.onFailure { Log.w("LinkAgent", "sync: $it") }.isSuccess
            jobFinished(p, p.jobId == ONCE && (!ok || r.unsent().isNotEmpty()) && Store.get(this).laptop != null)
        }
        return true
    }

    override fun onStopJob(p: JobParameters) = p.jobId == ONCE

    companion object {
        private const val ONCE = 1
        private const val DAILY = 2

        fun schedule(c: Context) {
            val s = c.getSystemService(JobScheduler::class.java)
            val me = ComponentName(c, SyncJob::class.java)
            if (Store.get(c).laptop == null) return s.cancelAll()
            if (s.getPendingJob(DAILY) == null) s.schedule(JobInfo.Builder(DAILY, me).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setPeriodic(12 * 3_600_000L).setPersisted(true).build())
            if (Reminders.get(c).unsent().isNotEmpty() && s.getPendingJob(ONCE) == null) {
                s.schedule(JobInfo.Builder(ONCE, me).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setPersisted(true)
                    .setBackoffCriteria(30_000, JobInfo.BACKOFF_POLICY_EXPONENTIAL).build())
            }
        }
    }
}
