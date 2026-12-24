package io.github.l41n_pr0t0.klink

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.edit
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject

/** A group of devices on home, named by the user. A device can be in several. */
data class Group(val id: String, val name: String, val devices: Set<String> = emptySet())

/** The groups, kept on this phone (ADR-058). */
object Groups {
    var list by mutableStateOf(emptyList<Group>())
        private set
    private var loaded = false

    private fun prefs(context: Context) = context.getSharedPreferences("groups", Context.MODE_PRIVATE)

    fun load(context: Context) {
        if (loaded) return
        loaded = true
        list = parse(prefs(context).getString("groups", null) ?: "[]")
    }

    fun save(context: Context, groups: List<Group>) {
        list = groups
        prefs(context).edit { putString("groups", write(groups)) }
    }

    fun add(context: Context, name: String, device: String? = null) =
        save(context, list + Group(UUID.randomUUID().toString(), name, setOfNotNull(device)))

    fun rename(context: Context, id: String, name: String) = save(context, list.map { if (it.id == id) it.copy(name = name) else it })

    /** Puts [device] in the group, or takes it out. */
    fun put(context: Context, id: String, device: String, inside: Boolean) =
        save(context, list.map { if (it.id != id) it else it.copy(devices = if (inside) it.devices + device else it.devices - device) })

    internal fun write(groups: List<Group>): String = JSONArray(groups.map {
        JSONObject().put("id", it.id).put("name", it.name).put("devices", JSONArray(it.devices))
    }).toString()

    internal fun parse(json: String): List<Group> = JSONArray(json).let { a ->
        (0 until a.length()).map { i ->
            val g = a.getJSONObject(i)
            val devices = g.getJSONArray("devices")
            Group(g.getString("id"), g.getString("name"), (0 until devices.length()).map(devices::getString).toSet())
        }
    }
}

// ---- dragging a device onto a group -------------------------------------------------------------

/** Where a device can be dropped, besides the groups' ids. */
internal const val NEW_GROUP = "new"
internal const val OUT_OF_GROUP = "out"

/** The device held on home, and the places to drop it. Positions are in the window. */
internal class DeviceDrag {
    var device by mutableStateOf<Device?>(null)
    var at by mutableStateOf(Offset.Zero)
    val targets = mutableStateMapOf<String, Rect>()

    /** The place under the finger. */
    val over: String? get() = if (device == null) null else targets.entries.firstOrNull { it.value.contains(at) }?.key
}

/** Hold, then drag: [onDrop] gets the place it was let go over. */
internal fun Modifier.draggedDevice(d: Device, drag: DeviceDrag, onDrop: (Device, String) -> Unit) = composed {
    val haptic = LocalHapticFeedback.current
    val drop by rememberUpdatedState(onDrop)
    val device by rememberUpdatedState(d)
    val place = remember { arrayOfNulls<LayoutCoordinates>(1) }
    DisposableEffect(d.id) { onDispose { if (drag.device?.id == d.id) drag.device = null } }
    onGloballyPositioned { place[0] = it }.pointerInput(d.id) {
        detectDragGesturesAfterLongPress(
            onDragStart = {
                drag.at = place[0]?.localToRoot(it) ?: it
                drag.device = device
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
            },
            onDragEnd = {
                val target = drag.over
                drag.device = null
                target?.let { drop(device, it) }
            },
            onDragCancel = { drag.device = null },
        ) { change, _ ->
            change.consume()
            drag.at = place[0]?.localToRoot(change.position) ?: change.position
        }
    }.alpha(if (drag.device?.id == d.id) 0.4f else 1f)
}

/** A place to drop a device on. */
private fun Modifier.dropTarget(key: String, drag: DeviceDrag) = composed {
    val gap = with(LocalDensity.current) { 4.dp.toPx() }
    DisposableEffect(key) { onDispose { drag.targets.remove(key) } }
    onGloballyPositioned {
        // Empty when scrolled out of sight.
        val bounds = it.boundsInRoot()
        if (bounds.isEmpty) drag.targets.remove(key) else drag.targets[key] = bounds.inflate(gap)
    }
}

/** The held device under the finger and, in a group, the place that takes it out. */
@Composable
internal fun BoxScope.Dragged(drag: DeviceDrag, inGroup: Boolean) {
    val d = drag.device ?: return
    if (inGroup) {
        val on = drag.over == OUT_OF_GROUP
        Row(
            Modifier.align(Alignment.BottomCenter).padding(24.dp).dropTarget(OUT_OF_GROUP, drag).height(56.dp).clip(RoundedCornerShape(28.dp))
                .background(if (on) Accent else Raised).border(1.dp, if (on) Accent else Line, RoundedCornerShape(28.dp)).padding(horizontal = 24.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Glyph(Icons.CLOSE, if (on) Bg else Fg, 20.dp)
            Text(stringResource(R.string.remove_from_group), color = if (on) Bg else Fg, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        }
    }
    var origin by remember { mutableStateOf(Offset.Zero) }
    Row(
        Modifier.align(AbsoluteAlignment.TopLeft).onGloballyPositioned { origin = it.parentLayoutCoordinates?.positionInRoot() ?: Offset.Zero }
            // Above the finger, so that the group under it stays in view.
            .graphicsLayer { translationX = drag.at.x - origin.x - size.width / 2; translationY = drag.at.y - origin.y - size.height - 20.dp.toPx() }
            .widthIn(max = 240.dp).clip(RoundedCornerShape(18.dp)).background(Raised).border(1.dp, Accent, RoundedCornerShape(18.dp))
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Glyph(DeviceLook.icon(d.id), DeviceLook.color(d.id), 20.dp)
        Text(d.name, color = Fg, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

// ---- the groups on home -------------------------------------------------------------------------

/** All, the groups and New group. A tap shows only that group's devices; [selected] null is All. */
@Composable
internal fun GroupChips(paired: List<Device>, selected: String?, drag: DeviceDrag, onSelect: (String?) -> Unit, onNew: () -> Unit) {
    val groups = Groups.list
    FlowRow(
        Modifier.fillMaxWidth().heightIn(max = 148.dp).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (groups.isNotEmpty()) Chip(stringResource(R.string.all), on = selected == null, onClick = { onSelect(null) })
        for (g in groups) key(g.id) {
            Chip(g.name, Modifier.dropTarget(g.id, drag), count = paired.count { it.id in g.devices }, on = selected == g.id, over = drag.over == g.id) { onSelect(g.id) }
        }
        Chip(stringResource(R.string.new_group), Modifier.dropTarget(NEW_GROUP, drag), plus = true, over = drag.over == NEW_GROUP, onClick = onNew)
    }
}

@Composable
private fun Chip(label: String, modifier: Modifier = Modifier, count: Int? = null, on: Boolean = false, over: Boolean = false, plus: Boolean = false, onClick: () -> Unit) {
    val shape = RoundedCornerShape(20.dp)
    val ink = when { over || on -> Bg; plus -> Muted; else -> Fg }
    Row(
        modifier.height(40.dp).clip(shape).background(when { over -> Accent; on -> Fg; else -> Surface }).border(1.dp, if (over) Accent else Line, shape)
            .semantics { if (!plus) selected = on }.clickable(onClick = onClick).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (plus) Glyph(Icons.PLUS, ink, 16.dp)
        Text(label, color = ink, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 200.dp))
        count?.let { Text("$it", color = if (over || on) Bg else Muted, fontSize = 13.sp) }
    }
}

/** The open group's name, with Rename and Delete under ⋮. */
@Composable
internal fun GroupTitle(g: Group, onDelete: () -> Unit) {
    val context = LocalContext.current
    var menu by remember { mutableStateOf(false) }
    var rename by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(g.name, color = Fg, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        Box {
            IconButton(Icons.MORE, stringResource(R.string.more), { menu = true })
            DropdownMenu(menu, { menu = false }, containerColor = Raised) {
                DropdownMenuItem({ Text(stringResource(R.string.rename), color = Fg) }, { menu = false; rename = true })
                DropdownMenuItem({ Text(stringResource(R.string.delete), color = Fg) }, { menu = false; onDelete() })
            }
        }
    }
    if (rename) GroupName(stringResource(R.string.rename), g.name, { rename = false }) { Groups.rename(context, g.id, it) }
}

/** Asks for a group's name. */
@Composable
internal fun GroupName(title: String, name: String = "", onClose: () -> Unit, onSave: (String) -> Unit) {
    var text by remember { mutableStateOf(name) }
    val focus = remember { FocusRequester() }
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Raised,
        title = { Text(title, color = Fg) },
        text = {
            Column(Modifier.focusRequester(focus)) { Field(text, { text = it.replace('\n', ' ').take(40) }, stringResource(R.string.name)) }
            // In here, as the dialog's content comes after the screen's.
            LaunchedEffect(Unit) { focus.requestFocus() }
        },
        dismissButton = { TextButton(onClose) { Text(stringResource(R.string.cancel), color = Fg) } },
        confirmButton = {
            TextButton({ onSave(text.trim()); onClose() }, enabled = text.isNotBlank()) {
                Text(stringResource(R.string.save), color = if (text.isBlank()) Muted else Accent)
            }
        },
    )
}

/** The groups [d] is in, to tick: the way without dragging. */
@Composable
internal fun DeviceGroups(d: Device, onClose: () -> Unit) {
    val context = LocalContext.current
    var new by remember { mutableStateOf(false) }
    if (new) return GroupName(stringResource(R.string.new_group), onClose = { new = false }) { Groups.add(context, it, d.id) }
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Raised,
        title = { Text(stringResource(R.string.groups), color = Fg) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                for (g in Groups.list) {
                    val on = d.id in g.devices
                    Row(
                        Modifier.fillMaxWidth().height(52.dp).clip(RoundedCornerShape(12.dp)).semantics { selected = on }
                            .clickable { Groups.put(context, g.id, d.id, !on) }.padding(horizontal = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(g.name, color = Fg, fontSize = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                        if (on) Glyph(Icons.CHECK, Accent, 20.dp)
                    }
                }
                Row(
                    Modifier.fillMaxWidth().height(52.dp).clip(RoundedCornerShape(12.dp)).clickable { new = true }.padding(horizontal = 8.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Glyph(Icons.PLUS, Accent, 18.dp)
                    Text(stringResource(R.string.new_group), color = Accent, fontSize = 16.sp)
                }
            }
        },
        confirmButton = { TextButton(onClose) { Text(stringResource(R.string.done), color = Accent) } },
    )
}
