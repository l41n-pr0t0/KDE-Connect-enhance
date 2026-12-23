package io.github.l41n_pr0t0.klink

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray

/** One thing copied before: a text, or an image as a file of the core. */
data class ClipItem(val key: String, val text: String?, val image: String?)

object Clips {
    /** `clips [{"key":…,"at":…,"text"|"image":…}]`, newest first; null for any other line. */
    fun parse(line: String): List<ClipItem>? {
        if (!line.startsWith("clips [")) return null
        val a = runCatching { JSONArray(line.substringAfter(' ')) }.getOrNull() ?: return null
        return (0 until a.length()).map(a::getJSONObject).map { o ->
            ClipItem(o.getString("key"), if (o.has("text")) o.getString("text") else null, if (o.has("image")) o.getString("image") else null)
        }
    }

    fun setText(context: Context, text: String) =
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Knit", text))

    /** Other apps read the image through the FileProvider; Android grants it to the one that pastes. */
    fun setImage(context: Context, file: File) {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newUri(context.contentResolver, "Knit", uri))
    }

    /** Sends an image another app copied, as the PNG the computers take. */
    fun sendImage(context: Context, uri: Uri) = Thread {
        try {
            val out = File(File(context.cacheDir, "outgoing").apply { mkdirs() }, "clipboard.png")
            context.contentResolver.openInputStream(uri)!!.use { input ->
                if (context.contentResolver.getType(uri) == "image/png") out.outputStream().use { input.copyTo(it) }
                else out.outputStream().use { BitmapFactory.decodeStream(input)!!.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
            Link.send("clip-image ${out.path}")
        } catch (_: Exception) {
            context.mainExecutor.execute { Toast.makeText(context, context.localized().getString(R.string.failure_unreadable), Toast.LENGTH_SHORT).show() }
        }
    }.start()
}

/** What was copied on this phone's side or a computer's: tap to copy it again. */
@Composable
fun ClipsScreen(onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    var items by remember { mutableStateOf<List<ClipItem>?>(null) }
    LaunchedEffect(Unit) {
        Link.send("clips")
        Link.events.collect { line ->
            if (line == "clips-changed" || line == "link-up") Link.send("clips") else Clips.parse(line)?.let { items = it }
        }
    }
    fun use(c: ClipItem) {
        if (c.text != null) Clips.setText(context, c.text) else c.image?.let { Clips.setImage(context, File(it)) }
        Link.send("clip-use ${c.key}")
        // Android 13 and later show what was copied themselves.
        if (Build.VERSION.SDK_INT < 33 && c.text != null) Toast.makeText(context, context.getString(R.string.text_copied), Toast.LENGTH_SHORT).show()
    }
    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        TopBar(stringResource(R.string.clipboard_history), onBack) {
            if (!items.isNullOrEmpty()) Text(stringResource(R.string.clear), color = Accent, fontSize = 15.sp,
                modifier = Modifier.clip(RoundedCornerShape(12.dp)).clickable { Link.send("clip-clear") }.padding(horizontal = 12.dp, vertical = 14.dp))
        }
        if (items?.isEmpty() == true) Text(stringResource(R.string.nothing_copied), color = Muted, fontSize = 15.sp, modifier = Modifier.padding(12.dp))
        LazyColumn {
            items(items.orEmpty(), key = { it.key }) { c ->
                Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).clickable { use(c) }.padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f).padding(vertical = 12.dp)) {
                        if (c.text != null) Text(c.text.trim(), color = Fg, fontSize = 16.sp, maxLines = 3, overflow = TextOverflow.Ellipsis)
                        else Thumbnail(c.image.orEmpty())
                    }
                    IconButton(Icons.CLOSE, stringResource(R.string.delete), { Link.send("clip-delete ${c.key}") }, Muted)
                }
                HorizontalDivider(color = Line, thickness = 1.dp)
            }
        }
    }
}

@Composable
private fun Thumbnail(path: String) {
    val bitmap by produceState<Bitmap?>(null, path) {
        value = withContext(Dispatchers.IO) {
            val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }.also { BitmapFactory.decodeFile(path, it) }
            // Small enough for a row: a whole screenshot per entry would fill the memory.
            BitmapFactory.decodeFile(path, BitmapFactory.Options().apply { inSampleSize = (maxOf(size.outWidth, size.outHeight) / 512).coerceAtLeast(1) })
        }
    }
    val label = stringResource(R.string.image)
    bitmap?.let { Image(it.asImageBitmap(), label, Modifier.heightIn(max = 120.dp).clip(RoundedCornerShape(10.dp))) }
        ?: Text(label, color = Muted, fontSize = 16.sp)
}
