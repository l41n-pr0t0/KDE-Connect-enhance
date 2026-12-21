package io.github.l41n_pr0t0.klink

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONException
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.abs

data class LyricLine(val atMs: Long, val text: String)

/** [timed]: the lines carry times (LRC); else they are plain text, [LyricLine.atMs] 0. */
data class Lyrics(val lines: List<LyricLine>, val timed: Boolean)

/** Lyrics from LRCLIB (lrclib.net, free and open): the song's title and artist are sent there. */
object LyricsSource {
    private val NONE = Lyrics(emptyList(), false)
    private val cache = ConcurrentHashMap<String, Lyrics>()

    /** The lyrics, or none found ([Lyrics.lines] empty). Network errors are not cached. */
    suspend fun find(title: String, artist: String, lengthMs: Long): Lyrics {
        val (t, a) = clean(title, artist)
        if (t.isBlank()) return NONE
        val key = "$t|$a"
        cache[key]?.let { return it }
        return withContext(Dispatchers.IO) {
            val found = search("track_name=${enc(t)}" + if (a.isNotBlank()) "&artist_name=${enc(a)}" else "")
                ?.let { pick(it, lengthMs) }
                ?: search("q=${enc("$a $t".trim())}")?.let { pick(it, lengthMs) }
            when {
                found != null -> found.also { cache[key] = it }
                else -> NONE
            }
        }
    }

    /**
     * Video titles carry more than the song: "Artist - Song (Official Video)" from a channel
     * called "ArtistVEVO" or "Artist - Topic". Returns (song, artist).
     */
    fun clean(title: String, artist: String): Pair<String, String> {
        var t = title.replace(NOISE, "").trim()
        var a = artist.replace(Regex("""\s*-\s*Topic$"""), "").replace(Regex("""VEVO$"""), "").trim()
        val dash = t.indexOf(" - ")
        if (dash > 0) {
            a = t.substring(0, dash).trim()
            t = t.substring(dash + 3).trim()
        }
        return t to a
    }

    /** `[mm:ss.xx] text`, several stamps on a line allowed; sorted by time. */
    fun parseLrc(text: String): List<LyricLine> = text.lines().flatMap { line ->
        val stamps = STAMP.findAll(line).toList()
        if (stamps.isEmpty()) return@flatMap emptyList()
        val words = line.substring(stamps.last().range.last + 1).trim().ifEmpty { "♪" }
        stamps.map { m ->
            val ms = m.groupValues[1].toLong() * 60_000 + (m.groupValues[2].toDouble() * 1000).toLong()
            LyricLine(ms, words)
        }
    }.sortedBy { it.atMs }

    private fun pick(results: JSONArray, lengthMs: Long): Lyrics? {
        val items = (0 until results.length()).map { results.getJSONObject(it) }
        // Closest in length first, when the player gives one.
        val ordered = if (lengthMs > 0) items.sortedBy { abs(it.optDouble("duration", 0.0) * 1000 - lengthMs) } else items
        ordered.firstNotNullOfOrNull { it.optString("syncedLyrics").takeIf { s -> s.isNotBlank() && s != "null" } }
            ?.let { lrc -> parseLrc(lrc).takeIf { it.isNotEmpty() }?.let { return Lyrics(it, true) } }
        return ordered.firstNotNullOfOrNull { it.optString("plainLyrics").takeIf { s -> s.isNotBlank() && s != "null" } }
            ?.let { plain -> Lyrics(plain.lines().map { LyricLine(0, it.trim()) }, false) }
    }

    private fun search(query: String): JSONArray? = try {
        val c = URL("https://lrclib.net/api/search?$query").openConnection() as HttpURLConnection
        c.connectTimeout = 8000
        c.readTimeout = 8000
        // LRCLIB asks apps to name themselves.
        c.setRequestProperty("User-Agent", "KLINK (https://github.com/l41n-pr0t0/KDE-Connect-enhance)")
        try {
            if (c.responseCode == 200) JSONArray(c.inputStream.bufferedReader().readText()).takeIf { it.length() > 0 } else null
        } finally {
            c.disconnect()
        }
    } catch (e: IOException) {
        null
    } catch (e: JSONException) {
        null
    }

    private fun enc(s: String) = URLEncoder.encode(s, "UTF-8")

    private val STAMP = Regex("""\[(\d+):(\d+(?:\.\d+)?)]""")
    private val NOISE = Regex(
        """\s*[(\[][^)\]]*(official|video|lyric|audio|visuali[sz]er|\bhd\b|4k|\bmv\b|remaster)[^)\]]*[)\]]""",
        RegexOption.IGNORE_CASE,
    )
}
