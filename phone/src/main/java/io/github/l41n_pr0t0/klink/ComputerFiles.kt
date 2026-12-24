package io.github.l41n_pr0t0.klink

import android.text.format.DateUtils
import android.text.format.Formatter
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

data class ComputerFile(val name: String, val dir: Boolean, val size: Long, val at: Long)

/** The computer's answer about [path]: what is in it, or [error], one of FAILURES. [get]: it was asked for as a file. */
data class ComputerFolder(val path: String, val get: Boolean, val items: List<ComputerFile>, val more: Boolean, val error: String?)

/** `files <device> <json>` (ADR-067); null for any other line, and for other computers. */
fun parseComputerFiles(line: String, device: String): ComputerFolder? {
    val body = line.removePrefix("files $device ").takeIf { it != line } ?: return null
    return runCatching {
        val o = JSONObject(body)
        val a = o.getJSONArray("items")
        val items = (0 until a.length()).map(a::getJSONObject)
            .map { ComputerFile(it.getString("name"), it.optBoolean("dir"), it.optLong("size"), it.optLong("at")) }
        ComputerFolder(o.getString("path"), o.optString("want") == "get", items, o.optBoolean("more"), o.optString("error").ifEmpty { null })
    }.getOrNull()
}

/** The home folder of [d]. A tap opens a folder, or copies a file to this phone's Downloads. */
@Composable
fun ComputerFilesScreen(d: Device, onBack: () -> Unit) {
    val context = LocalContext.current
    var path by rememberSaveable { mutableStateOf("") }
    var folder by remember { mutableStateOf<ComputerFolder?>(null) }
    val up = { if (path.isEmpty()) onBack() else path = path.substringBeforeLast('/', "") }
    BackHandler(onBack = up)
    LaunchedEffect(path, d.reachable) {
        folder = null
        launch {
            Link.events.collect { line ->
                val answer = parseComputerFiles(line, d.id) ?: return@collect
                if (answer.get) Toast.makeText(context, failureText(context, answer.error ?: ""), Toast.LENGTH_LONG).show()
                else if (answer.path == path) folder = answer
            }
        }
        // After the collector is there, or a quick answer would be missed.
        launch {
            Link.send("files ${d.id} ${JSONObject.quote(path)}")
            delay(10_000)
            if (folder == null) folder = ComputerFolder(path, false, emptyList(), false, if (d.reachable) "timed-out" else "not-reachable")
        }
    }
    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        TopBar(if (path.isEmpty()) d.name else path.substringAfterLast('/'), up)
        val f = folder
        when {
            f == null -> CircularProgressIndicator(Modifier.align(Alignment.CenterHorizontally).padding(top = 48.dp), color = Accent)
            f.error != null -> Note(failureText(context, f.error))
            f.items.isEmpty() -> Note(stringResource(R.string.folder_empty))
            else -> LazyColumn(Modifier.weight(1f)) {
                items(f.items, key = { it.name }) { i ->
                    val at = if (path.isEmpty()) i.name else "$path/${i.name}"
                    FileRow(i) {
                        if (i.dir) path = at
                        else {
                            Link.send("file-get ${d.id} ${JSONObject.quote(at)}")
                            Toast.makeText(context, context.getString(R.string.copying_file, i.name), Toast.LENGTH_SHORT).show()
                        }
                    }
                }
                if (f.more) item { Note(stringResource(R.string.folder_more, f.items.size)) }
            }
        }
    }
}

@Composable
private fun Note(text: String) = Text(text, color = Muted, fontSize = 14.sp, modifier = Modifier.padding(horizontal = 12.dp, vertical = 16.dp))

@Composable
private fun FileRow(i: ComputerFile, onClick: () -> Unit) {
    val context = LocalContext.current
    val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(i.name.substringAfterLast('.', "").lowercase()).orEmpty()
    Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).clickable(onClick = onClick).padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Glyph(if (i.dir) Icons.FOLDER else if (type.startsWith("image/") || type.startsWith("video/")) Icons.MEDIA else Icons.FILE, if (i.dir) Accent else Fg)
        Spacer(Modifier.size(14.dp))
        Column(Modifier.weight(1f)) {
            Text(i.name, color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            if (!i.dir) Text(
                Formatter.formatShortFileSize(context, i.size) + " · " + DateUtils.formatDateTime(context, i.at * 1000, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH),
                color = Muted, fontSize = 13.sp,
            )
        }
        if (i.dir) Glyph(Icons.CHEVRON, Muted, 18.dp)
    }
    HorizontalDivider(color = Line, thickness = 1.dp)
}
