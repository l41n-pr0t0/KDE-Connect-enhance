package io.github.l41n_pr0t0.klink

import androidx.compose.ui.res.stringResource
import android.app.Activity
import android.content.Context
import android.content.pm.ActivityInfo
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import android.view.WindowManager
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt

/**
 * The game controller (ADR-041): landscape, full screen, multi-touch. Sticks, triggers, D-pad,
 * ABXY (Xbox or Nintendo layout), shoulders, L3/R3, and a layout panel behind the gear.
 * Only changed fields go to the computer; sticks and triggers at most every 16 ms.
 */
@Composable
fun GamepadScreen(id: String, onExit: () -> Unit) {
    val context = LocalContext.current
    val view = LocalView.current
    val prefs = remember { context.getSharedPreferences("gamepad-$id", Context.MODE_PRIVATE) }
    var swapAb by remember { mutableStateOf(prefs.getBoolean("swap_ab", false)) }
    var swapXy by remember { mutableStateOf(prefs.getBoolean("swap_xy", false)) }
    var showDpad by remember { mutableStateOf(prefs.getBoolean("show_dpad", true)) }
    var showRight by remember { mutableStateOf(prefs.getBoolean("show_rstick", true)) }
    var haptics by remember { mutableStateOf(prefs.getBoolean("haptics", true)) }
    var scale by remember { mutableFloatStateOf(prefs.getFloat("scale", 1f)) }
    var settings by remember { mutableStateOf(false) }
    fun save() = prefs.edit().putBoolean("swap_ab", swapAb).putBoolean("swap_xy", swapXy).putBoolean("show_dpad", showDpad)
        .putBoolean("show_rstick", showRight).putBoolean("haptics", haptics).putFloat("scale", scale).apply()

    val values = remember { mutableStateMapOf<String, Float>() }
    val lastSent = remember { HashMap<String, Float>() }
    val pending = remember { HashMap<String, Float>() }
    var lastAnalog by remember { mutableStateOf(0L) }
    fun flush() {
        val changed = pending.filter { lastSent[it.key] != it.value }
        pending.clear()
        lastSent.putAll(changed)
        gamepadLine(id, changed)?.let(Link::send)
    }
    fun set(vararg fields: Pair<String, Float>, analog: Boolean = false) {
        for ((k, v) in fields) { values[k] = v; pending[k] = v }
        val now = SystemClock.uptimeMillis()
        val atRest = fields.all { it.second == 0f || it.second == 1f }
        if (!analog || atRest || now - lastAnalog >= 16) { lastAnalog = now; flush() }
    }
    fun button(name: String, down: Boolean) {
        val v = if (down) 1f else 0f
        if ((values[name] ?: 0f) == v) return
        if (down && haptics) view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
        set(name to v)
    }

    DisposableEffect(Unit) {
        val activity = context as Activity
        val before = activity.requestedOrientation
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        WindowCompat.getInsetsController(activity.window, view).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose {
            Link.send("gamepad $id close")
            activity.requestedOrientation = before
            activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            WindowCompat.getInsetsController(activity.window, view).show(WindowInsetsCompat.Type.systemBars())
        }
    }

    val s = scale.coerceIn(0.8f, 1.25f)
    fun v(k: String) = values[k] ?: 0f
    fun on(k: String) = v(k) > 0.5f
    Box(Modifier.fillMaxSize().background(Bg).safeDrawingPadding().padding(horizontal = 14.dp, vertical = 10.dp)) {
        Column(Modifier.fillMaxSize()) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Trigger("LT", v("lt"), (86 * s).dp, (42 * s).dp) { set("lt" to it, analog = true) }
                    HoldButton("LB", on("lb"), (74 * s).dp, (42 * s).dp, RoundedCornerShape(14.dp)) { button("lb", it) }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(Icons.GEAR, stringResource(R.string.controller_layout), { settings = !settings }, if (settings) Accent else Fg)
                    Text(stringResource(R.string.exit), color = Fg, fontSize = 11.sp, fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.clip(RoundedCornerShape(12.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(12.dp))
                            .clickable(onClick = onExit).padding(horizontal = 12.dp, vertical = 6.dp))
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    HoldButton("RB", on("rb"), (74 * s).dp, (42 * s).dp, RoundedCornerShape(14.dp)) { button("rb", it) }
                    Trigger("RT", v("rt"), (86 * s).dp, (42 * s).dp) { set("rt" to it, analog = true) }
                }
            }
            Spacer(Modifier.height(6.dp))
            Row(Modifier.fillMaxWidth().weight(1f), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.fillMaxHeight(), verticalArrangement = Arrangement.SpaceEvenly, horizontalAlignment = Alignment.CenterHorizontally) {
                    AnalogStick((138 * s).dp, v("lx"), v("ly")) { x, y -> set("lx" to x, "ly" to y, analog = true) }
                    if (showDpad) Dpad((118 * s).dp, v("dx").roundToInt(), v("dy").roundToInt()) { dx, dy ->
                        if (dx.toFloat() != v("dx") || dy.toFloat() != v("dy")) {
                            if ((dx != 0 || dy != 0) && haptics) view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                            set("dx" to dx.toFloat(), "dy" to dy.toFloat())
                        }
                    }
                }
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        HoldButton("SELECT", on("select"), 68.dp, 34.dp, RoundedCornerShape(17.dp), 9) { button("select", it) }
                        HoldButton("HOME", on("guide"), 56.dp, 34.dp, RoundedCornerShape(17.dp), 9) { button("guide", it) }
                        HoldButton("START", on("start"), 68.dp, 34.dp, RoundedCornerShape(17.dp), 9) { button("start", it) }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        HoldButton("L3", on("ls"), 46.dp, 30.dp, RoundedCornerShape(12.dp), 10) { button("ls", it) }
                        HoldButton("R3", on("rs"), 46.dp, 30.dp, RoundedCornerShape(12.dp), 10) { button("rs", it) }
                    }
                }
                Column(Modifier.fillMaxHeight(), verticalArrangement = Arrangement.SpaceEvenly, horizontalAlignment = Alignment.CenterHorizontally) {
                    val top = if (swapXy) "x" else "y"; val left = if (swapXy) "y" else "x"
                    val right = if (swapAb) "a" else "b"; val bottom = if (swapAb) "b" else "a"
                    val size = (54 * s).dp
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        FaceButton(top, on(top), size) { button(top, it) }
                        Row(horizontalArrangement = Arrangement.spacedBy(size * 0.85f)) {
                            FaceButton(left, on(left), size) { button(left, it) }
                            FaceButton(right, on(right), size) { button(right, it) }
                        }
                        FaceButton(bottom, on(bottom), size) { button(bottom, it) }
                    }
                    if (showRight) AnalogStick((126 * s).dp, v("rx"), v("ry")) { x, y -> set("rx" to x, "ry" to y, analog = true) }
                }
            }
        }

        AnimatedVisibility(settings, enter = fadeIn(), exit = fadeOut(), modifier = Modifier.align(Alignment.Center)) {
            Column(
                Modifier.width(340.dp).clip(RoundedCornerShape(22.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(22.dp)).padding(18.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(stringResource(R.string.controller_layout_heading), color = Muted, fontFamily = FontFamily.Monospace, fontSize = 11.sp, letterSpacing = spacing(1.sp))
                ToggleRow(stringResource(R.string.swap_ab), swapAb) { swapAb = it; save() }
                ToggleRow(stringResource(R.string.swap_xy), swapXy) { swapXy = it; save() }
                ToggleRow(stringResource(R.string.dpad), showDpad) { showDpad = it; save() }
                ToggleRow(stringResource(R.string.right_stick), showRight) { showRight = it; save() }
                ToggleRow(stringResource(R.string.vibrate_on_press), haptics) { haptics = it; save() }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(R.string.size), color = Fg, fontSize = 13.sp, modifier = Modifier.weight(1f))
                    for ((value, label) in listOf(0.85f to "S", 1f to "M", 1.15f to "L")) {
                        val sel = abs(scale - value) < 0.05f
                        Text(label, color = if (sel) Bg else Fg, fontWeight = FontWeight.Bold, fontSize = 12.sp,
                            modifier = Modifier.clip(RoundedCornerShape(10.dp)).background(if (sel) Fg else Bg).border(1.dp, Line, RoundedCornerShape(10.dp))
                                .clickable { scale = value; save() }.padding(horizontal = 14.dp, vertical = 6.dp))
                    }
                }
                Primary(stringResource(R.string.done), height = 44.dp) { settings = false }
            }
        }
    }
}

@Composable
private fun ToggleRow(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(label, color = Fg, fontSize = 13.sp, modifier = Modifier.weight(1f))
        Toggle(checked, onChange)
    }
}

/** Reports down while any finger is on it; each control follows its own fingers, so several work at once. */
private fun Modifier.held(key: Any, onChange: (Boolean) -> Unit) = pointerInput(key) {
    awaitPointerEventScope { while (true) onChange(awaitPointerEvent().changes.any { it.pressed }) }
}

@Composable
private fun HoldButton(label: String, pressed: Boolean, width: Dp, height: Dp, shape: RoundedCornerShape, fontSize: Int = 13, onChange: (Boolean) -> Unit) {
    Box(
        Modifier.size(width, height).clip(shape).background(if (pressed) Accent.copy(alpha = 0.28f) else Surface)
            .border(1.dp, if (pressed) Accent else Line, shape).held(label, onChange),
        contentAlignment = Alignment.Center,
    ) { Text(label, color = Fg, fontSize = fontSize.sp, fontWeight = FontWeight.Bold) }
}

@Composable
private fun FaceButton(key: String, pressed: Boolean, size: Dp, onChange: (Boolean) -> Unit) {
    Box(
        Modifier.size(size).clip(CircleShape).background(if (pressed) Accent.copy(alpha = 0.35f) else Surface)
            .border(1.5.dp, if (pressed) Accent else Line, CircleShape).held(key, onChange),
        contentAlignment = Alignment.Center,
    ) { Text(key.uppercase(), color = Fg, fontSize = 18.sp, fontWeight = FontWeight.Bold) }
}

/** An analog trigger: deeper on the pad pulls harder. */
@Composable
private fun Trigger(label: String, value: Float, width: Dp, height: Dp, onValue: (Float) -> Unit) {
    val active = value > 0.05f
    Box(
        Modifier.size(width, height).clip(RoundedCornerShape(14.dp))
            .background(if (active) Accent.copy(alpha = 0.14f + 0.35f * value) else Surface)
            .border(1.dp, if (active) Accent else Line, RoundedCornerShape(14.dp))
            .pointerInput(label) {
                awaitPointerEventScope {
                    while (true) {
                        val p = awaitPointerEvent().changes.firstOrNull { it.pressed }
                        if (p == null) onValue(0f)
                        else { onValue((p.position.y / size.height.coerceAtLeast(1)).coerceIn(0.35f, 1f)); p.consume() }
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) { Text(if (active) "$label ${(value * 100).roundToInt()}%" else label, color = Fg, fontSize = 11.sp, fontWeight = FontWeight.Bold) }
}

/** A thumb stick: -1..1 on each axis, a small dead zone in the middle, back to 0 on release. */
@Composable
private fun AnalogStick(size: Dp, x: Float, y: Float, onMove: (Float, Float) -> Unit) {
    val active = x != 0f || y != 0f
    val accent = Accent; val surface = Surface; val line = Line; val muted = Muted
    Canvas(
        Modifier.size(size).pointerInput(Unit) {
            awaitPointerEventScope {
                var tracked: Long? = null
                while (true) {
                    val ev = awaitPointerEvent()
                    val cx = this.size.width / 2f; val cy = this.size.height / 2f
                    val maxR = (minOf(cx, cy) * 0.72f).coerceAtLeast(1f)
                    val c = if (tracked != null) ev.changes.firstOrNull { it.id.value == tracked } else ev.changes.firstOrNull { it.pressed }
                    if (c == null || !c.pressed) { tracked = null; onMove(0f, 0f); continue }
                    tracked = c.id.value
                    val dx = c.position.x - cx; val dy = c.position.y - cy
                    val d = hypot(dx, dy)
                    val k = if (d > maxR) maxR / d else 1f
                    var nx = dx * k / maxR; var ny = dy * k / maxR
                    if (hypot(nx, ny) < 0.08f) { nx = 0f; ny = 0f }
                    onMove(nx, ny)
                    c.consume()
                }
            }
        },
    ) {
        val r = this.size.minDimension / 2f
        val center = Offset(this.size.width / 2f, this.size.height / 2f)
        drawCircle(surface, r - 2f, center)
        drawCircle(if (active) accent else line, r - 2f, center, style = Stroke(if (active) 3f else 2f))
        val knob = Offset(center.x + x * r * 0.56f, center.y + y * r * 0.56f)
        drawCircle(if (active) accent.copy(alpha = 0.25f) else line.copy(alpha = 0.5f), r * 0.42f, knob)
        drawCircle(if (active) accent else muted, r * 0.42f, knob, style = Stroke(2.5f))
    }
}

@Composable
private fun Dpad(size: Dp, dx: Int, dy: Int, onChange: (Int, Int) -> Unit) {
    val accent = Accent; val surface = Surface; val line = Line
    Canvas(
        Modifier.size(size).pointerInput(Unit) {
            awaitPointerEventScope {
                while (true) {
                    val p = awaitPointerEvent().changes.firstOrNull { it.pressed }
                    if (p == null) { onChange(0, 0); continue }
                    val rx = (p.position.x - this.size.width / 2f) / (this.size.width / 2f).coerceAtLeast(1f)
                    val ry = (p.position.y - this.size.height / 2f) / (this.size.height / 2f).coerceAtLeast(1f)
                    onChange(if (rx < -0.28f) -1 else if (rx > 0.28f) 1 else 0, if (ry < -0.28f) -1 else if (ry > 0.28f) 1 else 0)
                    p.consume()
                }
            }
        },
    ) {
        val w = this.size.width; val h = this.size.height
        val arm = w * 0.34f; val off = (w - arm) / 2f
        drawRect(surface, Offset(off, 0f), Size(arm, h))
        drawRect(surface, Offset(0f, off), Size(w, arm))
        val lit = accent.copy(alpha = 0.45f)
        if (dy < 0) drawRect(lit, Offset(off, 0f), Size(arm, h * 0.35f))
        if (dy > 0) drawRect(lit, Offset(off, h * 0.65f), Size(arm, h * 0.35f))
        if (dx < 0) drawRect(lit, Offset(0f, off), Size(w * 0.35f, arm))
        if (dx > 0) drawRect(lit, Offset(w * 0.65f, off), Size(w * 0.35f, arm))
        drawRect(line, Offset(off, 0f), Size(arm, h), style = Stroke(2f))
        drawRect(line, Offset(0f, off), Size(w, arm), style = Stroke(2f))
    }
}
