package io.github.l41n_pr0t0.klink

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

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

    /** What this phone's clipboard holds now, or null. Android lets only the app in front read it. */
    fun now(context: Context, device: String?): Now? {
        val clip = context.getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 } ?: return null
        // Password managers and code apps mark what they copy as sensitive (Android 13+).
        if (Opt.bool(device, "clip_skip_sensitive", true) && clip.description.extras?.getBoolean("android.content.extra.IS_SENSITIVE") == true) return null
        val item = clip.getItemAt(0)
        item.uri?.takeIf { clip.description.hasMimeType("image/*") }?.let { return Now(null, it) }
        return item.coerceToText(context)?.toString()?.takeIf { it.isNotBlank() }?.let { Now(it, null) }
    }

    /** An image of another app as the PNG file the computers take; null when it can't be read. */
    fun png(context: Context, uri: Uri): File? = try {
        val out = File.createTempFile("clip", ".png", File(context.cacheDir, "outgoing").apply { mkdirs() })
        if (context.contentResolver.getType(uri) == "image/png") context.contentResolver.openInputStream(uri)!!.use { i -> out.outputStream().use { i.copyTo(it) } }
        else out.outputStream().use { read(context, uri).compress(Bitmap.CompressFormat.PNG, 100, it) }
        out
    } catch (_: Exception) { null }

    /** Upright, and no larger than [MAX_SIDE]: a 200-megapixel photo fits neither the memory nor a clipboard. */
    private fun read(context: Context, uri: Uri): Bitmap {
        if (Build.VERSION.SDK_INT >= 28) return ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { d, info, _ ->
            d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            val side = maxOf(info.size.width, info.size.height)
            if (side > MAX_SIDE) d.setTargetSize((info.size.width * MAX_SIDE / side).coerceAtLeast(1), (info.size.height * MAX_SIDE / side).coerceAtLeast(1))
        }
        fun <T> open(f: (java.io.InputStream) -> T) = context.contentResolver.openInputStream(uri)!!.use(f)
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }.also { o -> open { BitmapFactory.decodeStream(it, null, o) } }
        val sample = BitmapFactory.Options().apply { while (maxOf(size.outWidth, size.outHeight) / inSampleSize.coerceAtLeast(1) > MAX_SIDE) inSampleSize = inSampleSize.coerceAtLeast(1) * 2 }
        return open { BitmapFactory.decodeStream(it, null, sample) }!!
    }

    /** Small enough for a row: a whole screenshot per entry would fill the memory. */
    private fun small(open: () -> java.io.InputStream?): Bitmap? {
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }.also { o -> open()?.use { BitmapFactory.decodeStream(it, null, o) } }
        val o = BitmapFactory.Options().apply { inSampleSize = (maxOf(size.outWidth, size.outHeight) / 512).coerceAtLeast(1) }
        return open()?.use { BitmapFactory.decodeStream(it, null, o) }
    }
    fun preview(path: String) = small { File(path).inputStream() }
    fun preview(context: Context, uri: Uri) = small { context.contentResolver.openInputStream(uri) }

    private const val MAX_SIDE = 3000
}

/** What the clipboard holds: a text or an image. */
data class Now(val text: String?, val image: Uri?)

/** One thing picked for a computer's clipboard: [what] is the core's `clip-send` argument. */
data class ClipPick(val label: String, val what: String) {
    fun send(device: String) = Link.send("clip-send $device $what")
}

/**
 * What can go on a computer's clipboard: what is copied on this phone now, a picture from the
 * gallery, and what was copied before on either side. Android shows an app only the newest copy.
 */
@Composable
fun ClipsScreen(device: Device, onPick: (ClipPick) -> Unit, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var items by remember { mutableStateOf<List<ClipItem>?>(null) }
    var now by remember { mutableStateOf<Now?>(null) }
    val focused = LocalWindowInfo.current.isWindowFocused
    LaunchedEffect(focused) { if (focused) now = Clips.now(context, device.id) }
    LaunchedEffect(Unit) {
        Link.send("clips")
        Link.events.collect { line ->
            if (line == "clips-changed" || line == "link-up") Link.send("clips") else Clips.parse(line)?.let { items = it }
        }
    }
    val image = stringResource(R.string.image)
    fun pickImage(uri: Uri) {
        scope.launch {
            val file = withContext(Dispatchers.IO) { Clips.png(context, uri) }
            if (file != null) onPick(ClipPick(image, file.path))
            else Toast.makeText(context, context.getString(R.string.failure_unreadable), Toast.LENGTH_SHORT).show()
        }
    }
    val gallery = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri -> uri?.let(::pickImage) }
    fun copyHere(c: ClipItem) {
        if (c.text != null) Clips.setText(context, c.text) else c.image?.let { Clips.setImage(context, File(it)) }
        now = Clips.now(context, device.id)
        // Android 13 and later show what was copied themselves.
        if (Build.VERSION.SDK_INT < 33 && c.text != null) Toast.makeText(context, context.getString(R.string.text_copied), Toast.LENGTH_SHORT).show()
    }
    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        TopBar(stringResource(R.string.clipboard), onBack) {
            if (!items.isNullOrEmpty()) Text(stringResource(R.string.clear), color = Accent, fontSize = 15.sp,
                modifier = Modifier.clip(RoundedCornerShape(12.dp)).clickable { Link.send("clip-clear") }.padding(horizontal = 12.dp, vertical = 14.dp))
        }
        Text(stringResource(R.string.clip_pick, device.name), color = Muted, fontSize = 14.sp, modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp))
        // The newest copy has its own row at the top.
        val before = items.orEmpty().filter { it.text == null || it.text != now?.text }
        LazyColumn {
            now?.let { n ->
                item("now") {
                    Heading(R.string.clip_now)
                    ClipRow({ if (n.text != null) onPick(ClipPick(n.text.trim(), JSONObject.quote(n.text))) else n.image?.let(::pickImage) }) {
                        if (n.text != null) ClipText(n.text) else Picture(n.image) { Clips.preview(context, n.image!!) }
                    }
                }
            }
            item("gallery") {
                ClipRow({ gallery.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }, icon = Icons.MEDIA) {
                    Text(stringResource(R.string.clip_picture), color = Fg, fontSize = 16.sp)
                }
            }
            if (before.isNotEmpty()) item("before") { Heading(R.string.clipboard_history) }
            items(before, key = { it.key }) { c ->
                ClipRow({ onPick(ClipPick(c.text?.trim() ?: image, c.key)) }, {
                    IconButton(Icons.COPY, stringResource(R.string.clip_copy_here), { copyHere(c) }, Muted)
                    IconButton(Icons.CLOSE, stringResource(R.string.delete), { Link.send("clip-delete ${c.key}") }, Muted)
                }) {
                    if (c.text != null) ClipText(c.text) else Picture(c.image) { Clips.preview(c.image.orEmpty()) }
                }
            }
        }
    }
}

@Composable
private fun Heading(text: Int) =
    Text(stringResource(text), color = Muted, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(start = 12.dp, top = 20.dp, bottom = 4.dp))

@Composable
private fun ClipText(text: String) = Text(text.trim(), color = Fg, fontSize = 16.sp, maxLines = 3, overflow = TextOverflow.Ellipsis)

@Composable
private fun ClipRow(onClick: () -> Unit, buttons: @Composable () -> Unit = {}, icon: String? = null, content: @Composable () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).clip(RoundedCornerShape(14.dp)).clickable(onClick = onClick).padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        if (icon != null) Box(Modifier.padding(end = 14.dp)) { Glyph(icon) }
        Box(Modifier.weight(1f).padding(vertical = 12.dp)) { content() }
        buttons()
    }
    HorizontalDivider(color = Line, thickness = 1.dp)
}

/** A small copy of an image, read off the main thread; the word Image until then. */
@Composable
private fun Picture(key: Any?, load: () -> Bitmap?) {
    val bitmap by produceState<Bitmap?>(null, key) { value = withContext(Dispatchers.IO) { runCatching(load).getOrNull() } }
    val label = stringResource(R.string.image)
    bitmap?.let { Image(it.asImageBitmap(), label, Modifier.heightIn(max = 120.dp).clip(RoundedCornerShape(10.dp))) }
        ?: Text(label, color = Muted, fontSize = 16.sp)
}
