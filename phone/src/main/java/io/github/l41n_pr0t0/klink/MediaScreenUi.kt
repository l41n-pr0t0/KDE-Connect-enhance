package io.github.l41n_pr0t0.klink

import androidx.compose.ui.res.stringResource
import android.graphics.BitmapFactory
import android.content.Context
import android.view.accessibility.AccessibilityManager
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.ui.draw.blur
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.Dp
import kotlin.math.PI
import kotlin.math.sin
import android.os.Bundle
import androidx.appcompat.app.AppCompatActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

/** The computer's media: what plays, its controls and lyrics, and the computer's volume. */
class MediaScreenActivity : AppCompatActivity() {
    private var id = ""

    /** The volume keys change the computer's volume (Settings › Plugins › Media). */
    override fun onKeyDown(keyCode: Int, event: android.view.KeyEvent?): Boolean {
        val step = when (keyCode) { android.view.KeyEvent.KEYCODE_VOLUME_UP -> 1; android.view.KeyEvent.KEYCODE_VOLUME_DOWN -> -1; else -> 0 }
        val s = MediaScreen.sinks.value.values.let { all -> all.firstOrNull { it.default } ?: all.firstOrNull() }
        if (step == 0 || s == null || !Opt.bool(id, "media_volume_keys", true)) return super.onKeyDown(keyCode, event)
        val v = (s.volume + step * s.max.coerceAtLeast(1) / 20).coerceIn(0, s.max)
        Link.send("volume $id set $v ${s.name}")
        return true
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        id = intent.getStringExtra("device") ?: return finish()
        Link.send("mpris $id refresh")
        Link.send("mpris $id players")
        Link.send("volume $id list")
        Look.load(this)
        setContent { Themed(controls = true) { MediaPage(id) } }
    }
}

private enum class MediaLayout(val label: Int) { Cover(R.string.layout_cover), Lyrics(R.string.layout_lyrics), Sing(R.string.layout_sing) }

private const val SHUFFLE = "M16 3h5v5M4 20L21 3M21 16v5h-5M15 15l6 6M4 4l5 5"
private const val REPEAT = "M17 1l4 4-4 4M3 11V9a4 4 0 0 1 4-4h14M7 23l-4-4 4-4M21 13v2a4 4 0 0 1-4 4H3"
private const val SKIP_PREV = "M19 20L9 12l10-8zM5 19V5"
private const val SKIP_NEXT = "M5 4l10 8-10 8zM19 5v14"
private const val PAUSE = "M6 4h4v16H6zM14 4h4v16h-4z"

/** After Sung (ADR-034): cover, lyrics or sing along; while music plays only the essentials show, a tap brings the rest for 4 s. */
@Composable
private fun MediaPage(id: String) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("media", Context.MODE_PRIVATE) }
    var layout by remember { mutableStateOf(runCatching { MediaLayout.valueOf(prefs.getString("layout", "Cover")!!) }.getOrDefault(MediaLayout.Cover)) }
    val all by MediaScreen.players.collectAsState()
    val mine = all.values.filter { it.device == id }.sortedBy { it.name }
    var chosen by remember { mutableStateOf<String?>(null) }
    val p = mine.firstOrNull { it.name == chosen } ?: mine.firstOrNull { it.playing } ?: mine.firstOrNull()
    // Stay on the player shown first: another one starting must not swap the page under a tap.
    LaunchedEffect(p?.name) { if (chosen == null && p != null) chosen = p.name }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { delay(200); now = System.currentTimeMillis() } }
    LaunchedEffect(p?.artUrl) { if (p != null && p.artUrl.isNotEmpty() && p.artFile == null) Link.send("mpris $id art ${p.name}") }

    var shown by remember { mutableStateOf(false) }
    var touchedAt by remember { mutableLongStateOf(0L) }
    val talkBack = remember { (context.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager).isTouchExplorationEnabled }
    val show = shown || talkBack || p?.playing != true
    LaunchedEffect(shown, touchedAt) { if (shown) { delay(4000); shown = false } }

    val art = remember(p?.artFile) { p?.artFile?.let { runCatching { BitmapFactory.decodeFile(it)?.asImageBitmap() }.getOrNull() } }
    Box(
        Modifier.fillMaxSize().background(Bg)
            // Seen before anything inside: while the extras are hidden a touch only brings them back.
            .pointerInput(show) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                    touchedAt = System.currentTimeMillis()
                    if (show) return@awaitEachGesture
                    shown = true
                    down.consume()
                    do {
                        val e = awaitPointerEvent(PointerEventPass.Initial)
                        e.changes.forEach { it.consume() }
                    } while (e.changes.any { it.pressed })
                }
            },
    ) {
        if (art != null) {
            Image(art, null, Modifier.fillMaxSize().blur(64.dp), contentScale = ContentScale.Crop, alpha = 0.6f)
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Bg.copy(alpha = 0.55f), Bg.copy(alpha = 0.92f)))))
        }
        Column(
            Modifier.align(Alignment.TopCenter).widthIn(max = 640.dp).fillMaxSize().safeDrawingPadding().padding(horizontal = 24.dp, vertical = 12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            AnimatedVisibility(show && mine.size > 1) {
                Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (m in mine) {
                        val on = m.name == p?.name
                        Text(m.name, color = if (on) Bg else Fg, fontSize = 13.sp, fontWeight = FontWeight.Medium,
                            modifier = Modifier.clip(RoundedCornerShape(16.dp)).background(if (on) Fg else Surface).border(1.dp, Line, RoundedCornerShape(16.dp))
                                .clickable { chosen = m.name }.padding(horizontal = 14.dp, vertical = 8.dp))
                    }
                }
            }
            if (p == null) {
                Spacer(Modifier.height(96.dp))
                Glyph(Icons.MUSIC, Muted, 72.dp)
                Spacer(Modifier.height(16.dp))
                Text(stringResource(R.string.nothing_is_playing), color = Fg, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                return@Column
            }
            AnimatedVisibility(show) {
                Column {
                    LayoutPicker(layout) { layout = it; prefs.edit().putString("layout", it.name).apply() }
                    Spacer(Modifier.height(12.dp))
                }
            }
            val pos = p.positionNow(now)
            val follows = p.lengthMs > 0
            val lyrics by produceState<Lyrics?>(null, p.title, p.artist, layout != MediaLayout.Cover) {
                value = null
                if (layout != MediaLayout.Cover) value = LyricsSource.find(p.title, p.artist, p.lengthMs)
            }
            Box(Modifier.weight(1f).fillMaxWidth().pointerInput(Unit) { detectTapGestures { shown = !shown } }, contentAlignment = Alignment.Center) {
                when (layout) {
                    MediaLayout.Cover -> BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        // Wide and short (landscape phone): the cover beside the title.
                        if (maxWidth > maxHeight * 1.3f) Row(verticalAlignment = Alignment.CenterVertically) {
                            Cover(art, Modifier.heightIn(max = 360.dp).fillMaxHeight().aspectRatio(1f, matchHeightConstraintsFirst = true))
                            Spacer(Modifier.width(24.dp))
                            Column(Modifier.weight(1f)) { TitleBlock(p, centered = false) }
                        } else Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
                            Cover(art, Modifier.weight(1f, fill = false).widthIn(max = 360.dp).aspectRatio(1f, matchHeightConstraintsFirst = true))
                            Spacer(Modifier.height(20.dp))
                            TitleBlock(p, centered = true)
                        }
                    }
                    MediaLayout.Lyrics -> LyricsView(lyrics, pos, follows, p, Modifier.fillMaxSize())
                    MediaLayout.Sing -> SingAlong(lyrics, pos, follows, p)
                }
            }
            Spacer(Modifier.height(16.dp))
            AnimatedVisibility(show && follows) {
                Column { SeekRow(p, pos); Spacer(Modifier.height(12.dp)) }
            }
            Transport(p)
            AnimatedVisibility(show) { Box(Modifier.padding(top = 12.dp)) { Volume(id) } }
        }
    }
}

@Composable
private fun LayoutPicker(layout: MediaLayout, onPick: (MediaLayout) -> Unit) {
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(14.dp)).padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        for (l in MediaLayout.entries) {
            val on = l == layout
            Box(Modifier.weight(1f).height(36.dp).clip(RoundedCornerShape(10.dp)).background(if (on) Fg else Color.Transparent).clickable { onPick(l) },
                contentAlignment = Alignment.Center) {
                Text(stringResource(l.label), color = if (on) Bg else Muted, fontSize = 13.sp, fontWeight = if (on) FontWeight.SemiBold else FontWeight.Medium)
            }
        }
    }
}

@Composable
private fun Cover(art: ImageBitmap?, modifier: Modifier) {
    Box(modifier.clip(RoundedCornerShape(28.dp)).background(Raised), contentAlignment = Alignment.Center) {
        if (art != null) Image(art, stringResource(R.string.layout_cover), Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else Glyph(Icons.MUSIC, Muted, 72.dp)
    }
}

@Composable
private fun TitleBlock(p: Player, centered: Boolean) {
    val align = if (centered) TextAlign.Center else TextAlign.Start
    Text(p.title.ifEmpty { p.name }, color = Fg, fontSize = if (centered) 24.sp else 18.sp, fontWeight = FontWeight.SemiBold,
        textAlign = align, maxLines = 2, overflow = TextOverflow.Ellipsis)
    if (p.artist.isNotEmpty()) Text(p.artist, color = Muted, fontSize = 16.sp, textAlign = align, maxLines = 1, overflow = TextOverflow.Ellipsis)
    if (centered && p.album.isNotEmpty()) Text(p.album, color = Muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

/** Every line; the one being sung bright and kept a third down. Tap a line to go there. */
@Composable
private fun LyricsView(lyrics: Lyrics?, pos: Long, follows: Boolean, p: Player, modifier: Modifier) {
    if (lyrics == null || lyrics.lines.isEmpty()) {
        Box(modifier, contentAlignment = Alignment.Center) {
            Text(if (lyrics == null) stringResource(R.string.looking_for_lyrics) else stringResource(R.string.no_lyrics), color = Muted, fontSize = 16.sp)
        }
        return
    }
    val timed = lyrics.timed && follows
    val current = if (timed) lyrics.lines.indexOfLast { it.atMs <= pos } else -1
    val state = rememberLazyListState()
    LaunchedEffect(current) {
        if (current >= 0 && !state.isScrollInProgress) state.animateScrollToItem(current, -state.layoutInfo.viewportSize.height / 3)
    }
    LazyColumn(modifier, state = state) {
        itemsIndexed(lyrics.lines) { i, line ->
            val alpha by animateFloatAsState(when { !timed -> 0.9f; i == current -> 1f; else -> 0.4f }, label = "lyric")
            Text(line.text, color = Fg.copy(alpha = alpha), fontSize = 24.sp, fontWeight = FontWeight.Bold, lineHeight = 30.sp,
                modifier = Modifier.fillMaxWidth().clickable(enabled = timed) { Link.send("mpris ${p.device} position ${line.atMs} ${p.name}") }.padding(vertical = 10.dp))
        }
    }
}

/** Karaoke: the line being sung large, the next one faded under it. */
@Composable
private fun SingAlong(lyrics: Lyrics?, pos: Long, follows: Boolean, p: Player) {
    if (lyrics == null || lyrics.lines.isEmpty() || !lyrics.timed || !follows) return LyricsView(lyrics, pos, follows, p, Modifier.fillMaxSize())
    val current = lyrics.lines.indexOfLast { it.atMs <= pos }
    AnimatedContent(current, transitionSpec = {
        (slideInVertically { it / 2 } + fadeIn()) togetherWith (slideOutVertically { -it / 2 } + fadeOut())
    }, label = "sing") { i ->
        Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.fillMaxWidth()) {
            Text(lyrics.lines.getOrNull(i)?.text ?: "\u266a", color = Fg, fontSize = 32.sp, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center, lineHeight = 38.sp)
            Spacer(Modifier.height(20.dp))
            Text(lyrics.lines.getOrNull(i + 1)?.text ?: "", color = Fg.copy(alpha = 0.4f), fontSize = 22.sp, textAlign = TextAlign.Center)
        }
    }
}

@Composable
private fun SeekRow(p: Player, pos: Long) {
    var dragging by remember { mutableStateOf<Float?>(null) }
    var remaining by remember { mutableStateOf(false) }
    // The length can drop to 0 between songs while the bar is still fading out: never divide by it.
    val fraction = dragging ?: if (p.lengthMs > 0) (pos.toFloat() / p.lengthMs).coerceIn(0f, 1f) else 0f
    val at = (fraction * p.lengthMs).toLong()
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(clock(at), color = Muted, fontSize = 12.sp, modifier = Modifier.width(44.dp))
        WavySeekBar(fraction, p.playing, onDrag = { dragging = it },
            onRelease = { Link.send("mpris ${p.device} position ${(it * p.lengthMs).toLong()} ${p.name}"); dragging = null },
            modifier = Modifier.weight(1f))
        Text(if (remaining) "-" + clock((p.lengthMs - at).coerceAtLeast(0)) else clock(p.lengthMs), color = Muted, fontSize = 12.sp,
            textAlign = TextAlign.End, modifier = Modifier.width(48.dp).clickable { remaining = !remaining })
    }
}

/** Shuffle, previous, play (square while paused, round while playing), next, repeat. */
@Composable
private fun Transport(p: Player) {
    val send = { verb: String -> Link.send("mpris ${p.device} $verb ${p.name}") }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (p.canShuffle) IconButton(SHUFFLE, stringResource(R.string.shuffle), { send("shuffle ${if (p.shuffle) "off" else "on"}") }, if (p.shuffle) Accent else Muted)
        PillButton(SKIP_PREV, stringResource(R.string.previous), 56.dp, 22.dp, false) { send("previous") }
        val corner by animateDpAsState(if (p.playing) 36.dp else 20.dp, label = "play-shape")
        PillButton(if (p.playing) PAUSE else Icons.PLAY, if (p.playing) stringResource(R.string.pause) else stringResource(R.string.play), 104.dp, corner, true) { send("play-pause") }
        PillButton(SKIP_NEXT, stringResource(R.string.next), 56.dp, 22.dp, false) { send("next") }
        if (p.canLoop) Box {
            IconButton(REPEAT, stringResource(when (p.loop) { "Track" -> R.string.repeat_track; "Playlist" -> R.string.repeat_playlist; else -> R.string.repeat_off }), {
                send("loop ${when (p.loop) { "None" -> "Track"; "Track" -> "Playlist"; else -> "None" }}")
            }, if (p.loop == "None") Muted else Accent)
            if (p.loop == "Track") Text("1", color = Accent, fontSize = 9.sp, fontWeight = FontWeight.Bold, modifier = Modifier.align(Alignment.Center))
        }
    }
}

@Composable
private fun PillButton(icon: String, label: String, width: Dp, corner: Dp, main: Boolean, onClick: () -> Unit) {
    Box(
        Modifier.width(width).height(72.dp).clip(RoundedCornerShape(corner)).background(if (main) Accent else Raised)
            .clickable(onClickLabel = label, onClick = onClick).semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        val c = if (main) Bg else Fg
        Glyph(icon, c, if (main) 32.dp else 24.dp, fill = icon, fillColor = c)
    }
}

/** Sung's seek bar: the played part a wave that moves while playing, the rest a pill. */
@Composable
private fun WavySeekBar(fraction: Float, playing: Boolean, onDrag: (Float) -> Unit, onRelease: (Float) -> Unit, modifier: Modifier) {
    val primary = Accent
    val track = Raised
    val position = stringResource(R.string.position)
    val amplitude by animateFloatAsState(if (playing) 3f else 0f, label = "wave-height")
    val phase by rememberInfiniteTransition(label = "wave").animateFloat(0f, 1f, infiniteRepeatable(tween(1000, easing = LinearEasing)), label = "wave-phase")
    var width by remember { mutableFloatStateOf(1f) }
    var last by remember { mutableFloatStateOf(0f) }
    fun at(x: Float) = (x / width).coerceIn(0f, 1f)
    Canvas(
        modifier.height(44.dp)
            .onSizeChanged { width = it.width.toFloat().coerceAtLeast(1f) }
            .pointerInput(Unit) { detectTapGestures { onRelease(at(it.x)) } }
            .pointerInput(Unit) {
                detectHorizontalDragGestures(
                    onDragStart = { last = at(it.x); onDrag(last) },
                    onDragEnd = { onRelease(last) },
                    onDragCancel = { onRelease(last) },
                    onHorizontalDrag = { change, _ -> last = at(change.position.x); onDrag(last) },
                )
            }
            .semantics {
                contentDescription = position
                progressBarRangeInfo = ProgressBarRangeInfo(fraction.takeUnless { it.isNaN() } ?: 0f, 0f..1f)
                setProgress { onRelease(it.coerceIn(0f, 1f)); true }
            },
    ) {
        val mid = size.height / 2
        val x = size.width * fraction
        val gap = 6.dp.toPx()
        val h = 12.dp.toPx()
        val start = x + gap
        if (start < size.width) {
            drawRoundRect(track, topLeft = Offset(start, mid - h / 2), size = Size(size.width - start, h), cornerRadius = CornerRadius(h / 2))
            drawCircle(primary, radius = 2.dp.toPx(), center = Offset(size.width - h / 2, mid))
        }
        val end = x - gap
        if (end > 0) {
            val wave = 28.dp.toPx()
            val a = amplitude.dp.toPx()
            val shift = phase * wave
            val path = Path().apply {
                moveTo(0f, mid + a * sin(-shift * 2 * PI.toFloat() / wave))
                var px = 0f
                while (px < end) { px = (px + 2f).coerceAtMost(end); lineTo(px, mid + a * sin((px - shift) * 2 * PI.toFloat() / wave)) }
            }
            drawPath(path, primary, style = Stroke(3.dp.toPx(), cap = StrokeCap.Round))
        }
        drawRoundRect(primary, topLeft = Offset(x - 2.dp.toPx(), mid - 14.dp.toPx()), size = Size(4.dp.toPx(), 28.dp.toPx()), cornerRadius = CornerRadius(2.dp.toPx()))
    }
}

/** The computer's default output: a slider, and a tap on the label mutes it. */
@Composable
private fun Volume(id: String) {
    val sinks by MediaScreen.sinks.collectAsState()
    val s = sinks.values.firstOrNull { it.default } ?: sinks.values.firstOrNull() ?: return
    var dragging by remember { mutableStateOf<Float?>(null) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(if (s.muted) stringResource(R.string.muted) else stringResource(R.string.volume), color = if (s.muted) Accent else Muted, fontSize = 14.sp,
            modifier = Modifier.clickable { Link.send("volume $id ${if (s.muted) "unmute" else "mute"} ${s.name}") }.padding(end = 12.dp))
        Slider(
            value = dragging ?: s.volume.toFloat(), valueRange = 0f..s.max.coerceAtLeast(1).toFloat(),
            onValueChange = { dragging = it },
            onValueChangeFinished = { dragging?.let { Link.send("volume $id set ${it.toInt()} ${s.name}") }; dragging = null },
            colors = sliderColors(), modifier = Modifier.weight(1f),
        )
    }
}

@Composable
private fun sliderColors() = SliderDefaults.colors(thumbColor = Accent, activeTrackColor = Accent, inactiveTrackColor = Line)

fun clock(ms: Long): String = (ms / 1000).let { s -> "%d:%02d".format(s / 60, s % 60) }
