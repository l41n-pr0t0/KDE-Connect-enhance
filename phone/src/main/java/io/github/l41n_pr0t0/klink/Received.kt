package io.github.l41n_pr0t0.klink

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import java.io.File
import java.io.IOException

/**
 * The folder the user chose for received files (ADR-069), through Android's own folder picker: that takes
 * no permission and also gives memory cards. Without one, files go to [USUAL].
 */
object Received {
    const val USUAL = "Downloads/Knit"
    private const val ACCESS = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION

    fun folder(): Uri? = Opt.string("app", "received_in")?.let(Uri::parse)

    /** `null`: back to [USUAL]. */
    fun choose(context: Context, tree: Uri?) {
        val r = context.contentResolver
        val old = folder()
        if (tree != null) r.takePersistableUriPermission(tree, ACCESS)
        Opt.put("app", "received_in", tree?.toString())
        if (old != null && old != tree) runCatching { r.releasePersistableUriPermission(old, ACCESS) }
    }

    /** How a folder is called on screen: `primary:Pictures/PC` is Pictures/PC. */
    fun name(documentId: String) = documentId.substringAfter(':').trim('/').ifEmpty { documentId.substringBefore(':') }

    fun name(tree: Uri) = name(DocumentsContract.getTreeDocumentId(tree))

    /** Moves [file] into the chosen folder, in the folders [inside] of it. Throws when that can't be written to. */
    fun put(context: Context, tree: Uri, inside: String, file: File, mime: String): Uri {
        val r = context.contentResolver
        fun make(parent: Uri, type: String, name: String) = DocumentsContract.createDocument(r, parent, type, name) ?: throw IOException("cannot make $name")
        var dir = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        for (name in inside.split('/').filter { it.isNotEmpty() }) dir = child(context, tree, dir, name) ?: make(dir, Document.MIME_TYPE_DIR, name)
        val uri = make(dir, mime, file.name)
        try {
            (r.openOutputStream(uri) ?: throw IOException("cannot open ${file.name}")).use { out -> file.inputStream().use { it.copyTo(out) } }
        } catch (e: Exception) {
            runCatching { DocumentsContract.deleteDocument(r, uri) }
            throw e
        }
        file.delete()
        return uri
    }

    private fun child(context: Context, tree: Uri, dir: Uri, name: String): Uri? {
        val all = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getDocumentId(dir))
        return context.contentResolver.query(all, arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE), null, null, null)?.use { c ->
            generateSequence { if (c.moveToNext()) c else null }
                .find { it.getString(1) == name && it.getString(2) == Document.MIME_TYPE_DIR }
                ?.let { DocumentsContract.buildDocumentUriUsingTree(tree, it.getString(0)) }
        }
    }
}
