package io.github.l41n_pr0t0.klink

import androidx.compose.ui.res.stringResource
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Bundle
import android.speech.RecognizerIntent
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import java.util.Locale
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

/** The full screens of [Control], one per mode. */
class ControlActivity : AppCompatActivity() {
    private var mode = ""
    private var device = ""

    /** Presentation: the volume keys change slides (Settings › Plugins › Presentation). */
    override fun onKeyDown(keyCode: Int, event: android.view.KeyEvent?): Boolean {
        if (mode == "present" && Opt.bool(device, "present_volume_keys", true)) when (keyCode) {
            android.view.KeyEvent.KEYCODE_VOLUME_DOWN -> { Link.send("present $device next"); return true }
            android.view.KeyEvent.KEYCODE_VOLUME_UP -> { Link.send("present $device previous"); return true }
        }
        return super.onKeyDown(keyCode, event)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Look.load(this)
        val id = intent.getStringExtra("device") ?: return finish()
        val first = intent.getStringExtra("mode") ?: "touchpad"
        setContent {
            Themed(controls = true) {
                var mode by rememberSaveable { mutableStateOf(first) }
                this@ControlActivity.mode = mode
                this@ControlActivity.device = id
                BackHandler(enabled = mode != first) { mode = first }
                val back = { if (mode != first) mode = first else finish() }
                when (mode) {
                    "type" -> TypeScreen(id, back)
                    "present" -> PresentScreen(id, back)
                    "draw" -> DrawScreen(id, back)
                    "gamepad" -> GamepadScreen(id, back)
                    "tv" -> TvScreen(id, back)
                    "commands" -> CommandsScreen(id, this@ControlActivity)
                    else -> TouchpadScreen(id, back, onType = { mode = "type" })
                }
            }
        }
    }
}

// ---- remote input ------------------------------------------------------------------------------

private const val MOUSE = "M6 9a6 6 0 0 1 12 0v6a6 6 0 0 1-12 0zM6 9.5h12M12 3v6.5"

@Composable
private fun TouchpadScreen(id: String, onBack: () -> Unit, onType: () -> Unit) {
    var keyboard by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().padding(start = 16.dp, end = 16.dp, bottom = 16.dp)) {
        TopBar(stringResource(R.string.remote_input), onBack)
        Box(
            Modifier.weight(1f).fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(Surface)
                .border(1.dp, Line, RoundedCornerShape(28.dp)).pointerInput(id) { touchpad(id) },
        )
        if (Opt.bool(id, "mouse_buttons", true)) Row(Modifier.padding(top = 10.dp).height(if (keyboard) 56.dp else 84.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            MouseButton(stringResource(R.string.left_click), RoundedCornerShape(26.dp, 10.dp, 10.dp, 26.dp), Modifier.weight(1f), Raised,
                fill = "M6 9.5V9a6 6 0 0 1 6-6v6.5z") { Link.send("mouse $id click") }
            MouseButton(stringResource(R.string.middle_click), RoundedCornerShape(10.dp), Modifier.width(76.dp), Surface,
                fill = "M10.6 6a1.4 1.4 0 0 1 2.8 0v1.6a1.4 1.4 0 0 1-2.8 0z", fillColor = Accent) { Link.send("mouse $id middle-click") }
            MouseButton(stringResource(R.string.right_click), RoundedCornerShape(10.dp, 26.dp, 26.dp, 10.dp), Modifier.weight(1f), Raised,
                fill = "M18 9.5V9a6 6 0 0 0-6-6v6.5z") { Link.send("mouse $id right-click") }
        }
        if (keyboard) {
            Spacer(Modifier.height(10.dp))
            LiveKeyboard(id)
            KeyRow(id, listOf("esc" to "Esc", "tab" to "Tab", "left" to "←", "up" to "↑", "down" to "↓", "right" to "→", "backspace" to "⌫", "enter" to "⏎"))
        }
        Row(Modifier.padding(top = 10.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            if (keyboard) Secondary(stringResource(R.string.keyboard), Modifier.weight(1f), Icons.KEYBOARD) { keyboard = false }
            else Primary(stringResource(R.string.keyboard), Modifier.weight(1f), Icons.KEYBOARD, height = 52.dp) { keyboard = true }
            Secondary(stringResource(R.string.type_and_send), Modifier.weight(1f), Icons.TYPE_SEND, onClick = onType)
        }
    }
}

@Composable
private fun MouseButton(label: String, shape: RoundedCornerShape, modifier: Modifier, bg: Color, fill: String, fillColor: Color = Fg, onClick: () -> Unit) {
    Box(
        modifier.fillMaxHeight().clip(shape).background(bg).border(1.dp, Line, shape).semantics { contentDescription = label }
            .pointerInput(onClick) { awaitEachGesture { awaitFirstDown(); waitForUp(); onClick() } },
        contentAlignment = Alignment.Center,
    ) { Glyph(MOUSE, Fg, 24.dp, fill = fill, fillColor = fillColor) }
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
        if (!holding && Opt.bool(id, "drag", true) && fingers == 1 && moved < 12f && System.currentTimeMillis() - start > 500) {
            holding = true
            Link.send("mouse $id hold")
        }
        if (delta != Offset.Zero) {
            val scroll = Opt.scrollDivisor(id) * if (Opt.bool(id, "scroll_reverse", false)) -1 else 1
            if (pressed.size >= 2) Link.send(mouseScroll(id, -delta.x / scroll, -delta.y / scroll))
            else Link.send(mouseMove(id, delta.x * Opt.pointerFactor(id), delta.y * Opt.pointerFactor(id)))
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
    // Opened by the Keyboard button: type at once, no second tap on the field.
    val focus = remember { FocusRequester() }
    val ime = LocalSoftwareKeyboardController.current
    LaunchedEffect(Unit) { focus.requestFocus(); ime?.show() }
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
        textStyle = TextStyle(color = Fg, fontSize = 18.sp),
        cursorBrush = SolidColor(Accent),
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp).height(52.dp)
            .border(1.dp, Line, RoundedCornerShape(16.dp)).padding(14.dp).focusRequester(focus),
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
    ) { Text(label, color = Fg, fontSize = fontSize.sp, fontWeight = FontWeight.Medium) }
}

private suspend fun androidx.compose.ui.input.pointer.AwaitPointerEventScope.waitForUp() {
    while (awaitPointerEvent().changes.any { it.pressed }) Unit
}

// ---- type and send ---------------------------------------------------------------------------

@Composable
private fun TypeScreen(id: String, onBack: () -> Unit) {
    val prefs = LocalContext.current.getSharedPreferences("type", Context.MODE_PRIVATE)
    var text by remember { mutableStateOf("") }
    var enter by remember { mutableStateOf(prefs.getBoolean("enter", false)) }
    fun send() {
        typeLines(id, text).forEach(Link::send)
        if (enter) Link.send("key $id enter")
        text = ""
    }
    val style = TextStyle(color = Fg, fontSize = 18.sp)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        if (maxHeight < 260.dp) {
            // Landscape with the keyboard up: one line and a round Send.
            Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                BasicTextField(text, { text = it }, textStyle = style, cursorBrush = SolidColor(Accent), singleLine = true,
                    modifier = Modifier.weight(1f).height(52.dp).border(1.dp, Line, RoundedCornerShape(26.dp)).padding(horizontal = 18.dp, vertical = 14.dp))
                Spacer(Modifier.size(8.dp))
                Box(Modifier.size(52.dp).clip(CircleShape).background(Fg).clickable(onClickLabel = stringResource(R.string.send_to_computer)) { send() }, contentAlignment = Alignment.Center) {
                    Glyph(Icons.UP_ARROW, Bg)
                }
            }
            return@BoxWithConstraints
        }
        Column(Modifier.fillMaxSize().padding(start = 16.dp, end = 16.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            TopBar(stringResource(R.string.type_and_send), onBack)
            BasicTextField(text, { text = it }, textStyle = style, cursorBrush = SolidColor(Accent),
                modifier = Modifier.weight(1f).fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Surface)
                    .border(1.dp, Line, RoundedCornerShape(22.dp)).padding(18.dp))
            Row(Modifier.fillMaxWidth().clickable { enter = !enter; prefs.edit().putBoolean("enter", enter).apply() }.padding(vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.enter_after_sending), color = Fg, fontSize = 15.sp, modifier = Modifier.weight(1f))
                Toggle(enter) { enter = it; prefs.edit().putBoolean("enter", it).apply() }
            }
            Primary(stringResource(R.string.send_to_computer), Modifier.fillMaxWidth(), onClick = ::send)
        }
    }
}

// ---- presentation ----------------------------------------------------------------------------

@Composable
private fun PresentScreen(id: String, onBack: () -> Unit) {
    val context = LocalContext.current
    val laser = remember { Laser(context, id) }
    DisposableEffect(Unit) { onDispose { laser.stop() } }
    // The talk starts when the user says so, not when the screen opens.
    var running by rememberSaveable { mutableStateOf(false) }
    var seconds by rememberSaveable { mutableLongStateOf(0L) }
    LaunchedEffect(running) { while (running) { delay(1000); seconds++ } }

    @Composable
    fun Timer() = Row(Modifier.padding(start = 8.dp, top = 4.dp, bottom = 16.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(String.format(Locale.ROOT, "%02d:%02d", seconds / 60, seconds % 60), color = Fg, fontFamily = FontFamily.Monospace,
            fontSize = 40.sp, fontWeight = FontWeight.Medium, letterSpacing = (-1).sp)
        Spacer(Modifier.size(12.dp))
        Text(if (running) stringResource(R.string.pause) else if (seconds == 0L) stringResource(R.string.start) else stringResource(R.string.resume), color = Muted, fontSize = 13.sp, fontWeight = FontWeight.SemiBold,
            modifier = Modifier.clip(RoundedCornerShape(8.dp)).clickable { running = !running }.padding(8.dp))
        Text(stringResource(R.string.reset), color = Accent, fontSize = 13.sp, fontWeight = FontWeight.SemiBold,
            modifier = Modifier.clip(RoundedCornerShape(8.dp)).clickable { seconds = 0; running = false }.padding(8.dp))
    }

    @Composable
    fun Next(modifier: Modifier) = Box(
        modifier.clip(RoundedCornerShape(28.dp)).background(Fg).describe(stringResource(R.string.next_slide)).clickable { Link.send("present $id next") },
        contentAlignment = Alignment.Center,
    ) { Glyph(Icons.NEXT, Bg, 56.dp) }

    @Composable
    fun Small(modifier: Modifier) = Row(modifier, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(
            Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(24.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(24.dp))
                .describe(stringResource(R.string.previous_slide)).clickable { Link.send("present $id previous") },
            contentAlignment = Alignment.Center,
        ) { Glyph(Icons.PREVIOUS, Fg, 32.dp) }
        Column(
            Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(24.dp)).background(Accent.copy(alpha = 0.08f))
                .border(1.5.dp, Accent, RoundedCornerShape(24.dp)).describe(stringResource(R.string.hold_to_point))
                // finally: a cancelled gesture (finger slid off, screen left) still stops the laser.
                .pointerInput(Unit) { awaitEachGesture { awaitFirstDown(); laser.start(); try { waitForUp() } finally { laser.stop() } } },
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
        ) {
            Glyph(Icons.POINTER, Accent, 26.dp)
            Text(stringResource(R.string.tilt_to_aim), color = Muted, fontSize = 12.sp)
        }
    }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val wide = maxWidth > maxHeight
        Column(Modifier.fillMaxSize().padding(start = 16.dp, end = 16.dp, bottom = 20.dp)) {
            TopBar(stringResource(R.string.presentation), onBack) {
                IconButton(Icons.FULLSCREEN, stringResource(R.string.full_screen_on_computer), { Link.send("present $id start") })
                IconButton(Icons.STOP, stringResource(R.string.end_slideshow), { Link.send("present $id stop") })
            }
            if (wide) Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Column(Modifier.weight(1f)) { Timer(); Small(Modifier.weight(1f)) }
                Next(Modifier.weight(1f).fillMaxHeight())
            } else {
                Timer()
                Next(Modifier.weight(1f).fillMaxWidth())
                Small(Modifier.padding(top = 10.dp).height(120.dp))
            }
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
        // A reading delivered after stop() would show the pointer again on the computer.
        if (!on) return
        if (last != 0L) {
            val dt = (e.timestamp - last) / 1e9f
            // Turning left/right (z) and tilting up/down (x), as fractions of the screen; 0.6 rad crosses it.
            val dx = -e.values[2] * dt / 0.6f * Opt.laserFactor(id)
            val dy = -e.values[0] * dt / 0.6f * Opt.laserFactor(id)
            if (abs(dx) + abs(dy) > 0.0005f) Link.send("pointer $id ${num(dx)} ${num(dy)}")
        }
        last = e.timestamp
    }

    override fun onAccuracyChanged(s: Sensor?, a: Int) {}
}

// ---- TV remote -------------------------------------------------------------------------------

@Composable
private fun TvScreen(id: String, onBack: () -> Unit) {
    val context = LocalContext.current
    fun tv(key: String) = Link.send("tv $id $key")
    // Speak: Android's speech recognition, typed on the computer.
    val speak = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        r.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()?.let { typeLines(id, it).forEach(Link::send) }
    }
    @Composable
    fun Arrow(path: String, label: String, align: Alignment, key: String) = Box(Modifier.fillMaxSize(), contentAlignment = align) {
        Box(Modifier.padding(8.dp).size(80.dp).clip(CircleShape).clickable(onClickLabel = label) { tv(key) }, contentAlignment = Alignment.Center) {
            Glyph(path, Fg, 28.dp)
        }
    }
    @Composable
    fun Key(label: String, path: String, accent: Boolean, modifier: Modifier, onClick: () -> Unit) = Column(
        modifier.fillMaxHeight().clip(RoundedCornerShape(22.dp)).background(if (accent) Accent.copy(alpha = 0.08f) else Surface)
            .border(if (accent) 1.5.dp else 1.dp, if (accent) Accent else Line, RoundedCornerShape(22.dp)).clickable(onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
    ) {
        Glyph(path, if (accent) Accent else Fg, 20.dp)
        Text(label, color = Fg, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.padding(horizontal = 6.dp),
            autoSize = TextAutoSize.StepBased(minFontSize = 8.sp, maxFontSize = 13.sp))
    }

    @Composable
    fun DPad() = Box(Modifier.size(300.dp).clip(CircleShape).background(Surface).border(1.dp, Line, CircleShape)) {
        Arrow(Icons.UP, stringResource(R.string.up), Alignment.TopCenter, "up")
        Arrow(Icons.DOWN, stringResource(R.string.down), Alignment.BottomCenter, "down")
        Arrow(Icons.LEFT, stringResource(R.string.left), Alignment.CenterStart, "left")
        Arrow(Icons.RIGHT, stringResource(R.string.right), Alignment.CenterEnd, "right")
        Box(Modifier.align(Alignment.Center).size(110.dp).clip(CircleShape).background(Fg).clickable { tv("select") }, contentAlignment = Alignment.Center) {
            Text(stringResource(R.string.ok), color = Bg, fontSize = 15.sp, fontWeight = FontWeight.Bold)
        }
    }

    @Composable
    fun Keys(modifier: Modifier, vertical: Boolean) {
        val keys: List<@Composable (Modifier) -> Unit> = listOf(
            { m -> Key(stringResource(R.string.back), Icons.TV_BACK, false, m) { tv("back") } },
            { m -> Key(stringResource(R.string.home), Icons.HOME, false, m) { tv("home") } },
            { m -> Key(stringResource(R.string.speak), Icons.MIC, true, m) {
                // Phones without a speech recognizer have nothing to open.
                runCatching { speak.launch(Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)) }
                    .onFailure { Toast.makeText(context, R.string.failure_unknown, Toast.LENGTH_SHORT).show() }
            } },
            { m -> Key(stringResource(R.string.close), Icons.CLOSE, false, m) { tv("close") } },
        )
        if (vertical) Column(modifier, verticalArrangement = Arrangement.spacedBy(10.dp)) { for (k in keys) k(Modifier.fillMaxWidth().weight(1f)) }
        else Row(modifier, horizontalArrangement = Arrangement.spacedBy(10.dp)) { for (k in keys) k(Modifier.weight(1f)) }
    }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val wide = maxWidth > maxHeight
        Column(Modifier.fillMaxSize().padding(start = 16.dp, end = 16.dp, bottom = 24.dp)) {
            TopBar(stringResource(R.string.tv_remote), onBack)
            if (wide) Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f), contentAlignment = Alignment.Center) { DPad() }
                Keys(Modifier.width(140.dp).fillMaxHeight(), vertical = true)
            } else {
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) { DPad() }
                Keys(Modifier.fillMaxWidth().height(84.dp), vertical = false)
            }
        }
    }
}
