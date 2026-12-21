package io.github.l41n_pr0t0.klink

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt

/** The full screens of [Control], one per mode. */
class ControlActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val id = intent.getStringExtra("device") ?: return finish()
        val mode = intent.getStringExtra("mode") ?: "touchpad"
        setContent {
            Box(Modifier.fillMaxSize().background(Black).safeDrawingPadding()) {
                when (mode) {
                    "type" -> TypeScreen(id)
                    "present" -> PresentScreen(id)
                    "draw" -> DrawScreen(id)
                    "gamepad" -> GamepadScreen(id)
                    "tv" -> TvScreen(id)
                    "commands" -> CommandsScreen(id, this@ControlActivity)
                    else -> TouchpadScreen(id)
                }
            }
        }
    }
}

// ---- touchpad and keyboard ---------------------------------------------------------------------

private const val SPEED = 1.6f

@Composable
private fun TouchpadScreen(id: String) {
    Column(Modifier.fillMaxSize()) {
        Box(
            Modifier.weight(1f).fillMaxWidth().padding(12.dp).clip(RoundedCornerShape(24.dp))
                .border(1.dp, Line, RoundedCornerShape(24.dp)).pointerInput(id) { touchpad(id) },
        )
        LiveKeyboard(id)
        KeyRow(id, listOf("esc" to "Esc", "tab" to "Tab", "left" to "←", "up" to "↑", "down" to "↓", "right" to "→", "backspace" to "⌫", "enter" to "⏎"))
    }
}

/** One finger moves, taps click; two fingers scroll, a two-finger tap right-clicks; a long press drags. */
private suspend fun androidx.compose.ui.input.pointer.PointerInputScope.touchpad(id: String) = awaitEachGesture {
    val down = awaitFirstDown()
    val start = System.currentTimeMillis()
    var fingers = 1
    var moved = 0f
    var holding = false
    while (true) {
        val event = awaitPointerEvent()
        val pressed = event.changes.filter { it.pressed }
        if (pressed.isEmpty()) break
        fingers = maxOf(fingers, pressed.size)
        val delta = pressed.fold(Offset.Zero) { acc, c -> acc + (c.position - c.previousPosition) } / pressed.size.toFloat()
        moved += delta.getDistance()
        if (!holding && fingers == 1 && moved < 12f && System.currentTimeMillis() - start > 500) {
            holding = true
            Link.send("mouse $id hold")
        }
        if (delta != Offset.Zero) {
            if (pressed.size >= 2) Link.send(mouseScroll(id, -delta.x / 8f, -delta.y / 8f))
            else Link.send(mouseMove(id, delta.x * SPEED, delta.y * SPEED))
        }
        event.changes.forEach { it.consume() }
    }
    when {
        holding -> Link.send("mouse $id release")
        moved < 12f && System.currentTimeMillis() - start < 300 -> Link.send(if (fingers >= 2) "mouse $id right-click" else "mouse $id click")
    }
    down.consume()
}

/** Typing goes to the computer as it happens; the field only keeps the current word. */
@Composable
private fun LiveKeyboard(id: String) {
    var text by remember { mutableStateOf("") }
    BasicTextField(
        value = text,
        onValueChange = { new ->
            when {
                new.startsWith(text) -> typeLines(id, new.substring(text.length)).forEach(Link::send)
                text.startsWith(new) -> repeat(text.length - new.length) { Link.send("key $id backspace") }
                else -> { repeat(text.length) { Link.send("key $id backspace") }; typeLines(id, new).forEach(Link::send) }
            }
            text = if (new.endsWith(' ') || new.endsWith('\n') || new.length > 40) "" else new
        },
        textStyle = TextStyle(color = White, fontSize = 18.sp),
        cursorBrush = SolidColor(Pink),
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp).height(52.dp)
            .border(1.dp, Line, RoundedCornerShape(16.dp)).padding(14.dp),
    )
}

@Composable
private fun KeyRow(id: String, keys: List<Pair<String, String>>) {
    Row(Modifier.fillMaxWidth().padding(12.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        for ((key, label) in keys) Pad(label, Modifier.weight(1f).height(48.dp)) { Link.send("key $id $key") }
    }
}

/** A plain button for these screens. */
@Composable
private fun Pad(label: String, modifier: Modifier, fontSize: Int = 16, onClick: () -> Unit) {
    Box(
        modifier.clip(RoundedCornerShape(14.dp)).border(1.dp, Line, RoundedCornerShape(14.dp))
            .pointerInput(onClick) { awaitEachGesture { awaitFirstDown(); waitForUp(); onClick() } },
        contentAlignment = Alignment.Center,
    ) { Text(label, color = White, fontSize = fontSize.sp, fontWeight = FontWeight.Medium) }
}

private suspend fun androidx.compose.ui.input.pointer.AwaitPointerEventScope.waitForUp() {
    while (awaitPointerEvent().changes.any { it.pressed }) Unit
}

// ---- type and send ---------------------------------------------------------------------------

@Composable
private fun TypeScreen(id: String) {
    var text by remember { mutableStateOf("") }
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        BasicTextField(
            value = text,
            onValueChange = { text = it },
            textStyle = TextStyle(color = White, fontSize = 18.sp),
            cursorBrush = SolidColor(Pink),
            modifier = Modifier.weight(1f).fillMaxWidth().border(1.dp, Line, RoundedCornerShape(20.dp)).padding(16.dp),
        )
        Pad("Send", Modifier.fillMaxWidth().height(56.dp)) {
            typeLines(id, text).forEach(Link::send)
            text = ""
        }
    }
}

// ---- presentation ----------------------------------------------------------------------------

@Composable
private fun PresentScreen(id: String) {
    val context = LocalContext.current
    var running by remember { mutableStateOf(false) }
    val laser = remember { Laser(context, id) }
    DisposableEffect(Unit) { onDispose { laser.stop() } }
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Pad(if (running) "Stop" else "Start", Modifier.fillMaxWidth().height(56.dp)) {
            Link.send("present $id ${if (running) "stop" else "start"}"); running = !running
        }
        Box(
            Modifier.fillMaxWidth().height(120.dp).clip(RoundedCornerShape(20.dp)).background(Pink)
                .pointerInput(Unit) { awaitEachGesture { awaitFirstDown(); laser.start(); waitForUp(); laser.stop() } },
            contentAlignment = Alignment.Center,
        ) { Text("Laser", color = White, fontSize = 20.sp, fontWeight = FontWeight.SemiBold) }
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Pad("‹", Modifier.weight(1f).fillMaxSize(), fontSize = 48) { Link.send("present $id previous") }
            Pad("›", Modifier.weight(1f).fillMaxSize(), fontSize = 48) { Link.send("present $id next") }
        }
    }
}

/** While held, the phone's turning moves a pointer on the computer's screen. */
private class Laser(context: Context, private val id: String) : SensorEventListener {
    private val sensors = context.getSystemService(SensorManager::class.java)
    private var last = 0L
    private var on = false

    fun start() {
        val gyro = sensors.getDefaultSensor(Sensor.TYPE_GYROSCOPE) ?: return
        on = true; last = 0L
        sensors.registerListener(this, gyro, SensorManager.SENSOR_DELAY_GAME)
    }

    fun stop() {
        if (!on) return
        on = false
        sensors.unregisterListener(this)
        Link.send("pointer-stop $id")
    }

    override fun onSensorChanged(e: SensorEvent) {
        if (last != 0L) {
            val dt = (e.timestamp - last) / 1e9f
            // Turning left/right (z) and tilting up/down (x), as fractions of the screen; 0.6 rad crosses it.
            val dx = -e.values[2] * dt / 0.6f
            val dy = -e.values[0] * dt / 0.6f
            if (abs(dx) + abs(dy) > 0.0005f) Link.send("pointer $id ${num(dx)} ${num(dy)}")
        }
        last = e.timestamp
    }

    override fun onAccuracyChanged(s: Sensor?, a: Int) {}
}

// ---- drawing tablet --------------------------------------------------------------------------

@Composable
private fun DrawScreen(id: String) {
    val density = LocalDensity.current
    DisposableEffect(Unit) { onDispose { Link.send("draw-end $id") } }
    BoxWithConstraints(Modifier.fillMaxSize().padding(12.dp).clip(RoundedCornerShape(24.dp)).border(1.dp, Line, RoundedCornerShape(24.dp))) {
        val w = with(density) { maxWidth.toPx() }.roundToInt()
        val h = with(density) { maxHeight.toPx() }.roundToInt()
        val dpi = (density.density * 160).roundToInt()
        DisposableEffect(w, h) { Link.send("draw-start $id $w $h $dpi $dpi"); onDispose {} }
        Box(Modifier.fillMaxSize().pointerInput(id) {
            awaitPointerEventScope {
                while (true) {
                    val e = awaitPointerEvent()
                    val c = e.changes.first()
                    val (x, y) = c.position.x.roundToInt() to c.position.y.roundToInt()
                    when {
                        c.pressed -> {
                            val tool = if (c.type == PointerType.Eraser) "draw-erase" else "draw-pen"
                            val pressure = if (c.type == PointerType.Stylus || c.type == PointerType.Eraser) c.pressure else 1f
                            Link.send("$tool $id $x $y ${num(pressure)}")
                        }
                        c.previousPressed -> Link.send("draw-up $id")
                        e.type == PointerEventType.Move -> Link.send("draw-hover $id $x $y")
                    }
                    c.consume()
                }
            }
        })
    }
}

// ---- game controller -------------------------------------------------------------------------

@Composable
private fun GamepadScreen(id: String) {
    DisposableEffect(Unit) { onDispose { Link.send("gamepad $id close") } }
    fun send(vararg fields: Pair<String, Float>) { gamepadLine(id, mapOf(*fields))?.let(Link::send) }
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.SpaceBetween) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            for (b in listOf("lt", "lb")) Hold(b.uppercase(), Modifier.weight(1f).height(52.dp)) { send(b to it) }
            Spacer(Modifier.weight(0.6f))
            for (b in listOf("rb", "rt")) Hold(b.uppercase(), Modifier.weight(1f).height(52.dp)) { send(b to it) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.align(Alignment.CenterHorizontally)) {
            for ((b, label) in listOf("select" to "Select", "guide" to "◉", "start" to "Start")) Hold(label, Modifier.size(86.dp, 44.dp)) { send(b to it) }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            Cross { dx, dy -> send("dx" to dx, "dy" to dy) }
            Diamond(listOf("y", "x", "b", "a")) { b, v -> send(b to v) }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Stick { x, y -> send("lx" to x, "ly" to y) }
            Stick { x, y -> send("rx" to x, "ry" to y) }
        }
    }
}

/** A button that reports 1 while pressed and 0 on release. */
@Composable
private fun Hold(label: String, modifier: Modifier, onChange: (Float) -> Unit) {
    var down by remember { mutableStateOf(false) }
    Box(
        modifier.clip(RoundedCornerShape(14.dp)).background(if (down) Pink else Black).border(1.dp, Line, RoundedCornerShape(14.dp))
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown(); down = true; onChange(1f); waitForUp(); down = false; onChange(0f) } },
        contentAlignment = Alignment.Center,
    ) { Text(label, color = White, fontSize = 15.sp, fontWeight = FontWeight.Medium) }
}

@Composable
private fun Cross(onChange: (Float, Float) -> Unit) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Hold("▲", Modifier.size(56.dp)) { onChange(0f, -it) }
        Row {
            Hold("◀", Modifier.size(56.dp)) { onChange(-it, 0f) }
            Spacer(Modifier.size(56.dp))
            Hold("▶", Modifier.size(56.dp)) { onChange(it, 0f) }
        }
        Hold("▼", Modifier.size(56.dp)) { onChange(0f, it) }
    }
}

/** Face buttons: top, left, right, bottom. */
@Composable
private fun Diamond(buttons: List<String>, onChange: (String, Float) -> Unit) {
    val (top, left, right, bottom) = buttons
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Hold(top.uppercase(), Modifier.size(56.dp).clip(CircleShape)) { onChange(top, it) }
        Row {
            Hold(left.uppercase(), Modifier.size(56.dp).clip(CircleShape)) { onChange(left, it) }
            Spacer(Modifier.size(56.dp))
            Hold(right.uppercase(), Modifier.size(56.dp).clip(CircleShape)) { onChange(right, it) }
        }
        Hold(bottom.uppercase(), Modifier.size(56.dp).clip(CircleShape)) { onChange(bottom, it) }
    }
}

/** A thumb stick: -1..1 on each axis while dragged, back to 0 on release. */
@Composable
private fun Stick(onChange: (Float, Float) -> Unit) {
    var knob by remember { mutableStateOf(Offset.Zero) }
    val radius = with(LocalDensity.current) { 64.dp.toPx() }
    Box(
        Modifier.size(150.dp).clip(CircleShape).border(1.dp, Line, CircleShape).pointerInput(Unit) {
            awaitEachGesture {
                val down = awaitFirstDown()
                val center = Offset(size.width / 2f, size.height / 2f)
                var p = down.position
                while (true) {
                    var v = p - center
                    val len = hypot(v.x, v.y)
                    if (len > radius) v *= radius / len
                    if (v != knob) { knob = v; onChange(v.x / radius, v.y / radius) }
                    val e = awaitPointerEvent()
                    val c = e.changes.firstOrNull { it.id == down.id } ?: break
                    if (!c.pressed) break
                    p = c.position
                    c.consume()
                }
                knob = Offset.Zero
                onChange(0f, 0f)
            }
        },
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.offset { IntOffset(knob.x.roundToInt(), knob.y.roundToInt()) }.size(56.dp).clip(CircleShape).background(Pink))
    }
}

// ---- TV remote -------------------------------------------------------------------------------

@Composable
private fun TvScreen(id: String) {
    fun tv(key: String) = Link.send("tv $id $key")
    Column(Modifier.fillMaxSize().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Pad("▲", Modifier.size(96.dp), fontSize = 28) { tv("up") }
        Row {
            Pad("◀", Modifier.size(96.dp), fontSize = 28) { tv("left") }
            Box(Modifier.size(96.dp).padding(8.dp).clip(CircleShape).background(Pink)
                .pointerInput(Unit) { awaitEachGesture { awaitFirstDown(); waitForUp(); tv("select") } }, contentAlignment = Alignment.Center) {
                Text("OK", color = White, fontSize = 20.sp, fontWeight = FontWeight.Bold)
            }
            Pad("▶", Modifier.size(96.dp), fontSize = 28) { tv("right") }
        }
        Pad("▼", Modifier.size(96.dp), fontSize = 28) { tv("down") }
        Spacer(Modifier.height(32.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Pad("Back", Modifier.size(96.dp, 56.dp)) { tv("back") }
            Pad("Home", Modifier.size(96.dp, 56.dp)) { tv("home") }
            Pad("Close", Modifier.size(96.dp, 56.dp)) { tv("close") }
        }
    }
}
