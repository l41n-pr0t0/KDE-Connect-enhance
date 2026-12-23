package io.github.l41n_pr0t0.klink

import android.app.Activity
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.widget.Toast
import java.io.File
import org.json.JSONObject

/**
 * Sending to a computer. The core sends files from paths, so content from other apps is first
 * copied into the app's cache (`outgoing/`, emptied when the service starts).
 */
object Send {
    /** Paired devices as last listed, kept by the service, for sending without the UI. */
    @Volatile var paired: List<Device> = emptyList()

    /** One PC and one phone: the reachable paired computer, else the first paired one (the core queues for it). */
    fun target(): Device? = paired.firstOrNull { it.reachable } ?: paired.firstOrNull()

    /** Returns how many could not be read; the user is told. */
    fun files(context: Context, device: String, uris: List<Uri>): Int {
        val dir = batch(context)
        var unread = 0
        for (uri in uris) copy(context, uri, dir)?.let { Link.send("share $device ${it.path}") } ?: unread++
        report(context, unread)
        return unread
    }

    /** A folder picked with the system picker: copied with its tree, sent as one folder. */
    fun folder(context: Context, device: String, tree: Uri) {
        val root = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        val name = safe(query(context, root, DocumentsContract.Document.COLUMN_DISPLAY_NAME) ?: context.localized().getString(R.string.folder))
        val dir = File(batch(context), name).apply { mkdirs() }
        report(context, copyTree(context, tree, DocumentsContract.getTreeDocumentId(tree), dir))
        Link.send("share $device ${dir.path}")
    }

    fun text(device: String, text: String) {
        val t = text.trim()
        if (Regex("^https?://\\S+$").matches(t)) Link.send("share-url $device $t")
        else Link.send("share-text $device ${JSONObject.quote(text)}")
    }

    /** Android lets only the app in front read the clipboard, so this runs from a button. */
    fun clipboard(context: Context, device: String? = null): Boolean {
        val clip = context.getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 } ?: return false
        // Password managers and code apps mark what they copy as sensitive (Android 13+).
        if (Opt.bool(device, "clip_skip_sensitive", true) && clip.description.extras?.getBoolean("android.content.extra.IS_SENSITIVE") == true) return false
        clip.getItemAt(0)?.uri?.takeIf { clip.description.hasMimeType("image/*") }?.let { Clips.sendImage(context, it); return true }
        val text = clip.getItemAt(0)?.coerceToText(context)?.toString() ?: return false
        Link.send("clip ${JSONObject.quote(text)}")
        return true
    }

    /** Empties `outgoing/`, except what the core still has queued for a computer that is away. */
    fun clearCache(context: Context) {
        val queue = File(context.filesDir, "klink/queue.json")
        val queued = if (queue.exists()) queue.readText() else ""
        File(context.cacheDir, "outgoing").listFiles()?.filterNot { isQueued(queued, it.name) }?.forEach { it.deleteRecursively() }
    }

    private fun report(context: Context, unread: Int) {
        if (unread == 0) return
        val text = context.localized().resources.getQuantityString(R.plurals.files_unreadable, unread, unread)
        Handler(Looper.getMainLooper()).post { Toast.makeText(context.applicationContext, text, Toast.LENGTH_LONG).show() }
    }

    private fun batch(context: Context) =
        File(context.cacheDir, "outgoing/${System.currentTimeMillis()}").apply { mkdirs() }

    private fun copy(context: Context, uri: Uri, dir: File): File? = try {
        val name = safe(query(context, uri, OpenableColumns.DISPLAY_NAME) ?: uri.lastPathSegment ?: "file")
        val out = unique(File(dir, name))
        out.takeIf { save(context, uri, it) }
    } catch (_: Exception) { null }

    /** False when [uri] could not be read to its end; no half file is left. */
    private fun save(context: Context, uri: Uri, out: File): Boolean = try {
        context.contentResolver.openInputStream(uri)!!.use { input -> out.outputStream().use { input.copyTo(it) } }
        true
    } catch (_: Exception) { out.delete(); false }

    /** Returns how many files (or whole folders) could not be read. */
    private fun copyTree(context: Context, tree: Uri, parentId: String, dir: File): Int {
        var unread = 0
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parentId)
        val cols = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
        )
        val listing = try { context.contentResolver.query(children, cols, null, null, null) } catch (_: Exception) { null } ?: return 1
        listing.use { c ->
            while (c.moveToNext()) {
                val id = c.getString(0)
                val name = safe(c.getString(1) ?: continue)
                if (c.getString(2) == DocumentsContract.Document.MIME_TYPE_DIR) {
                    unread += copyTree(context, tree, id, File(dir, name).apply { mkdirs() })
                } else {
                    val uri = DocumentsContract.buildDocumentUriUsingTree(tree, id)
                    if (!save(context, uri, unique(File(dir, name)))) unread++
                }
            }
        }
        return unread
    }

    private fun query(context: Context, uri: Uri, column: String): String? = try {
        context.contentResolver.query(uri, arrayOf(column), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
    } catch (_: Exception) { null }

    private fun unique(f: File): File {
        if (!f.exists()) return f
        var i = 1
        while (true) { val g = File(f.parentFile, "${f.nameWithoutExtension} ($i)${if (f.extension.isEmpty()) "" else "." + f.extension}"); if (!g.exists()) return g; i++ }
    }
}

/** Whether [batch], a folder of `outgoing/`, holds something named in queue.json. */
fun isQueued(queue: String, batch: String) = "/outgoing/$batch/" in queue

/** A file name from another app: no folders, never empty. */
fun safe(name: String) = name.replace(Regex("[/\u0000\r\n]"), "_").trim().ifEmpty { "file" }.let { if (it == "." || it == "..") "file" else it }

/** The "Knit" entry in other apps' share sheets. */
class ShareActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        startForegroundService(Intent(this, KlinkService::class.java))
        val device = Send.target()
        if (device == null) {
            Toast.makeText(this, localized().getString(R.string.pair_first), Toast.LENGTH_SHORT).show()
            finish(); return
        }
        val i = intent
        @Suppress("DEPRECATION")
        val uris: List<Uri> = when (i.action) {
            Intent.ACTION_SEND -> listOfNotNull(i.getParcelableExtra(Intent.EXTRA_STREAM))
            Intent.ACTION_SEND_MULTIPLE -> i.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
            else -> emptyList()
        }
        val text = i.getStringExtra(Intent.EXTRA_TEXT)
        Toast.makeText(this, localized().getString(R.string.sending_to, device.name), Toast.LENGTH_SHORT).show()
        // The read grant on the shared items lasts while this activity does: finish after copying.
        Thread {
            if (uris.isNotEmpty()) Send.files(this, device.id, uris) else if (text != null) Send.text(device.id, text)
            runOnUiThread { finish() }
        }.start()
    }
}
