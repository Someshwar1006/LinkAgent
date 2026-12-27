package app.linkagent

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothClass
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.media.MediaMetadata
import android.media.MediaPlayer
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONObject
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** Something worth saying in the car. [laptop] or a message that came to this phone. */
class News(val who: String, val text: String, val laptop: Boolean)

/** What is said, without anything of Android. */
object Lines {
    const val OPENING = "Sorry to interrupt the music, but something needs your attention on your laptop."

    /** What comes before anybody pressed a button: who wrote, never what. Null if the knock alone has to do. */
    fun opening(l: List<News>, music: Boolean): String? {
        // Without music there is nothing to be sorry for.
        if (l.any { it.laptop }) return if (music) OPENING else null
        val who = l.map { it.who }.distinct()
        return when (who.size) {
            1 -> "Message from ${name(who[0])}."
            2 -> "Messages from ${name(who[0])} and ${name(who[1])}."
            else -> "Messages from ${name(who[0])} and ${who.size - 1} others."
        }
    }

    fun full(n: News): String {
        val text = spoken(n.text).ifEmpty { "something without words" }
        return if (n.who.isEmpty()) text else "${name(n.who)} says: $text"
    }

    /** What came from the same one belongs together. */
    fun together(l: List<News>) = l.groupBy { it.who to it.laptop }.map { (k, all) -> News(k.first, all.joinToString("\n") { it.text }, k.second) }

    private fun name(s: String) = spoken(s).ifEmpty { "somebody" }

    /** Text as somebody would read it out. */
    fun spoken(s: String): String {
        val t = s.replace(LINK, "a link").replace(MARKS, "").replace(NOISE, " ").replace(Regex("([.!?,:;])?\\s*\\n+\\s*")) { "${it.groupValues[1].ifEmpty { "." }} " }.replace(Regex("\\s+"), " ").replace(Regex(" ([.,!?])"), "$1").trim()
        if (t.length <= LONG) return t
        return t.take(LONG).substringBeforeLast(' ') + ", and more."
    }

    /** Null if it is neither. */
    fun yes(said: String): Boolean? {
        val w = said.lowercase().split(Regex("[^a-z]+")).toSet()
        return if (w.any { it in NO }) false else if (w.any { it in YES }) true else null
    }

    private const val LONG = 320
    private val LINK = Regex("(https?://|www\\.)\\S+")
    private val MARKS = Regex("[*`#~]")
    private val NOISE = Regex("[_|<>]|[\\p{So}\\p{Cs}\\p{Sk}\u200d\ufe0f]")
    private val YES = setOf("yes", "yeah", "yea", "yep", "yer", "yah", "ya", "yup", "sure", "ok", "okay", "read", "go", "tell", "play", "hear")
    private val NO = setOf("no", "nope", "nah", "not", "later", "skip", "stop", "cancel", "quiet", "don")
}

/** A Bluetooth device that may be a car. */
class Car(val address: String, val name: String, val car: Boolean)

/**
 * Speaks up while this phone plays through the car. The car's own buttons answer: next is yes, previous is no.
 * They come through a media session, as they do for every music player, so nothing else has to be allowed.
 */
object Drive {
    private const val WAIT = 8_000L
    private const val REST = 60_000L
    private const val VOICE_LINE = "car_open"

    /** Changes when a switch on its page does. */
    var turn by mutableIntStateOf(0)
    /** What it does right now, for its page. */
    var doing by mutableStateOf("")
        private set

    private val main = Handler(Looper.getMainLooper())
    private val work = Executors.newSingleThreadExecutor { Thread(it, "car") }
    private val queue = ArrayList<News>()
    private var busy = false
    private var last = -REST

    fun on(c: Context) = Store.get(c)["car"] == "1"
    fun messages(c: Context) = on(c) && Store.get(c)["car_messages"] != "0"
    private fun laptop(c: Context) = on(c) && Store.get(c)["car_laptop"] != "0"
    /** Whether "yeah" may be heard too. */
    fun hears(c: Context) = on(c) && Store.get(c)["car_voice"] == "1" && allowed(c, Manifest.permission.RECORD_AUDIO)
    private fun allowed(c: Context, p: String) = c.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED

    /** The chosen ones: address and name. */
    fun chosen(c: Context): Map<String, String> = runCatching { JSONObject(Store.get(c)["cars"] ?: "{}").let { o -> o.keys().asSequence().associateWith { o.getString(it) } } }.getOrDefault(emptyMap())

    fun choose(c: Context, car: Car, on: Boolean) {
        val m = if (on) chosen(c) + (car.address to car.name) else chosen(c) - car.address
        Store.get(c)["cars"] = JSONObject(m).toString()
        turn++
    }

    /** What plays sound and is paired with this phone, cars first. */
    @SuppressLint("MissingPermission")
    fun known(c: Context): List<Car> = runCatching {
        val blue = Near.get(c).blue
        if (!blue.allowed) return emptyList()
        val laptop = blue.device()?.address
        blue.adapter?.bondedDevices.orEmpty().filter { it.address != laptop && it.bluetoothClass?.majorDeviceClass == BluetoothClass.Device.Major.AUDIO_VIDEO }.map {
            val k = it.bluetoothClass.deviceClass
            Car(it.address, it.name ?: it.address, k == BluetoothClass.Device.AUDIO_VIDEO_CAR_AUDIO || k == BluetoothClass.Device.AUDIO_VIDEO_HANDSFREE)
        }.sortedWith(compareBy({ !it.car }, { it.name.lowercase() }))
    }.getOrDefault(emptyList())

    /** The first time, everything that calls itself a car is one. */
    fun first(c: Context) { if (Store.get(c)["cars"] == null) known(c).filter { it.car }.forEach { choose(c, it, true) } }

    /** The car this phone plays through right now. */
    fun car(c: Context): String? {
        val l = chosen(c)
        if (l.isEmpty()) return null
        return c.getSystemService(AudioManager::class.java).getDevices(AudioManager.GET_DEVICES_OUTPUTS).filter { it.type == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP }
            .firstNotNullOfOrNull { d -> l.entries.firstOrNull { it.key.equals(d.address, true) || it.value == d.productName?.toString() }?.value }
    }

    fun tell(c: Context, n: News) {
        if (!(if (n.laptop) laptop(c) else messages(c)) || car(c) == null) return
        synchronized(this) {
            queue += n
            if (busy) return
            busy = true
        }
        val app = c.applicationContext
        work.execute { runCatching { drive(app) }.onFailure { Log.w("LinkAgent", "car: $it"); synchronized(this) { queue.clear(); busy = false } } }
    }

    /** The same on this phone's own speaker, without a car. */
    fun trial(c: Context) {
        synchronized(this) { if (busy) return; busy = true }
        val app = c.applicationContext
        work.execute {
            runCatching { round(app, listOf(News(Talk.get(app).laptop.name, "Your render is finished. It took 42 minutes.", true)), true) }.onFailure { Log.w("LinkAgent", "car: $it") }
            // What came in meanwhile has its turn now.
            if (synchronized(this) { if (car(app) == null) queue.clear(); busy = queue.isNotEmpty(); busy }) runCatching { drive(app) }.onFailure { synchronized(this) { queue.clear(); busy = false } }
        }
    }

    private fun drive(c: Context) {
        val held = c.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "linkagent:car")
        while (true) {
            held.acquire(REST * 4)
            try {
                // Messages come in twos and threes, and nobody wants to hear this every few seconds.
                Thread.sleep(maxOf(1500, last + REST - SystemClock.elapsedRealtime()))
                var calls = 0
                while (c.getSystemService(AudioManager::class.java).mode != AudioManager.MODE_NORMAL && calls++ < 60) { held.acquire(REST); Thread.sleep(10_000) }
                val l = synchronized(this) { queue.toList().also { queue.clear() } }
                if (l.isNotEmpty() && car(c) != null && calls < 60) { round(c, Lines.together(l), false); last = SystemClock.elapsedRealtime() }
            } finally {
                runCatching { held.release() }
            }
            synchronized(this) { if (queue.isEmpty()) { busy = false; return } }
        }
    }

    private fun round(c: Context, l: List<News>, trial: Boolean) {
        val audio = c.getSystemService(AudioManager::class.java)
        val music = trial || audio.isMusicActive
        val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK).setAudioAttributes(SOUND).build()
        val stage = Stage(c)
        try {
            doing = "Speaking"
            val line = Lines.opening(l, music)
            // The recorded voice, once it is there. The phone's own says everything else.
            val recorded = if (line == Lines.OPENING) c.resources.getIdentifier(VOICE_LINE, "raw", c.packageName).takeIf { it != 0 } else null
            val first = if (line == null || recorded != null) null else stage.voice(line)
            audio.requestAudioFocus(focus)
            stage.open(if (l.any { it.laptop }) "Your laptop has news" else line.orEmpty())
            stage.play(raw(c, "wood"))
            if (recorded != null) stage.play(raw(c, VOICE_LINE)) else first?.let { stage.play(Uri.fromFile(it)) }
            doing = if (hears(c)) "Next, or say yeah" else "Waiting for the next button"
            if (stage.answer(WAIT, hears(c)) != true) return
            for (n in l) {
                doing = "Reading"
                stage.again()
                stage.voice(Lines.full(n))?.let { stage.play(Uri.fromFile(it)) }
                // Next goes on with the following one, previous has heard enough.
                if (stage.said == false) return
            }
        } finally {
            stage.close()
            audio.abandonAudioFocusRequest(focus)
            doing = ""
        }
    }

    private fun raw(c: Context, name: String): Uri = Uri.parse("android.resource://${c.packageName}/raw/$name")

    private val SOUND = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build()

    /** One time of speaking up: the sound, the buttons and the ear. Used from one thread. */
    private class Stage(private val c: Context) {
        /** Yes, no, or nothing yet. */
        @Volatile var said: Boolean? = null
            private set
        private var bell = CountDownLatch(1)
        private var player: MediaPlayer? = null
        private var hush: AudioTrack? = null
        private var ear: SpeechRecognizer? = null
        private var tts: TextToSpeech? = null
        private val file = File(c.cacheDir, "car.wav")
        private var session: MediaSession? = null

        private fun say(yes: Boolean) { synchronized(this) { if (said == null) said = yes; bell.countDown() }; runCatching { player?.pause() } }

        fun again() = synchronized(this) { said = null; bell = CountDownLatch(1) }

        fun open(title: String) {
            session = MediaSession(c, "LinkAgent").apply {
                setCallback(object : MediaSession.Callback() {
                    override fun onSkipToNext() = say(true)
                    override fun onFastForward() = say(true)
                    override fun onPlay() = say(true)
                    override fun onSkipToPrevious() = say(false)
                    override fun onRewind() = say(false)
                    override fun onPause() = say(false)
                    override fun onStop() = say(false)
                }, main)
                // Cars show this where the song's name is.
                setMetadata(MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, title).putString(MediaMetadata.METADATA_KEY_ARTIST, "Next: hear it. Previous: later").build())
                setPlaybackState(PlaybackState.Builder().setState(PlaybackState.STATE_PLAYING, 0, 1f).setActions(PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or
                    PlaybackState.ACTION_FAST_FORWARD or PlaybackState.ACTION_REWIND or PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_STOP).build())
                isActive = true
            }
        }

        /** Until it is over or a button was pressed. */
        fun play(from: Uri) {
            if (said != null) return
            val over = CountDownLatch(1)
            val p = MediaPlayer()
            try {
                p.setAudioAttributes(SOUND)
                p.setDataSource(c, from)
                p.setOnCompletionListener { over.countDown() }
                p.setOnErrorListener { _, _, _ -> over.countDown(); true }
                p.prepare()
                player = p
                p.start()
                val end = SystemClock.elapsedRealtime() + p.duration.coerceIn(0, 90_000) + 2000
                while (said == null && SystemClock.elapsedRealtime() < end && !over.await(60, TimeUnit.MILLISECONDS)) Unit
            } catch (e: Exception) {
                Log.w("LinkAgent", "car sound: $e")
            } finally {
                player = null
                runCatching { p.release() }
            }
        }

        /** Android gives the buttons to whoever began to play last, so silence plays while an answer is awaited. */
        private fun silence() {
            quiet()
            hush = runCatching {
                val rate = 8000
                AudioTrack.Builder().setAudioAttributes(SOUND).setTransferMode(AudioTrack.MODE_STATIC).setBufferSizeInBytes(rate * 2)
                    .setAudioFormat(AudioFormat.Builder().setSampleRate(rate).setEncoding(AudioFormat.ENCODING_PCM_16BIT).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
                    .build().apply { write(ShortArray(rate), 0, rate); setLoopPoints(0, rate, -1); play() }
            }.getOrNull()
        }

        private fun quiet() { hush?.let { runCatching { it.release() } }; hush = null }

        fun answer(ms: Long, voice: Boolean): Boolean? {
            silence()
            if (voice) listen()
            bell.await(ms, TimeUnit.MILLISECONDS)
            main.post { deaf() }
            quiet()
            return said
        }

        private fun listen() = main.post {
            if (said != null || !SpeechRecognizer.isRecognitionAvailable(c)) return@post
            runCatching {
                ear = SpeechRecognizer.createSpeechRecognizer(c).also {
                    it.setRecognitionListener(object : RecognitionListener {
                        private fun heard(b: Bundle?) { b?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION).orEmpty().firstNotNullOfOrNull(Lines::yes)?.let(::say) }
                        override fun onPartialResults(b: Bundle?) = heard(b)
                        // The music went on when the ear closed, and took the buttons with it.
                        override fun onResults(b: Bundle?) { heard(b); if (said == null) work() }
                        override fun onError(e: Int) { Log.i("LinkAgent", "car ear: $e"); if (said == null) work() }
                        override fun onReadyForSpeech(b: Bundle?) {}
                        override fun onBeginningOfSpeech() {}
                        override fun onRmsChanged(v: Float) {}
                        override fun onBufferReceived(b: ByteArray?) {}
                        override fun onEndOfSpeech() {}
                        override fun onEvent(t: Int, b: Bundle?) {}
                    })
                    it.startListening(Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                        .putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true).putExtra(RecognizerIntent.EXTRA_LANGUAGE, "en-IN"))
                }
            }.onFailure { Log.w("LinkAgent", "car ear: $it") }
        }

        private fun work() { main.postDelayed({ hush?.let { runCatching { it.pause(); it.play() } } }, 700) }

        private fun deaf() { ear?.let { runCatching { it.destroy() } }; ear = null }

        /** The words as sound, made by the phone's own voice, or null if it has none. */
        fun voice(text: String): File? {
            val t = tts ?: run {
                val ready = CountDownLatch(1)
                var ok = false
                val new = TextToSpeech(c) { ok = it == TextToSpeech.SUCCESS; ready.countDown() }
                if (!ready.await(6, TimeUnit.SECONDS) || !ok) { new.shutdown(); return null }
                // What people write is nobody else's business, so a voice that needs the internet is not taken.
                runCatching { if (new.voice?.isNetworkConnectionRequired == true) new.voices.firstOrNull { !it.isNetworkConnectionRequired && it.locale == new.voice.locale }?.let { new.voice = it } }
                tts = new
                new
            }
            val made = CountDownLatch(1)
            var good = false
            t.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
                override fun onStart(id: String?) {}
                override fun onDone(id: String?) { good = true; made.countDown() }
                @Deprecated("Deprecated in Java") override fun onError(id: String?) { made.countDown() }
            })
            if (t.synthesizeToFile(text, null, file, "car") != TextToSpeech.SUCCESS) return null
            made.await(15, TimeUnit.SECONDS)
            return file.takeIf { good }
        }

        fun close() {
            main.post { deaf() }
            quiet()
            session?.let { it.isActive = false; it.release() }
            tts?.shutdown()
            // Nobody's words stay behind.
            file.delete()
        }
    }
}
