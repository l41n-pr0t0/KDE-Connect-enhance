package io.github.l41n_pr0t0.klink

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.Settings
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray
import org.json.JSONObject

/** A folder kept the same here and on [devices]; [error] is one of FAILURES. */
data class SyncFolder(val id: String, val name: String, val path: String, val devices: Set<String>, val files: Int, val pending: Int, val error: String?, val mode: String = "both")

object Sync {
    private val state = MutableStateFlow<List<SyncFolder>>(emptyList())
    val folders: StateFlow<List<SyncFolder>> = state

    /** `sync-folders [...]`: sent on every change. */
    fun onLine(line: String) {
        if (line == "link-up") Link.send("sync-folders")
        parse(line)?.let { state.value = it }
    }

    fun parse(line: String): List<SyncFolder>? {
        if (!line.startsWith("sync-folders [")) return null
        val a = runCatching { JSONArray(line.substringAfter(' ')) }.getOrNull() ?: return null
        return (0 until a.length()).map(a::getJSONObject).map { o ->
            val d = o.getJSONArray("devices")
            SyncFolder(o.getString("id"), o.getString("name"), o.getString("path"), (0 until d.length()).map(d::getString).toSet(),
                o.getInt("files"), o.getInt("pending"), if (o.isNull("error")) null else o.getString("error"), o.optString("mode", "both"))
        }
    }

    /** The core reads and writes synced folders itself, which takes All files access (Android 11 and later). */
    val possible = Build.VERSION.SDK_INT >= 30
    fun allowed() = possible && Environment.isExternalStorageManager()
}

/** The path behind a folder of the system picker, `primary:DCIM/Camera` or `1A2B-3C4D:Music`. */
fun pathOf(documentId: String, primary: String): String? {
    val volume = documentId.substringBefore(':', "")
    val folder = documentId.substringAfter(':', "").trim('/')
    val root = when {
        volume == "primary" -> primary
        Regex("[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}").matches(volume) -> "/storage/$volume"
        else -> return null
    }
    return if (folder.isEmpty()) null else "$root/$folder"
}

private fun pathOf(tree: Uri): String? =
    if (tree.authority != "com.android.externalstorage.documents") null
    else pathOf(DocumentsContract.getTreeDocumentId(tree), Environment.getExternalStorageDirectory().path)

/** The folders kept the same on this phone and [d]. */
@Composable
fun SyncScreen(d: Device, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    val folders by Sync.folders.collectAsState()
    var menu by remember { mutableStateOf<String?>(null) }
    var moving by rememberSaveable { mutableStateOf<String?>(null) }
    var stopping by remember { mutableStateOf<SyncFolder?>(null) }
    fun refused() = Toast.makeText(context, context.getString(R.string.sync_pick_other), Toast.LENGTH_LONG).show()
    LaunchedEffect(Unit) {
        Link.send("sync-now")
        Link.events.collect { if (it.startsWith("error sync-add") || it.startsWith("error sync-place")) refused() }
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        val folder = moving
        moving = null
        if (tree != null) pathOf(tree)?.let {
            Link.send((if (folder == null) "sync-add ${d.id} " else "sync-place $folder ") + JSONObject.quote(it))
        } ?: refused()
    }
    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        TopBar(stringResource(R.string.folder_sync), onBack)
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            for (f in folders.filter { d.id in it.devices }) {
                Row(Modifier.fillMaxWidth().heightIn(min = 68.dp).clickable { menu = f.id }.padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Glyph(Icons.FOLDER)
                    Spacer(Modifier.size(14.dp))
                    Column(Modifier.weight(1f)) {
                        Text(f.name, color = Fg, fontSize = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(
                            when {
                                f.error != null -> failureText(context, f.error)
                                f.pending > 0 -> stringResource(R.string.syncing) + " · ${f.files}/${f.files + f.pending}"
                                f.mode != "both" -> stringResource(MODES.getValue(f.mode)) + " · " + pluralStringResource(R.plurals.file_count, f.files, f.files)
                                else -> pluralStringResource(R.plurals.file_count, f.files, f.files)
                            },
                            color = if (f.error != null) Accent else Muted, fontSize = 13.sp,
                        )
                    }
                    Box {
                        DropdownMenu(menu == f.id, { menu = null }, containerColor = Raised) {
                            for ((mode, name) in MODES) DropdownMenuItem(
                                { Text(stringResource(name), color = if (mode == f.mode) Accent else Fg) },
                                { menu = null; Link.send("sync-mode ${f.id} $mode") },
                            )
                            HorizontalDivider(color = Line, thickness = 1.dp)
                            DropdownMenuItem({ Text(stringResource(R.string.change_folder), color = Fg) }, {
                                menu = null
                                if (Sync.allowed()) { moving = f.id; pick.launch(null) } else askAccess(context)
                            })
                        }
                    }
                    IconButton(Icons.CLOSE, stringResource(R.string.stop_syncing, f.name), { stopping = f }, Muted)
                }
                HorizontalDivider(color = Line, thickness = 1.dp)
            }
        }
        Primary(stringResource(R.string.add_folder), Modifier.fillMaxWidth().padding(vertical = 16.dp), icon = Icons.PLUS) {
            if (Sync.allowed()) { moving = null; pick.launch(null) } else askAccess(context)
        }
    }
    stopping?.let { f ->
        AlertDialog(
            onDismissRequest = { stopping = null },
            containerColor = Raised,
            title = { Text(stringResource(R.string.stop_syncing, f.name), color = Fg) },
            text = { Text(stringResource(R.string.files_stay), color = Muted) },
            confirmButton = { TextButton({ Link.send("sync-remove ${f.id}"); stopping = null }) { Text(stringResource(R.string.stop), color = Accent) } },
            dismissButton = { TextButton({ stopping = null }) { Text(stringResource(R.string.cancel), color = Fg) } },
        )
    }
}

/** What this phone does with a folder: both ways, only sending, or a backup that deletes nothing. */
private val MODES = linkedMapOf("both" to R.string.sync_both, "send" to R.string.sync_send, "backup" to R.string.sync_backup)

private fun askAccess(context: Context) =
    context.startActivity(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:${context.packageName}")))
