package app.linkagent

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.MediaCodec
import android.media.MediaFormat
import android.media.MediaRecorder
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.util.Log
import java.io.DataOutputStream
import java.io.IOException

/**
 * Plays this phone's microphone or the sound of its apps on the laptop. Runs only while sound is live, always with a
 * notification, and only after the user allowed it on this screen. Nothing is recorded to a file.
 */
class SoundService : Service() {
    @Volatile private var live = true
    private var projection: MediaProjection? = null
    @Volatile private var problem: String? = null

    override fun onBind(i: Intent?) = null

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        if (i == null || i.action == STOP || running != null) {
            running?.live = false
            if (running == null) stopSelf()
            return START_NOT_STICKY
        }
        running = this
        @Suppress("DEPRECATION")
        val consent = i.getParcelableExtra<Intent>("consent")
        val name = getString(if (consent != null) R.string.sound_apps else R.string.sound_mic)
        try {
            startForeground(NOTE, note(name), if (consent != null) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION else ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
            if (consent != null) projection = getSystemService(MediaProjectionManager::class.java).getMediaProjection(i.getIntExtra("code", 0), consent)?.apply {
                // Android has a stop button of its own for this.
                registerCallback(object : MediaProjection.Callback() { override fun onStop() { live = false } }, Handler(Looper.getMainLooper()))
            }
            val channels = if (consent != null) 2 else 1
            val recorder = recorder(channels)
            val (from, to) = ParcelFileDescriptor.createPipe().let { it[0] to it[1] }
            Thread({ send(recorder, channels, to) }, "sound").start()
            if (consent != null) { Share.toLaptop = true; Share.silence(this, true) }
            Laptop.pool.execute {
                val said = runCatching { Laptop.get(this).sound(name, channels, from) }.getOrElse { it.message ?: "$it" }
                live = false
                end(said ?: problem)
            }
        } catch (e: Exception) {
            Log.w("LinkAgent", "sound: $e")
            end(getString(R.string.sound_failed))
        }
        return START_NOT_STICKY
    }

    private fun end(said: String?) = Handler(Looper.getMainLooper()).post {
        projection?.stop()
        if (running === this) running = null
        Share.toLaptop = false
        Share.silence(this, false)
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
        // The user may be looking elsewhere, and silence alone does not say why.
        if (said != null) Notes.show(this, "sound", getString(R.string.sound_over), said)
    }

    override fun onDestroy() {
        live = false
        Share.silence(this, false)
        if (running === this) running = null
    }

    private fun note(name: String): Notification {
        getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel("sound", getString(R.string.channel_sound), NotificationManager.IMPORTANCE_LOW))
        val stop = PendingIntent.getService(this, 7, Intent(this, SoundService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, "sound").setSmallIcon(R.drawable.ic_mic).setColor(getColor(R.color.accent))
            .setContentTitle(getString(R.string.sound_live, Store.get(this).laptop?.getString("name"))).setContentText(name).setOngoing(true)
            // From Android 12 on it would otherwise appear up to ten seconds late.
            .apply { if (Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE) }
            .addAction(Notification.Action.Builder(null, getString(R.string.stop), stop).build()).build()
    }

    @Throws(SecurityException::class)
    private fun recorder(channels: Int): AudioRecord {
        val mask = if (channels == 2) AudioFormat.CHANNEL_IN_STEREO else AudioFormat.CHANNEL_IN_MONO
        val size = maxOf(AudioRecord.getMinBufferSize(RATE, mask, AudioFormat.ENCODING_PCM_16BIT), 4 * FRAME * channels)
        val b = AudioRecord.Builder().setBufferSizeInBytes(size)
            .setAudioFormat(AudioFormat.Builder().setSampleRate(RATE).setEncoding(AudioFormat.ENCODING_PCM_16BIT).setChannelMask(mask).build())
        val p = projection
        if (p == null) b.setAudioSource(MediaRecorder.AudioSource.MIC)
        else b.setAudioPlaybackCaptureConfig(AudioPlaybackCaptureConfiguration.Builder(p)
            .addMatchingUsage(AudioAttributes.USAGE_MEDIA).addMatchingUsage(AudioAttributes.USAGE_GAME).addMatchingUsage(AudioAttributes.USAGE_UNKNOWN).build())
        return b.build()
    }

    /** Records and encodes with Android's own Opus encoder. Closing [to] tells the laptop that it is over. */
    private fun send(recorder: AudioRecord, channels: Int, to: ParcelFileDescriptor) {
        var codec: MediaCodec? = null
        try {
            DataOutputStream(ParcelFileDescriptor.AutoCloseOutputStream(to)).use { out ->
                val f = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, RATE, channels)
                f.setInteger(MediaFormat.KEY_BIT_RATE, if (channels == 2) 128_000 else 32_000)
                f.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, FRAME * channels)
                codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS).apply {
                    configure(f, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                    start()
                }
                val c = codec!!
                recorder.startRecording()
                val pcm = ByteArray(FRAME * channels)
                val info = MediaCodec.BufferInfo()
                var time = 0L
                while (live) {
                    val n = recorder.read(pcm, 0, pcm.size)
                    if (n <= 0) throw IOException("The microphone stopped ($n).")
                    // The "Phone" slider. The laptop's own volume stays as it is.
                    val g = Share.sent
                    if (channels == 2 && g < 1f) for (k in 0 until n - 1 step 2) {
                        val v = (((pcm[k + 1].toInt() shl 8) or (pcm[k].toInt() and 255)) * g).toInt()
                        pcm[k] = v.toByte()
                        pcm[k + 1] = (v shr 8).toByte()
                    }
                    val i = c.dequeueInputBuffer(20_000)
                    if (i >= 0) {
                        c.getInputBuffer(i)!!.put(pcm, 0, n)
                        c.queueInputBuffer(i, 0, n, time, 0)
                    }
                    time += n * 1_000_000L / (2 * channels * RATE)
                    while (true) {
                        val o = c.dequeueOutputBuffer(info, 0)
                        if (o < 0) { if (o == MediaCodec.INFO_TRY_AGAIN_LATER) break else continue }
                        // The first ones describe the codec and are not sound.
                        if (info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
                            val packet = ByteArray(2 + info.size)
                            packet[0] = (info.size shr 8).toByte()
                            packet[1] = info.size.toByte()
                            c.getOutputBuffer(o)!!.apply { position(info.offset) }.get(packet, 2, info.size)
                            out.write(packet)
                        }
                        c.releaseOutputBuffer(o, false)
                    }
                }
            }
        } catch (e: Exception) {
            // Also when the laptop ended it, because then nobody reads the pipe any more.
            if (live) problem = getString(R.string.sound_failed)
            Log.i("LinkAgent", "sound ends: $e")
        } finally {
            runCatching { recorder.release() }
            runCatching { codec?.release() }
        }
    }

    companion object {
        private const val STOP = "stop"
        private const val NOTE = 4
        private const val RATE = 48_000
        /** Bytes in 20 ms of one channel. */
        private const val FRAME = RATE / 50 * 2
        @Volatile private var running: SoundService? = null
        val on get() = running != null

        /** [consent] is Android's permission to capture the sound of apps; without it, it is the microphone. */
        fun start(c: Context, code: Int = 0, consent: Intent? = null) {
            c.startForegroundService(Intent(c, SoundService::class.java).putExtra("code", code).putExtra("consent", consent))
        }

        fun stop(c: Context): Boolean = running?.let { it.live = false; true } ?: false

        /** The laptop would like to listen: a notification that opens the question. */
        fun ask(c: Context) {
            val m = c.getSystemService(NotificationManager::class.java)
            m.createNotificationChannel(NotificationChannel("laptop", c.getString(R.string.channel), NotificationManager.IMPORTANCE_HIGH))
            val open = PendingIntent.getActivity(c, 8, Intent(c, MainActivity::class.java).setAction(MainActivity.LISTEN), PendingIntent.FLAG_IMMUTABLE)
            m.notify("listen", 1, Notification.Builder(c, "laptop").setSmallIcon(R.drawable.ic_mic).setColor(c.getColor(R.color.accent))
                .setContentTitle(c.getString(R.string.sound_wish)).setContentText(c.getString(R.string.sound_tap))
                .setContentIntent(open).setAutoCancel(true).setTimeoutAfter(120_000).build())
        }
    }
}
