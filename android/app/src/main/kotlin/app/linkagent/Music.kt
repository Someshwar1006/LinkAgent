package app.linkagent

import android.content.ComponentName
import android.content.Context
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSession
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import kotlin.concurrent.thread
import kotlin.math.abs

/** Lines of a song and when they are sung. */
class Sung(val at: LongArray, val lines: List<String>) {
    fun line(ms: Long): Int { var i = -1; for (k in at.indices) if (at[k] <= ms) i = k; return i }

    companion object {
        private val LINE = Regex("^\\[(\\d+):(\\d+(?:\\.\\d+)?)](.*)")
        fun read(s: String): Sung { val l = s.lines().mapNotNull { LINE.find(it)?.destructured?.let { (m, x, w) -> m.toLong() * 60_000 + (x.toDouble() * 1000).toLong() to w.trim() } }; return Sung(LongArray(l.size) { l[it].first }, l.map { it.second }) }
        /** Without "feat." and "Remastered", which others leave out. */
        fun plain(t: String) = t.replace(Regex("(?i)\\s*[(\\[](feat|ft|with|from)\\b.*?[)\\]]|\\s+-\\s+(from|remaster|\\d{4}).*$"), "").trim()

        private fun get(path: String, vararg q: Pair<String, String>): String? {
            val u = URL("https://lrclib.net/api/$path?" + q.joinToString("&") { (k, v) -> k + "=" + URLEncoder.encode(v, "UTF-8") })
            val c = u.openConnection() as HttpURLConnection
            c.connectTimeout = 8000; c.readTimeout = 12_000
            c.setRequestProperty("User-Agent", "CarLyrics/1")
            return try { if (c.responseCode == 200) c.inputStream.use { String(it.readNBytes(2_000_000)) } else null } finally { c.disconnect() }
        }

        /** Exactly this recording, or else the closest one of the same length. Only title, artist, album and length are sent. */
        fun find(title: String, artist: String, album: String, ms: Long): Sung? {
            val who = artist.split(Regex(",|;| & "))[0].trim()
            get("get", "track_name" to title, "artist_name" to who, "album_name" to album, "duration" to "${ms / 1000}")?.let { r -> JSONObject(r).let { o -> if (!o.isNull("syncedLyrics")) return read(o.getString("syncedLyrics")) } }
            val l = JSONArray(get("search", "track_name" to plain(title), "artist_name" to who) ?: return null)
            return (0 until l.length()).map { l.getJSONObject(it) }.filter { !it.isNull("syncedLyrics") }.map { abs(it.optDouble("duration", 0.0) - ms / 1000.0) to it }.filter { it.first < 4 }.minByOrNull { it.first }?.let { read(it.second.getString("syncedLyrics")) }
        }
    }
}

/** What Spotify plays, for the dashboard. Android tells it to apps that may read notifications. */
class Music(private val c: Context, private val changed: () -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val all = c.getSystemService(MediaSessionManager::class.java)
    private val me = ComponentName(c, AlarmListener::class.java)
    private val seen = MediaSessionManager.OnActiveSessionsChangedListener { find() }
    private var it: MediaController? = null
    var title = ""; private set
    var artist = ""; private set
    var art: Bitmap? = null; private set
    var length = 0L; private set
    var words: Sung? = null; private set
    var why = ""; private set
    /** When this song began to show. */
    var since = -60_000L; private set
    val there get() = it != null
    val state: PlaybackState? get() = it?.playbackState
    val plays get() = state?.state == PlaybackState.STATE_PLAYING
    val data: MediaMetadata? get() = it?.metadata

    private val ear = object : MediaController.Callback() {
        override fun onMetadataChanged(m: MediaMetadata?) = song()
        override fun onPlaybackStateChanged(s: PlaybackState?) = changed()
        override fun onSessionDestroyed() = find()
    }

    fun open() { runCatching { all.addOnActiveSessionsChangedListener(seen, me); find() }.onFailure { why = "Needs access to notifications" } }
    fun close() { runCatching { all.removeOnActiveSessionsChangedListener(seen) }; it?.unregisterCallback(ear); it = null }

    private fun find() {
        it?.unregisterCallback(ear)
        it = runCatching { all.getActiveSessions(me).firstOrNull { s -> s.packageName == Ride.SPOTIFY } }.getOrNull()?.also { s -> s.registerCallback(ear, main) }
        song(); changed()
    }

    private fun song() {
        val m = it?.metadata ?: return
        val t = m.getString(MediaMetadata.METADATA_KEY_TITLE).orEmpty()
        val a = m.getString(MediaMetadata.METADATA_KEY_ARTIST).orEmpty()
        val p = m.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART) ?: m.getBitmap(MediaMetadata.METADATA_KEY_ART)
        length = m.getLong(MediaMetadata.METADATA_KEY_DURATION)
        val fresh = t != title || a != artist
        if (p != null || fresh) art = p
        title = t; artist = a
        if (fresh && t.isNotEmpty()) {
            since = SystemClock.elapsedRealtime()
            words = null
            if (!Opt.WORDS.on(c)) why = "" else {
                why = "Looking for the lyrics"
                val album = m.getString(MediaMetadata.METADATA_KEY_ALBUM).orEmpty()
                val ms = length
                thread(name = "lyrics") {
                    val (w, y) = runCatching { Sung.find(t, a, album, ms) to "No lyrics for this song" }.getOrElse { null to "No lyrics without internet" }
                    main.post { if (t == title && a == artist) { words = w?.takeIf { it.lines.isNotEmpty() }; why = if (words == null) y else ""; changed() } }
                }
            }
        }
        changed()
    }

    fun now(): Long = state?.let { it.position + if (it.state == PlaybackState.STATE_PLAYING) ((SystemClock.elapsedRealtime() - it.lastPositionUpdateTime) * it.playbackSpeed).toLong() else 0 } ?: 0
    fun step(by: Int) { it?.transportControls?.let { t -> if (by > 0) t.skipToNext() else t.skipToPrevious() } }
    fun toggle() { it?.transportControls?.let { t -> if (plays) t.pause() else t.play() } }

    /** For pictures of the dashboard. */
    fun pretend(t: String, a: String, w: Sung?) { title = t; artist = a; words = w; length = 200_000 }
}

/** One press and two presses of the same button. The first waits until it is clear that there is no second. */
class Presses(private val later: (Long, () -> Unit) -> Unit, private val one: (Int) -> Unit, private val two: (Int) -> Unit) {
    private var held = 0
    private var n = 0

    fun press(by: Int) {
        if (held == by) { held = 0; n++; two(by); return }
        if (held != 0) one(held)
        held = by
        val mine = ++n
        later(WAIT) { if (n == mine && held == by) { held = 0; one(by) } }
    }

    companion object { const val WAIT = 450L }
}

/**
 * The car's next and back buttons, while the dashboard is open. Android gives them to the player that began last, so this plays
 * silence. One press goes on to Spotify, two change the page. Cars that send a long press as "fast forward" change the page too.
 */
class Keys(private val c: Context, private val music: Music, private val page: (Int) -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val presses = Presses({ ms, f -> main.postDelayed(f, ms) }, music::step, page)
    private var session: MediaSession? = null
    private var hush: AudioTrack? = null
    private var played = false

    /** Looked at every second. The voice in the car has the buttons while it speaks. */
    fun look(want: Boolean) {
        if (!want || !music.there || Drive.doing.isNotEmpty()) return close()
        val s = session ?: open().also { session = it }
        // Spotify began to play after us, so it would get the buttons.
        if (music.plays != played) { played = music.plays; runCatching { hush?.stop(); hush?.play() } }
        if (!played && hush != null) { hush?.release(); hush = null } else if (played && hush == null) hush = silence()
        music.data?.let { runCatching { s.setMetadata(it) } }
        s.setPlaybackState(PlaybackState.Builder().setState(if (played) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED, music.now(), if (played) 1f else 0f).setActions(PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or
            PlaybackState.ACTION_FAST_FORWARD or PlaybackState.ACTION_REWIND or PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE).build())
    }

    private fun open() = MediaSession(c, "LinkAgent dashboard").apply {
        setCallback(object : MediaSession.Callback() {
            override fun onSkipToNext() { Log.i("LinkAgent", "car button: next"); presses.press(1) }
            override fun onSkipToPrevious() { Log.i("LinkAgent", "car button: back"); presses.press(-1) }
            override fun onFastForward() { Log.i("LinkAgent", "car button: forward"); page(1) }
            override fun onRewind() { Log.i("LinkAgent", "car button: rewind"); page(-1) }
            override fun onPlay() = music.toggle()
            override fun onPause() = music.toggle()
        }, main)
        isActive = true
    }

    private fun silence(): AudioTrack? = runCatching {
        val quiet = ByteArray(16_000)
        AudioTrack.Builder().setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setAudioFormat(AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(8000).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
            .setTransferMode(AudioTrack.MODE_STATIC).setBufferSizeInBytes(quiet.size).build().apply { write(quiet, 0, quiet.size); setLoopPoints(0, quiet.size / 2, -1); play() }
    }.onFailure { Log.w("LinkAgent", "silence: $it") }.getOrNull()

    fun close() { session?.release(); session = null; hush?.release(); hush = null; played = false }
}
