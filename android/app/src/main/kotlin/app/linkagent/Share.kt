package app.linkagent

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.toArgb
import java.io.DataInputStream
import java.util.ArrayDeque
import kotlin.math.roundToInt

enum class Side { LAPTOP, PHONE }
enum class Hear { BOTH, LAPTOP, PHONE }

/** One pair of headphones hears both devices: the sound of one goes to the other over the Wi-Fi. */
object Share {
    /** Where the headphones are, and what they are called if that is known. */
    var at by mutableStateOf(Side.LAPTOP); private set
    var name by mutableStateOf(""); private set
    private var chosen: Side? = null

    /** The laptop's sound plays here right now. */
    var toPhone by mutableStateOf(false)
    /** This phone's sound plays on the laptop right now. */
    var toLaptop by mutableStateOf(false)
    /** Only the other device is wanted. */
    var alone by mutableStateOf(false)

    /** This phone's volume, and how loud the other device is mixed in here. */
    var phone by mutableFloatStateOf(50f); private set
    @Volatile var gain = 1f; private set
    @Volatile var sent = 1f; private set
    var auto by mutableStateOf(false); private set
    /** Whether the laptop's music pauses while this phone rings or is on a call. */
    var pause by mutableStateOf(true); private set

    val hear get() = when {
        at == Side.PHONE -> if (!toPhone) Hear.PHONE else if (alone) Hear.LAPTOP else Hear.BOTH
        else -> if (!toLaptop) Hear.LAPTOP else if (alone) Hear.PHONE else Hear.BOTH
    }

    private fun audio(c: Context) = c.getSystemService(AudioManager::class.java)

    /** This phone plays on the laptop over Bluetooth, as on a speaker. */
    var blue by mutableStateOf(false); private set

    private fun laptop(c: Context, d: AudioDeviceInfo): Boolean {
        if (d.type != AudioDeviceInfo.TYPE_BLUETOOTH_A2DP) return false
        val it = Near.get(c).blue.device() ?: return false
        return d.address.equals(it.address, true) || runCatching { d.productName?.toString() == it.name }.getOrDefault(false)
    }

    fun headphones(c: Context): AudioDeviceInfo? = audio(c).getDevices(AudioManager.GET_DEVICES_OUTPUTS).firstOrNull { it.type in KINDS && !laptop(c, it) }

    /** Reads where the headphones are and how loud it is. */
    fun look(c: Context) {
        val store = Store.get(c)
        val mine = headphones(c)
        val was = blue
        blue = audio(c).getDevices(AudioManager.GET_DEVICES_OUTPUTS).any { laptop(c, it) }
        if (blue) toLaptop = true else if (was && !SoundService.on) toLaptop = false
        val there = Talk.get(c).laptop.headphones
        at = chosen ?: if (mine != null) Side.PHONE else if (there.isNotEmpty()) Side.LAPTOP else if (toPhone) Side.PHONE else at
        name = if (at == Side.PHONE) mine?.productName?.toString()?.takeIf { it != Build.MODEL } ?: "" else there
        gain = store["gain"]?.toFloatOrNull() ?: 1f
        sent = store["sent"]?.toFloatOrNull() ?: 1f
        auto = store["share"] == "1"
        pause = store["call_pause"] != "0"
        phone = if (toLaptop && !blue) sent * 100 else audio(c).let { it.getStreamVolume(AudioManager.STREAM_MUSIC) * 100f / it.getStreamMaxVolume(AudioManager.STREAM_MUSIC) }
    }

    fun move(c: Context, to: Side) { chosen = to; look(c) }

    /** The laptop's slider: its own volume if the headphones are there, otherwise how loud it is mixed in here. */
    fun laptopLevel(c: Context, v: Int, act: Acts) {
        if (at == Side.LAPTOP) act.quietly("volume $v") else { gain = v / 100f; Store.get(c)["gain"] = "$gain"; HearService.level() }
    }

    fun phoneLevel(c: Context, v: Int) {
        phone = v.toFloat()
        if (at == Side.LAPTOP && !blue) { sent = v / 100f; Store.get(c)["sent"] = "$sent" }
        else audio(c).let { it.setStreamVolume(AudioManager.STREAM_MUSIC, (v / 100f * it.getStreamMaxVolume(AudioManager.STREAM_MUSIC)).roundToInt(), 0) }
    }

    fun setPause(c: Context, on: Boolean) { Store.get(c)["call_pause"] = if (on) null else "0"; pause = on }
    fun setAuto(c: Context, on: Boolean) { Store.get(c)["share"] = if (on) "1" else null; auto = on }

    /** While the headphones are at the laptop, the phone's own speaker is off. The laptop still gets the full sound. */
    fun silence(c: Context, on: Boolean) {
        val store = Store.get(c)
        val a = audio(c)
        if (on) {
            if (headphones(c) != null) return
            if (store["music_volume"] == null) store["music_volume"] = a.getStreamVolume(AudioManager.STREAM_MUSIC).toString()
            runCatching { a.setStreamVolume(AudioManager.STREAM_MUSIC, 0, 0) }
        } else store["music_volume"]?.toIntOrNull()?.let {
            runCatching { a.setStreamVolume(AudioManager.STREAM_MUSIC, it, 0) }
            store["music_volume"] = null
        }
    }

    private val KINDS = setOf(AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
        AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_BLE_HEADSET, AudioDeviceInfo.TYPE_HEARING_AID)
}

/** Plays the laptop's sound on this phone, together with the phone's own. Nothing is recorded. */
class HearService : Service() {
    @Volatile private var live = true
    private var track: AudioTrack? = null
    private var pipe: ParcelFileDescriptor? = null
    private val main = Handler(Looper.getMainLooper())

    override fun onBind(i: Intent?) = null

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        if (i == null || i.action == STOP) { end(null); return START_NOT_STICKY }
        if (running != null) return START_NOT_STICKY
        running = this
        try {
            startForeground(NOTE, note(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
            val (from, to) = ParcelFileDescriptor.createPipe().let { it[0] to it[1] }
            pipe = from
            Share.toPhone = true
            focus()
            Thread({ play(from) }, "hear").start()
            Laptop.pool.execute { end(runCatching { Laptop.get(this).hear(to) }.getOrElse { it.message ?: "$it" }) }
        } catch (e: Exception) {
            Log.w("LinkAgent", "hear: $e")
            end(getString(R.string.hear_failed))
        }
        return START_NOT_STICKY
    }

    /** Takes sound out of [from]: two bytes of length, then the samples. */
    private fun play(from: ParcelFileDescriptor) {
        val format = AudioFormat.Builder().setSampleRate(RATE).setEncoding(AudioFormat.ENCODING_PCM_16BIT).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build()
        val least = AudioTrack.getMinBufferSize(RATE, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
        val t = AudioTrack.Builder().setAudioFormat(format).setBufferSizeInBytes(maxOf(least, 2 * FRAME)).setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()).build()
        track = t
        level()
        val queue = ArrayDeque<ByteArray>()
        val reader = Thread({
            runCatching {
                DataInputStream(ParcelFileDescriptor.AutoCloseInputStream(from)).use { d ->
                    while (live) {
                        val b = ByteArray(d.readUnsignedShort())
                        d.readFully(b)
                        synchronized(queue) {
                            queue.add(b)
                            // Too far behind, after the Wi-Fi stumbled: late sound is of no use.
                            if (queue.size > MOST) while (queue.size > KEEP) queue.poll()
                            (queue as Object).notify()
                        }
                    }
                }
            }
            synchronized(queue) { live = false; (queue as Object).notify() }
        }, "hear-in")
        reader.start()
        try {
            var ready = false
            while (live) {
                val b = synchronized(queue) {
                    if (queue.isEmpty()) { ready = false; (queue as Object).wait(1000) }
                    // A little in reserve, against uneven arrival.
                    if (!ready && queue.size < KEEP) null else { ready = true; queue.poll() }
                }
                if (b == null) { if (live && !ready) Thread.sleep(5); continue }
                if (t.playState != AudioTrack.PLAYSTATE_PLAYING) t.play()
                t.write(b, 0, b.size)
            }
        } catch (e: Exception) {
            Log.w("LinkAgent", "hear: $e")
        } finally {
            runCatching { t.release() }
            track = null
        }
    }

    private var request: AudioFocusRequest? = null

    /** "Only the laptop" pauses this phone's own music the way a call does; "both" leaves it alone. */
    private fun focus() {
        val a = getSystemService(AudioManager::class.java)
        request?.let(a::abandonAudioFocusRequest)
        request = null
        if (Share.alone) request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setOnAudioFocusChangeListener { }.build().also(a::requestAudioFocus)
    }

    private fun end(said: String?) = main.post {
        live = false
        // Closing the pipe tells the native side to stop.
        runCatching { pipe?.close() }
        pipe = null
        request?.let(getSystemService(AudioManager::class.java)::abandonAudioFocusRequest)
        request = null
        if (running === this) { running = null; Share.toPhone = false }
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
        if (!said.isNullOrEmpty()) Notes.show(this, "sound", getString(R.string.hear_over), said)
    }

    private fun note(): Notification {
        getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel("sound", getString(R.string.channel_sound), NotificationManager.IMPORTANCE_LOW))
        val stop = PendingIntent.getService(this, 9, Intent(this, HearService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        val open = PendingIntent.getActivity(this, 10, Intent(this, MainActivity::class.java).setAction(MainActivity.LISTEN), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, "sound").setSmallIcon(R.drawable.ic_note).setColor(Ink.accent.toArgb())
            .setContentTitle(getString(R.string.hear_live, Store.get(this).laptop?.getString("name"))).setContentText(getString(R.string.hear_text)).setContentIntent(open).setOngoing(true)
            .apply { if (Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE) }
            .addAction(Notification.Action.Builder(null, getString(R.string.stop), stop).build()).build()
    }

    companion object {
        private const val STOP = "stop"
        private const val NOTE = 8
        private const val RATE = 48_000
        /** Bytes in 20 ms. */
        private const val FRAME = RATE / 50 * 4
        private const val KEEP = 3
        private const val MOST = 9
        @Volatile private var running: HearService? = null

        fun start(c: Context) { c.startForegroundService(Intent(c, HearService::class.java)) }
        fun stop(c: Context) { running?.end(null) }
        fun focus(c: Context) { running?.focus() }
        fun level() { running?.track?.setVolume(Share.gain) }
    }
}

/** Bluetooth headphones connected to this phone: the laptop's sound comes along, if that is switched on. */
class HeadphoneReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val app = c.applicationContext
        if (Store.get(app)["share"] != "1" || Store.get(app).laptop == null) return
        val done = goAsync()
        Laptop.pool.execute {
            try {
                // The sound path is ready a little after the connection.
                for (n in 0 until 6) { Thread.sleep(1000); if (Share.headphones(app) != null) break }
                if (Share.headphones(app) != null && Laptop.get(app).near()) { Share.alone = false; HearService.start(app) }
            } catch (e: Exception) {
                Log.w("LinkAgent", "headphones: $e")
            } finally {
                done.finish()
            }
        }
    }
}
