package io.github.l41n_pr0t0.klink

import androidx.compose.ui.res.stringResource
import android.app.Activity
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Typeface
import android.widget.Toast
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.graphics.SolidColor
import androidx.core.view.WindowCompat
import androidx.core.view.WindowCompat.getInsetsController
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.withContext
import org.json.JSONTokener
import java.io.File
import kotlin.math.min
import kotlin.math.roundToInt

/** What the computer's drawing board says back (present.rs / klinkphone.rs). */
object Board {
    /** Page shown, of how many. */
    val page = MutableStateFlow(1 to 1)
    /** What is under that page's ink on the computer, and whether it has a grid. */
    val background = MutableSharedFlow<Pair<String, Boolean>>(extraBufferCapacity = 1)
    /** A colour taken from the computer's screen, to use next. */
    val picked = MutableSharedFlow<Int>(extraBufferCapacity = 1)
    /** The latest screenshot of the computer, and when it came. */
    val screen = MutableStateFlow<Pair<String, Long>?>(null)
    /** A message for the user, with what fills its %s. */
    val messages = MutableSharedFlow<Pair<Int, String>>(extraBufferCapacity = 4)

    fun onLine(line: String) {
        val p = line.split(' ', limit = 3)
        if (p.size < 3) return
        val text = { runCatching { JSONTokener(p[2]).nextValue() as String }.getOrNull() }
        when (p[0]) {
            "draw-page" -> {
                val words = p[2].split(' ')
                words.mapNotNull { it.toIntOrNull() }.takeIf { it.size == 2 }?.let { page.value = it[0] to it[1] }
                // An older computer leaves it out.
                words.getOrNull(2)?.let { background.tryEmit(it to (words.getOrNull(3) == "grid")) }
            }
            "draw-picked" -> runCatching { android.graphics.Color.parseColor(p[2].trim()) }.getOrNull()?.let { picked.tryEmit(it) }
            "draw-saved" -> messages.tryEmit(R.string.drawing_saved to "")
            "draw-failed" -> text()?.let { messages.tryEmit(R.string.drawing_failed to it) }
            "draw-screen" -> text()?.let { screen.value = it to System.currentTimeMillis() }
        }
    }
}

/** Ink on the phone (the computer keeps the drawing): fades, stays or is hidden. */
internal val INK = listOf(R.string.fades, R.string.stays, R.string.hidden)
internal val FADE_MS = listOf(500L to R.string.half_second, 1000L to R.string.one_second, 2000L to R.string.two_seconds)
private val SIZES = listOf(0.5f to "S", 1f to "M", 2f to "L", 4f to "XL")
private val PALETTE = listOf(0xFFFFD60A, 0xFFFFFFFF, 0xFF111111, 0xFFFF453A, 0xFFFF9F0A, 0xFF30D158, 0xFF0A84FF, 0xFFBF5AF2, 0xFFFF375F).map { it.toInt() }
private val SHAPES = listOf("free" to R.string.shape_free, "line" to R.string.shape_line, "rect" to R.string.shape_box, "circle" to R.string.shape_circle, "arrow" to R.string.shape_arrow)
private val BACKGROUNDS = listOf("none" to R.string.background_screen, "white" to R.string.background_white, "black" to R.string.background_black, "screen" to R.string.background_snapshot)

private const val ERASER = "M21 21H8a2 2 0 0 1-1.42-.587l-3.994-3.999a2 2 0 0 1 0-2.828l10-10a2 2 0 0 1 2.829 0l5.999 6a2 2 0 0 1 0 2.828L12.834 21m-7.752-9.91l8.828 8.828"
private const val UNDO = "M9 14L4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11"
private const val REDO = "m15 14l5-5l-5-5M20 9H9.5A5.5 5.5 0 0 0 4 14.5A5.5 5.5 0 0 0 9.5 20H13"
private const val SHAPES_ICON = "M8.3 10a.7.7 0 0 1-.626-1.079L11.4 3a.7.7 0 0 1 1.198-.043L16.3 8.9a.7.7 0 0 1-.572 1.1ZM3 14h7v7H3zM14 17.5a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0"
private const val TEXT = "M12 4v16M4 7V5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v2M9 20h6"
private const val PIPETTE = "m12 9l-8.414 8.414A2 2 0 0 0 3 18.828v1.344a2 2 0 0 1-.586 1.414A2 2 0 0 1 3.828 21h1.344a2 2 0 0 0 1.414-.586L15 12m3-3l.4.4a1 1 0 1 1-3 3l-3.8-3.8a1 1 0 1 1 3-3l.4.4l3.4-3.4a1 1 0 1 1 3 3zM2 22l.414-.414"
private const val SAVE = "M12 15V3m9 12v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4m4-5l5 5l5-5"
private const val TRASH = "M10 11v6m4-6v6m5-11v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M3 6h18M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"
private const val PAGES = "M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83zM2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17"
private val SHAPE_ICONS = mapOf(
    "free" to Icons.PEN, "line" to "M5 12h14", "arrow" to "M13 5h6v6m0-6L5 19",
    "rect" to "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z",
    "circle" to "M2 12a10 10 0 1 0 20 0a10 10 0 1 0-20 0",
)

/** A stroke shown on the phone, in pad units; [shape] draws as that shape from first to last point. */
private class Ink(val points: SnapshotStateList<Offset>, val color: Color, val shape: String, val erase: Boolean = false, val size: Int = 1, var end: Long = Long.MAX_VALUE)

private fun hex(c: Int) = String.format("#%06x", c and 0xffffff)

/** Text as a PNG in the chosen colour, for the computer to place; returns the file and its width. */
private fun textPng(context: Context, text: String, color: Int, size: Float): Pair<File, Int> {
    val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
        this.color = color; textSize = 44f * size; typeface = Typeface.DEFAULT_BOLD
    }
    val lines = text.lines()
    val w = (lines.maxOf { paint.measureText(it) }.roundToInt() + 4).coerceAtLeast(1)
    val h = (paint.fontSpacing * lines.size).roundToInt() + 4
    val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
    val canvas = android.graphics.Canvas(bmp)
    lines.forEachIndexed { i, l -> canvas.drawText(l, 2f, 2f - paint.ascent() + i * paint.fontSpacing, paint) }
    val file = File(context.cacheDir, "board-text.png")
    file.outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    return file to w
}

/**
 * The drawing board: the phone is the pad, the computer shows the ink over its screen or on a
 * board. Pen and eraser, colour and size, shapes, text, undo and redo, pages, backgrounds, save,
 * a colour taken from the computer's screen, pinch to zoom, and the computer's screen shown
 * under the pad.
 */
@Composable
internal fun DrawScreen(id: String, onBack: () -> Unit) {
    val context = LocalContext.current
    val view = LocalView.current
    val prefs = remember { context.getSharedPreferences("draw-$id", Context.MODE_PRIVATE) }
    fun save(k: String, v: Any) = prefs.edit().apply { when (v) { is Boolean -> putBoolean(k, v); is Int -> putInt(k, v); is String -> putString(k, v) } }.apply()
    var pen by remember { mutableStateOf(prefs.getBoolean("pen", false)) }
    var inkMode by remember { mutableIntStateOf(prefs.getInt("ink", 0).coerceIn(0, INK.lastIndex)) }
    var fadeAfter by remember { mutableIntStateOf(prefs.getInt("fade_after", 1).coerceIn(0, FADE_MS.lastIndex)) }
    var fingersMove by remember { mutableStateOf(prefs.getBoolean("pen_fingers", true)) }
    var color by remember { mutableIntStateOf(prefs.getInt("color", PALETTE[0])) }
    var size by remember { mutableIntStateOf(prefs.getInt("size", 1).coerceIn(0, SIZES.lastIndex)) }
    var shape by remember { mutableStateOf(prefs.getString("shape", "free") ?: "free") }
    var eraser by remember { mutableStateOf(false) }
    var background by remember { mutableStateOf("none") }
    var grid by remember { mutableStateOf(false) }
    /** A board the grid can go on; asked each time, as a tap reads it right after changing it. */
    fun plain() = background == "white" || background == "black"
    var projected by remember { mutableStateOf(false) }
    var sheet by remember { mutableStateOf<String?>(null) }
    var tapFor by remember { mutableStateOf<String?>(null) } // "text" or "pick": the next tap places it
    var writing by remember { mutableStateOf(false) }
    var text by remember { mutableStateOf("") }
    var zoom by remember { mutableFloatStateOf(1f) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    var full by remember { mutableStateOf(false) }
    var touched by remember { mutableStateOf(false) }
    val ink = remember { mutableStateListOf<Ink>() }
    var now by remember { mutableLongStateOf(0L) }
    var backdrop by remember { mutableStateOf<ImageBitmap?>(null) }
    val page by Board.page.collectAsState()
    val shot by Board.screen.collectAsState()
    val keep = when (inkMode) { 0 -> FADE_MS[fadeAfter].first; 1 -> Long.MAX_VALUE; else -> 0L }

    fun board(args: String) = Link.send("draw-board $id $args")
    fun ground() = board("background $background" + if (plain() && grid) " grid" else "")
    fun style() = board("style ${hex(color)} ${SIZES[size].first} $shape")
    DisposableEffect(Unit) { Board.page.value = 1 to 1; Board.screen.value = null; onDispose { Link.send("draw-end $id") } }
    DisposableEffect(full) {
        val window = (context as Activity).window
        getInsetsController(window, view).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            if (full) hide(WindowInsetsCompat.Type.systemBars()) else show(WindowInsetsCompat.Type.systemBars())
        }
        onDispose { WindowCompat.getInsetsController(window, view).show(WindowInsetsCompat.Type.systemBars()) }
    }
    LaunchedEffect(Unit) { Board.messages.collect { (text, detail) -> Toast.makeText(context, context.getString(text, detail), Toast.LENGTH_SHORT).show() } }
    // Each page has its own.
    LaunchedEffect(Unit) { Board.background.collect { (b, g) -> background = b; if (b == "white" || b == "black") grid = g } }
    LaunchedEffect(Unit) { Board.picked.collect { color = it; save("color", it); eraser = false; sheet = "color" } }
    // The computer's screen under the pad: a new screenshot as soon as the last one is in.
    LaunchedEffect(projected) { if (projected) board("capture") else backdrop = null }
    LaunchedEffect(shot) {
        val (path, _) = shot ?: return@LaunchedEffect
        if (!projected) return@LaunchedEffect
        backdrop = withContext(Dispatchers.IO) { BitmapFactory.decodeFile(path)?.asImageBitmap() } ?: backdrop
        delay(400)
        if (projected) board("capture")
    }
    LaunchedEffect(ink.size, keep) {
        while (ink.isNotEmpty()) {
            withFrameMillis { now = System.currentTimeMillis() }
            ink.removeAll { it.end != Long.MAX_VALUE && now - it.end > keep }
        }
    }

    @Composable
    fun Tool(icon: String, label: String, on: Boolean = false, tint: Color? = null, onClick: () -> Unit) = Box(
        Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(if (on) Fg else Color.Transparent)
            .clickable(onClick = onClick).semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { Glyph(icon, tint ?: if (on) Bg else Fg, 22.dp) }

    @Composable
    fun Tools(vertical: Boolean) {
        val items: @Composable () -> Unit = {
            Tool(Icons.BACK, stringResource(R.string.back), onClick = onBack)
            Tool(SHAPE_ICONS[shape] ?: Icons.PEN, stringResource(R.string.pen), on = !eraser && tapFor == null) { eraser = false; tapFor = null }
            Tool(ERASER, stringResource(R.string.eraser), on = eraser) { eraser = !eraser; tapFor = null }
            Box(
                Modifier.size(44.dp).clip(RoundedCornerShape(14.dp)).background(if (sheet == "color") Raised else Color.Transparent)
                    .clickable { sheet = if (sheet == "color") null else "color" }.describe(stringResource(R.string.colour_and_size)),
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.size((10 + 4 * size).dp + 8.dp).clip(CircleShape).background(Color(color)).border(1.5.dp, Line, CircleShape))
            }
            Tool(SHAPES_ICON, stringResource(R.string.shapes), on = sheet == "shape") { sheet = if (sheet == "shape") null else "shape" }
            Tool(TEXT, stringResource(R.string.text), on = tapFor == "text") { writing = true }
            Tool(UNDO, stringResource(R.string.undo)) { board("undo"); ink.removeLastOrNull() }
            Tool(REDO, stringResource(R.string.redo)) { board("redo") }
            Tool(Icons.MORE, stringResource(R.string.more), on = sheet == "more") { sheet = if (sheet == "more") null else "more" }
        }
        if (vertical) Column(Modifier.width(64.dp).fillMaxHeight().verticalScroll(rememberScrollState()).padding(vertical = 8.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) { items() }
        else Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) { items() }
    }

    @Composable
    fun Tablet(modifier: Modifier) = BoxWithConstraints(modifier.background(Bg)) {
        val density = LocalDensity.current
        val w = with(density) { maxWidth.toPx() }.roundToInt()
        val h = with(density) { maxHeight.toPx() }.roundToInt()
        val dpi = (density.density * 160).roundToInt()
        DisposableEffect(w, h) { Link.send("draw-start $id $w $h $dpi $dpi"); style(); zoom = 1f; pan = Offset.Zero; onDispose {} }
        val dots = Line
        fun clampPan(p: Offset, z: Float) = Offset(p.x.coerceIn(w - w * z, 0f), p.y.coerceIn(h - h * z, 0f))
        fun toPad(p: Offset) = (p - pan) / zoom
        Canvas(Modifier.fillMaxSize().pointerInput(id, pen, eraser, tapFor, shape, color, keep, fingersMove) {
            var drawing = false
            var gesture = false
            awaitPointerEventScope {
                fun lift() {
                    if (drawing) { Link.send("draw-up $id"); ink.lastOrNull()?.end = System.currentTimeMillis(); now = System.currentTimeMillis() }
                    drawing = false
                }
                while (true) {
                    val e = awaitPointerEvent()
                    touched = true
                    val stylus = e.changes.firstOrNull { it.type == PointerType.Stylus || it.type == PointerType.Eraser }
                    if (stylus != null && !pen) { pen = true; save("pen", true) }
                    val fingers = e.changes.filter { it.type == PointerType.Touch && it.pressed }
                    // Two fingers zoom and move the pad.
                    if (fingers.size >= 2) {
                        lift()
                        gesture = true
                        val c = e.calculateCentroid(useCurrent = true)
                        val nz = (zoom * e.calculateZoom()).coerceIn(1f, 8f)
                        pan = clampPan(c - (c - pan) * (nz / zoom) + e.calculatePan(), nz)
                        zoom = nz
                        e.changes.forEach { it.consume() }
                        continue
                    }
                    if (gesture) {
                        if (e.changes.none { it.pressed }) gesture = false
                        e.changes.forEach { it.consume() }
                        continue
                    }
                    // Text or a picked colour goes where the next tap lands.
                    tapFor?.let { what ->
                        e.changes.firstOrNull { !it.pressed && it.previousPressed }?.let { up ->
                            val q = toPad(up.position)
                            if (what == "pick") board("pick ${num(q.x)} ${num(q.y)}")
                            else if (text.isNotBlank()) {
                                val (file, width) = textPng(context, text, color, SIZES[size].first)
                                board("image ${num(q.x)} ${num(q.y)} $width ${file.path}")
                            }
                            tapFor = null
                        }
                        e.changes.forEach { it.consume() }
                        continue
                    }
                    val drawer: PointerInputChange?
                    val hover: PointerInputChange?
                    if (pen) {
                        drawer = stylus?.takeIf { it.pressed }
                        hover = if (drawer == null) stylus ?: fingers.firstOrNull()?.takeIf { fingersMove } else null
                    } else {
                        drawer = fingers.firstOrNull()
                        hover = null
                    }
                    if (drawer != null) {
                        val q = toPad(drawer.position)
                        val erase = eraser || drawer.type == PointerType.Eraser
                        val pressure = if (drawer.type == PointerType.Touch) 1f else drawer.pressure
                        Link.send("${if (erase) "draw-erase" else "draw-pen"} $id ${q.x.roundToInt()} ${q.y.roundToInt()} ${num(pressure)}")
                        if (keep != 0L) {
                            if (!drawing) ink += Ink(mutableStateListOf(), Color(color), if (erase) "free" else shape, erase, size)
                            ink.lastOrNull()?.points?.add(q)
                        }
                        drawing = true
                    } else {
                        lift()
                        hover?.let { val q = toPad(it.position); Link.send("draw-hover $id ${q.x.roundToInt()} ${q.y.roundToInt()}") }
                    }
                    e.changes.forEach { it.consume() }
                }
            }
        }) {
            withTransform({ translate(pan.x, pan.y); scale(zoom, zoom, Offset.Zero) }) {
                val img = backdrop
                when {
                    // The part of the computer's screen this pad covers (the same fit the computer uses).
                    img != null -> {
                        val s = min(img.width / w.toFloat(), img.height / h.toFloat())
                        val (sw, sh) = (w * s).roundToInt() to (h * s).roundToInt()
                        drawImage(img, IntOffset((img.width - sw) / 2, (img.height - sh) / 2), IntSize(sw, sh), IntOffset.Zero, IntSize(w, h))
                    }
                    plain() -> {
                        val black = background == "black"
                        drawRect(if (black) Color(0xFF111111) else Color.White)
                        if (grid) {
                            val line = if (black) Color(0xFF3A404A) else Color(0xFFCDD7E6)
                            val step = min(w, h) / 12f
                            var x = step; while (x < w) { drawLine(line, Offset(x, 0f), Offset(x, h.toFloat())); x += step }
                            var y = step; while (y < h) { drawLine(line, Offset(0f, y), Offset(w.toFloat(), y)); y += step }
                        }
                    }
                    else -> {
                        val step = 22.dp.toPx()
                        var gx = step / 2
                        while (gx < w) { var gy = step / 2; while (gy < h) { drawCircle(dots, 1.dp.toPx() / zoom, Offset(gx, gy)); gy += step }; gx += step }
                    }
                }
            }
        }
        // The ink on its own layer, so the eraser clears ink and not what is under it.
        Canvas(Modifier.fillMaxSize().graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }) {
            withTransform({ translate(pan.x, pan.y); scale(zoom, zoom, Offset.Zero) }) {
                // As wide as the computer's eraser, in pad units.
                for (s in ink) {
                    // Each stroke at the size it was drawn with.
                    val stroke = Stroke(width = 3.dp.toPx() * SIZES[s.size].first.coerceAtLeast(0.7f) / zoom, cap = StrokeCap.Round, join = StrokeJoin.Round)
                    val rubber = Stroke(width = 28f * SIZES[s.size].first.coerceAtLeast(1f), cap = StrokeCap.Round, join = StrokeJoin.Round)
                    val alpha = if (s.end == Long.MAX_VALUE || keep == Long.MAX_VALUE) 1f else (1f - (now - s.end).toFloat() / keep).coerceIn(0f, 1f)
                    if (s.points.size < 2) continue
                    val c = s.color.copy(alpha = alpha)
                    val (a, b) = s.points.first() to s.points.last()
                    if (s.erase) {
                        drawPath(androidx.compose.ui.graphics.Path().apply { moveTo(a.x, a.y); for (p in s.points) lineTo(p.x, p.y) },
                            Color.Black, style = rubber, blendMode = BlendMode.Clear)
                        continue
                    }
                    when (s.shape) {
                        "line" -> drawLine(c, a, b, stroke.width, StrokeCap.Round)
                        "arrow" -> {
                            drawLine(c, a, b, stroke.width, StrokeCap.Round)
                            val t = kotlin.math.atan2(b.y - a.y, b.x - a.x); val h = stroke.width * 4
                            for (d in listOf(2.6, -2.6)) drawLine(c, b, Offset(b.x + h * kotlin.math.cos(t + d).toFloat(), b.y + h * kotlin.math.sin(t + d).toFloat()), stroke.width, StrokeCap.Round)
                        }
                        "rect" -> drawRect(c, Offset(min(a.x, b.x), min(a.y, b.y)), Size(kotlin.math.abs(b.x - a.x), kotlin.math.abs(b.y - a.y)), style = stroke)
                        "circle" -> drawOval(c, Offset(min(a.x, b.x), min(a.y, b.y)), Size(kotlin.math.abs(b.x - a.x), kotlin.math.abs(b.y - a.y)), style = stroke)
                        else -> drawPath(androidx.compose.ui.graphics.Path().apply {
                            moveTo(a.x, a.y); for (p in s.points) lineTo(p.x, p.y)
                        }, c, style = stroke)
                    }
                }
            }
        }
        val hint = when {
            tapFor == "text" -> stringResource(R.string.tap_for_text)
            tapFor == "pick" -> stringResource(R.string.tap_for_colour)
            !touched -> if (pen) stringResource(R.string.hint_pen) else stringResource(R.string.hint_finger)
            else -> null
        }
        if (hint != null) Chip(hint, Modifier.align(Alignment.TopCenter).padding(top = 14.dp))
        if (zoom > 1.01f) Chip("${num((zoom * 10).roundToInt() / 10f)}×", Modifier.align(Alignment.TopEnd).padding(12.dp)) { zoom = 1f; pan = Offset.Zero }
    }

    @Composable
    fun Choice(title: String, labels: List<String>, chosen: Int, onPick: (Int) -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, color = Muted, fontFamily = FontFamily.Monospace, fontSize = 10.sp, letterSpacing = spacing(1.2.sp))
        Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(14.dp)).padding(4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            labels.forEachIndexed { i, l ->
                val on = i == chosen
                Box(Modifier.weight(1f).height(36.dp).clip(RoundedCornerShape(10.dp)).background(if (on) Fg else Color.Transparent).clickable { onPick(i) },
                    contentAlignment = Alignment.Center) {
                    Text(l, color = if (on) Bg else Muted, fontSize = 13.sp, fontWeight = if (on) FontWeight.SemiBold else FontWeight.Medium, maxLines = 1)
                }
            }
        }
    }

    @Composable
    fun Action(icon: String, label: String, modifier: Modifier, onClick: () -> Unit) = Column(
        modifier.height(64.dp).clip(RoundedCornerShape(14.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(14.dp)).clickable(onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
    ) {
        Glyph(icon, Fg, 20.dp)
        Text(label, color = Fg, fontSize = 11.sp, fontWeight = FontWeight.Medium, maxLines = 1)
    }

    @Composable
    fun Sheet(modifier: Modifier) = Column(
        modifier.background(Bg).border(1.dp, Line).verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 16.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        when (sheet) {
            "color" -> {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    for (c in PALETTE + listOf(color).filter { it !in PALETTE }) {
                        Box(Modifier.size(30.dp).clip(CircleShape).background(Color(c))
                            .border(if (c == color) 3.dp else 1.dp, if (c == color) Accent else Line, CircleShape)
                            .clickable { color = c; save("color", c); eraser = false; style() }
                            .semantics { contentDescription = hex(c) })
                    }
                }
                Choice(stringResource(R.string.size_heading), SIZES.map { it.second }, size) { size = it; save("size", it); style() }
                Action(PIPETTE, stringResource(R.string.from_computer_screen), Modifier.fillMaxWidth()) { tapFor = "pick"; sheet = null }
            }
            "shape" -> Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((key, label) in SHAPES) {
                    val on = shape == key
                    Column(
                        Modifier.weight(1f).height(64.dp).clip(RoundedCornerShape(14.dp)).background(if (on) Fg else Surface)
                            .border(1.dp, if (on) Fg else Line, RoundedCornerShape(14.dp))
                            .clickable { shape = key; save("shape", key); eraser = false; style(); sheet = null },
                        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
                    ) {
                        Glyph(SHAPE_ICONS.getValue(key), if (on) Bg else Fg, 20.dp)
                        Text(stringResource(label), color = if (on) Bg else Muted, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
            }
            "more" -> {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Action(SAVE, stringResource(R.string.save), Modifier.weight(1f)) { board("save") }
                    Action(TRASH, stringResource(R.string.clear), Modifier.weight(1f)) { board("clear"); ink.clear() }
                    Action(Icons.MONITOR, if (projected) stringResource(R.string.hide_screen) else stringResource(R.string.show_screen), Modifier.weight(1f)) { projected = !projected }
                    Action(Icons.FULLSCREEN, stringResource(R.string.full_screen), Modifier.weight(1f)) { full = !full; sheet = null }
                }
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Choice(stringResource(R.string.background_heading), BACKGROUNDS.map { stringResource(it.second) }, BACKGROUNDS.indexOfFirst { it.first == background }) {
                        background = BACKGROUNDS[it].first
                        ground()
                        // A snapshot is drawn on; show it here too.
                        if (background == "screen") projected = true
                    }
                    // Over white or black; the computer's own screen takes no grid.
                    val label = stringResource(R.string.background_grid)
                    Row(
                        Modifier.fillMaxWidth().alpha(if (plain()) 1f else 0.4f)
                            .toggleable(plain() && grid, enabled = plain(), role = Role.Switch) { grid = it; ground() },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(label, color = Fg, fontSize = 14.sp, modifier = Modifier.weight(1f))
                        ToggleMark(plain() && grid)
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(stringResource(R.string.page_heading, page.first, page.second), color = Muted, fontFamily = FontFamily.Monospace, fontSize = 10.sp, letterSpacing = spacing(1.2.sp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Action(Icons.PREVIOUS, stringResource(R.string.previous), Modifier.weight(1f)) { board("page previous"); ink.clear() }
                        Action(Icons.NEXT, stringResource(R.string.next), Modifier.weight(1f)) { board("page next"); ink.clear() }
                        Action(PAGES, stringResource(R.string.new_page), Modifier.weight(1f)) { board("page new"); ink.clear() }
                        Action(TRASH, stringResource(R.string.delete_page), Modifier.weight(1f)) { board("page delete"); ink.clear() }
                    }
                }
                Choice(stringResource(R.string.draw_with_heading), listOf(stringResource(R.string.finger), stringResource(R.string.pen)), if (pen) 1 else 0) { pen = it == 1; save("pen", pen) }
                Choice(stringResource(R.string.ink_heading), INK.map { stringResource(it) }, inkMode) { inkMode = it; save("ink", it) }
                if (inkMode == 0) Choice(stringResource(R.string.fades_after_heading), FADE_MS.map { stringResource(it.second) }, fadeAfter) { fadeAfter = it; save("fade_after", it) }
                if (pen) Choice(stringResource(R.string.pen_fingers_heading), listOf(stringResource(R.string.move_pointer), stringResource(R.string.ignored)), if (fingersMove) 0 else 1) {
                    fingersMove = it == 0; save("pen_fingers", fingersMove)
                }
            }
        }
    }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val maxSheet = maxHeight * 0.55f
        if (maxWidth > maxHeight) Row(Modifier.fillMaxSize()) {
            Tools(vertical = true); Tablet(Modifier.weight(1f).fillMaxHeight())
            if (sheet != null) Sheet(Modifier.width(340.dp).fillMaxHeight())
        }
        // Portrait: the tools sit at the bottom, under the thumb, with their panel above them.
        else Column(Modifier.fillMaxSize()) {
            Tablet(Modifier.weight(1f).fillMaxWidth())
            if (sheet != null) Sheet(Modifier.fillMaxWidth().heightIn(max = maxSheet))
            Tools(vertical = false)
        }
    }

    if (writing) AlertDialog(
        onDismissRequest = { writing = false },
        containerColor = Raised,
        text = {
            Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(14.dp)).padding(16.dp)) {
                if (text.isEmpty()) Text(stringResource(R.string.text), color = Muted, fontSize = 16.sp)
                BasicTextField(text, { text = it }, textStyle = TextStyle(color = Fg, fontSize = 16.sp), cursorBrush = SolidColor(Accent),
                    modifier = Modifier.fillMaxWidth().describe(stringResource(R.string.text)))
            }
        },
        confirmButton = { TextButton({ writing = false; if (text.isNotBlank()) { tapFor = "text"; sheet = null } }) { Text(stringResource(R.string.place), color = Accent) } },
        dismissButton = { TextButton({ writing = false }) { Text(stringResource(R.string.cancel), color = Fg) } },
    )
}

@Composable
private fun Chip(text: String, modifier: Modifier, onClick: (() -> Unit)? = null) = Text(
    text, color = Muted, fontSize = 12.sp,
    modifier = modifier.clip(RoundedCornerShape(16.dp)).background(Raised).border(1.dp, Line, RoundedCornerShape(16.dp))
        .let { if (onClick != null) it.clickable(onClick = onClick) else it }.padding(horizontal = 14.dp, vertical = 8.dp),
)
