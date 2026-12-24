package io.github.l41n_pr0t0.klink

import android.Manifest
import android.app.WallpaperManager
import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.database.ContentObserver
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.util.Log
import android.util.Size
import java.io.ByteArrayOutputStream
import java.io.File
import java.security.MessageDigest
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/**
 * This phone's photos and wallpaper for a computer's Knit window (ADR-066). The core turns what
 * the computer asks into `photos-want` lines, answered with `photos-push`: a JSON body and, for
 * pictures, a file. Android gives both only to apps with All files access.
 */
object Photos {
    private const val PAGE = 30
    private const val THUMB = 320
    private const val VIEW = 2048
    private const val WALLPAPER = 1600

    /** What the wallpaper takes besides All files access. */
    val PERMISSION = if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_IMAGES else Manifest.permission.READ_EXTERNAL_STORAGE

    /** Where phones keep the kinds a computer can ask for alone. */
    private val FOLDERS = mapOf("camera" to "%/DCIM/Camera/%", "screenshots" to "%/Screenshots/%")

    /** Which wallpaper a computer gets (`wallpaper` in its options). */
    const val OWN = 0
    const val PICKED = 1
    const val NONE = 2

    private var app: Context? = null
    private val io = Executors.newFixedThreadPool(2)
    private val thumbs = Executors.newFixedThreadPool(4)
    private val main = Handler(Looper.getMainLooper())
    private var media: ContentObserver? = null
    private var colors: WallpaperManager.OnColorsChangedListener? = null
    private val tellPhotos = Runnable { changed("photos") }
    private val tellWallpaper = Runnable { changed("wallpaper") }

    fun start(context: Context) {
        val c = context.applicationContext
        app = c
        if (Build.VERSION.SDK_INT >= 27 && colors == null) {
            // The lock screen's and the home screen's changes come one after the other.
            colors = WallpaperManager.OnColorsChangedListener { _, _ -> later(tellWallpaper) }
                .also { WallpaperManager.getInstance(c).addOnColorsChangedListener(it, main) }
        }
    }

    fun stop() {
        val c = app ?: return
        if (Build.VERSION.SDK_INT >= 27) colors?.let(WallpaperManager.getInstance(c)::removeOnColorsChangedListener)
        media?.let(c.contentResolver::unregisterContentObserver)
        colors = null; media = null
    }

    private fun later(what: Runnable) { main.removeCallbacks(what); main.postDelayed(what, 2000) }

    /** `photos` or `wallpaper`: the computers ask again for what they show. */
    fun changed(what: String) = Link.send("photos-changed $what")

    /** The computer deletes the wallpaper it has. */
    fun forget(device: String) = push(device, JSONObject().put("kind", "wallpaper").put("key", ""))

    fun onLine(line: String) {
        val c = app ?: return
        // A computer that connected before the app listened has asked in vain.
        if (line == "link-up") return changed("wallpaper")
        val (device, ask) = parseWant(line) ?: return
        io.execute {
            when (ask.optString("want")) {
                "page" -> page(c, device, ask)
                "view" -> view(c, device, ask.optLong("id"))
                "save" -> find(c, ask.optLong("id"))?.path?.takeIf { '\n' !in it }?.let { Link.send("share $device $it") }
                "wallpaper" -> wallpaper(c, device, ask.optString("have"))
            }
        }
    }

    // ---- photos ------------------------------------------------------------------------------

    private class Item(val id: Long, val at: Long, val name: String, val video: Boolean, val path: String?) {
        val uri: Uri = ContentUris.withAppendedId(if (video) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI, id)
    }

    /** Newest first. Needs Android 11, as [Sync.allowed] does. */
    private fun query(c: Context, where: String, args: List<Any>, limit: Int): List<Item> {
        val m = MediaStore.Files.FileColumns.MEDIA_TYPE
        @Suppress("DEPRECATION")
        val cols = arrayOf("_id", "date_added", "_display_name", m, MediaStore.MediaColumns.DATA)
        val how = Bundle().apply {
            putString(ContentResolver.QUERY_ARG_SQL_SELECTION, "$m IN (1, 3) AND ($where)") // images and videos
            putStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, args.map { "$it" }.toTypedArray())
            putString(ContentResolver.QUERY_ARG_SQL_SORT_ORDER, "date_added DESC, _id DESC")
            putInt(ContentResolver.QUERY_ARG_LIMIT, limit)
        }
        return c.contentResolver.query(MediaStore.Files.getContentUri("external"), cols, how, null)?.use { cur ->
            buildList { while (cur.moveToNext()) add(Item(cur.getLong(0), cur.getLong(1), cur.getString(2) ?: "", cur.getInt(3) == 3, cur.getString(4))) }
        }.orEmpty()
    }

    private fun find(c: Context, id: Long) = if (Sync.allowed()) query(c, "_id = ?", listOf(id), 1).firstOrNull() else null

    private fun page(c: Context, device: String, ask: JSONObject) {
        val only = ask.optString("only")
        val body = JSONObject().put("kind", "page").put("only", only).put("today", LocalDate.now().toEpochDay())
        if (ask.has("at")) body.put("at", ask.getLong("at"))
        if (!Sync.allowed()) return push(device, body.put("error", if (Sync.possible) "no-access" else "too-old"))
        watch(c)
        val (at, id) = ask.optLong("at") to ask.optLong("id")
        // One more than a page tells whether there are more.
        val (before, args) = if (ask.has("at")) "(date_added < ? OR (date_added = ? AND _id < ?))" to listOf(at, at, id) else "1" to emptyList()
        val folder = FOLDERS[only]
        val found = if (folder == null) query(c, before, args, PAGE + 1) else query(c, "$before AND _data LIKE ?", args + folder, PAGE + 1)
        val items = found.take(PAGE)
        val small = thumbs.invokeAll(items.map { i -> Callable { thumb(c, i, THUMB) } }).map { it.get() }
        val list = items.zip(small) { i, jpeg ->
            JSONObject().put("id", i.id).put("at", i.at).put("day", day(i.at)).put("name", i.name).put("video", i.video).put("len", jpeg?.size ?: 0)
        }
        body.put("more", found.size > PAGE).put("items", JSONArray(list))
        push(device, body, small.filterNotNull())
    }

    /** The day of a photo, by this phone's clock: the computer may be in another time zone. */
    private fun day(at: Long) = Instant.ofEpochSecond(at).atZone(ZoneId.systemDefault()).toLocalDate().toEpochDay()

    private fun thumb(c: Context, i: Item, side: Int): ByteArray? =
        if (Build.VERSION.SDK_INT < 29) null
        else runCatching { jpeg(c.contentResolver.loadThumbnail(i.uri, Size(side, side), null)) }.getOrNull()

    private fun view(c: Context, device: String, id: Long) {
        val i = find(c, id)
        val jpeg = i?.let { if (it.video) thumb(c, it, VIEW) else runCatching { jpeg(Clips.read(c, it.uri, VIEW)) }.getOrNull() ?: thumb(c, it, VIEW) }
        push(device, JSONObject().put("kind", "view").put("id", id), listOfNotNull(jpeg))
    }

    /** From the first time a computer looks at the photos on, it hears of new ones. */
    @Synchronized private fun watch(c: Context) {
        if (media != null) return
        media = object : ContentObserver(main) {
            override fun onChange(selfChange: Boolean) = later(tellPhotos)
        }.also { o ->
            for (uri in listOf(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, MediaStore.Video.Media.EXTERNAL_CONTENT_URI))
                c.contentResolver.registerContentObserver(uri, true, o)
        }
    }

    // ---- wallpaper ---------------------------------------------------------------------------

    fun pickedFile(c: Context, device: String) = File(c.filesDir, "wallpaper-$device.jpg")

    /** Keeps a picture of the user's own as the wallpaper for one computer; false when it can't be read. */
    fun pick(c: Context, device: String, uri: Uri): Boolean =
        runCatching { pickedFile(c, device).writeBytes(jpeg(Clips.read(c, uri, WALLPAPER))) }.isSuccess

    private fun wallpaper(c: Context, device: String, have: String) {
        val picture = runCatching {
            when (Opt.int(device, "wallpaper", OWN)) {
                OWN -> own(c)
                PICKED -> pickedFile(c, device).takeIf { it.exists() }?.readBytes()
                else -> null
            }
        }.onFailure { Log.w("Knit", "cannot read the wallpaper", it) }.getOrNull() ?: return forget(device)
        val key = MessageDigest.getInstance("SHA-256").digest(picture).take(16).joinToString("") { "%02x".format(it) }
        push(device, JSONObject().put("kind", "wallpaper").put("key", key), if (key == have) emptyList() else listOf(picture))
    }

    /** Some live wallpapers, Samsung's among them, have only a small icon as their preview. */
    private fun isPicture(d: Drawable) = minOf(d.intrinsicWidth, d.intrinsicHeight) >= 480

    /** The home screen's wallpaper; of a live one, its preview, or none if that is only an icon. */
    private fun own(c: Context): ByteArray? {
        // Without the access Android 13 and later hand out the default wallpaper instead.
        if (!Sync.allowed()) return null
        val w = WallpaperManager.getInstance(c)
        val live = w.wallpaperInfo
        @Suppress("MissingPermission")
        val picture = (if (live != null) live.loadThumbnail(c.packageManager)?.takeIf(::isPicture) else w.drawable)?.let(::draw)
        w.forgetLoadedWallpaper()
        return picture?.let(::jpeg)
    }

    private fun draw(d: Drawable): Bitmap? {
        val (w, h) = d.intrinsicWidth to d.intrinsicHeight
        if (w <= 0 || h <= 0) return null
        val scale = (WALLPAPER.toFloat() / maxOf(w, h)).coerceAtMost(1f)
        val out = Bitmap.createBitmap((w * scale).toInt().coerceAtLeast(1), (h * scale).toInt().coerceAtLeast(1), Bitmap.Config.ARGB_8888)
        d.setBounds(0, 0, out.width, out.height)
        d.draw(Canvas(out))
        return out
    }

    // ---- sending -----------------------------------------------------------------------------

    /** In sRGB, as the window shows it; phones take photos in wider colours. */
    private fun jpeg(b: Bitmap): ByteArray {
        val plain = if (b.colorSpace?.isSrgb != false) b
        else Bitmap.createBitmap(b.width, b.height, Bitmap.Config.ARGB_8888).also { Canvas(it).drawBitmap(b, 0f, 0f, null) }
        return ByteArrayOutputStream().also { plain.compress(Bitmap.CompressFormat.JPEG, 85, it) }.toByteArray()
    }

    private fun push(device: String, body: JSONObject, pictures: List<ByteArray> = emptyList()) {
        val c = app ?: return
        var file = "-"
        if (pictures.isNotEmpty()) {
            val dir = File(c.cacheDir, "photos").apply { mkdirs() }
            // The core reads a file soon after it is told of it.
            dir.listFiles()?.filter { it.lastModified() < System.currentTimeMillis() - 600_000 }?.forEach { it.delete() }
            file = File.createTempFile("push", ".bin", dir).apply { outputStream().use { o -> pictures.forEach(o::write) } }.path
        }
        Link.send("photos-push $device $file $body")
    }
}

/** `photos-want <device> <json>`; null for any other line. */
fun parseWant(line: String): Pair<String, JSONObject>? {
    val w = line.split(' ', limit = 3)
    if (w.size < 3 || w[0] != "photos-want") return null
    return runCatching { w[1] to JSONObject(w[2]) }.getOrNull()
}
