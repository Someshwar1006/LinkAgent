package app.linkagent

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Plays the sounds of the conversation, one at a time. Everything here runs on the main thread. */
object Sounds {
    var name by mutableStateOf(""); private set
    var playing by mutableStateOf(false); private set
    var loading by mutableStateOf(false); private set
    var failed by mutableStateOf(false); private set
    /** How far it is, from 0 to 1. */
    var at by mutableFloatStateOf(0f); private set

    private val main = Handler(Looper.getMainLooper())
    private var player: MediaPlayer? = null
    private var sound: AudioManager? = null
    private val kind = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build()
    // Music pauses for it, and goes on afterwards.
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT).setAudioAttributes(kind).setOnAudioFocusChangeListener({ if (it < 0) pause() }, main).build()

    private val tick = object : Runnable {
        override fun run() {
            val p = player ?: return
            if (!playing) return
            at = p.currentPosition / p.duration.coerceAtLeast(1).toFloat()
            main.postDelayed(this, 60)
        }
    }

    fun tap(c: Context, x: Picture) {
        if (x.name == name && loading) return
        if (x.name == name && player != null) return if (playing) pause() else resume()
        close()
        name = x.name; loading = true; failed = false; at = 0f
        val app = c.applicationContext
        sound = app.getSystemService(AudioManager::class.java)
        Laptop.pool.execute {
            val f = runCatching { Laptop.get(app).picture(x.name, x.size) }.getOrNull()
            main.post {
                // Another one was started, or the app was left, while it came.
                if (name != x.name || !loading) return@post
                loading = false
                val p = MediaPlayer()
                runCatching {
                    p.setAudioAttributes(kind)
                    p.setDataSource(f!!.path)
                    p.prepare()
                    p.setOnCompletionListener { playing = false; at = 0f; it.seekTo(0); quiet() }
                    player = p
                    resume()
                }.onFailure { p.release(); player = null; failed = true; Log.w("LinkAgent", "sound: $it") }
            }
        }
    }

    fun go(to: Float) { player?.let { it.seekTo((it.duration * to.coerceIn(0f, 1f)).toInt()); at = to.coerceIn(0f, 1f) } }

    fun pause() {
        if (loading) { loading = false; name = "" }
        if (!playing) return
        playing = false
        player?.pause()
        quiet()
    }

    private fun resume() {
        // Not into a call.
        if (sound?.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) return
        player?.start()
        playing = true
        main.post(tick)
    }

    private fun quiet() { sound?.abandonAudioFocusRequest(focus) }

    private fun close() { pause(); player?.release(); player = null }
}
