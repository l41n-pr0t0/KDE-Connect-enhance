package io.github.l41n_pr0t0.klink

import android.graphics.BitmapFactory
import android.os.Bundle
import androidx.activity.ComponentActivity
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
class MediaScreenActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val id = intent.getStringExtra("device") ?: return finish()
        Link.send("mpris $id refresh")
        Link.send("mpris $id players")
        Link.send("volume $id list")
        setContent { Box(Modifier.fillMaxSize().background(Black).safeDrawingPadding()) { MediaPage(id) } }
    }
}

@Composable
private fun MediaPage(id: String) {
    val all by MediaScreen.players.collectAsState()
    val mine = all.values.filter { it.device == id }.sortedBy { it.name }
    var chosen by remember { mutableStateOf<String?>(null) }
    val p = mine.firstOrNull { it.name == chosen } ?: mine.firstOrNull { it.playing } ?: mine.firstOrNull()
    // Stay on the player shown first: another one starting must not swap the page under a tap.
    LaunchedEffect(p?.name) { if (chosen == null && p != null) chosen = p.name }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var seeking by remember { mutableStateOf<Float?>(null) }
    LaunchedEffect(Unit) { while (true) { delay(250); now = System.currentTimeMillis() } }
    LaunchedEffect(p?.artUrl) { if (p != null && p.artUrl.isNotEmpty() && p.artFile == null) Link.send("mpris $id art ${p.name}") }

    Column(Modifier.fillMaxSize().padding(20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        if (mine.size > 1) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (m in mine) Text(
                m.name, color = if (m.name == p?.name) Pink else Muted, fontSize = 14.sp,
                modifier = Modifier.clip(RoundedCornerShape(12.dp)).clickable { chosen = m.name }.padding(8.dp),
            )
        }
        if (p == null) {
            Text("Nothing playing", color = Muted, fontSize = 18.sp)
        } else {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Art(p.artFile)
                Column(Modifier.weight(1f)) {
                    Text(p.title.ifEmpty { p.name }, color = White, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    if (p.artist.isNotEmpty()) Text(p.artist, color = Muted, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            val pos = p.positionNow(now)
            if (p.lengthMs > 0) {
                Slider(
                    value = seeking ?: pos.toFloat().coerceIn(0f, p.lengthMs.toFloat()), valueRange = 0f..p.lengthMs.toFloat(),
                    onValueChange = { seeking = it },
                    onValueChangeFinished = { seeking?.let { Link.send("mpris $id position ${it.toLong()} ${p.name}") }; seeking = null },
                    colors = sliderColors(),
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(clock(pos), color = Muted, fontSize = 12.sp); Text(clock(p.lengthMs), color = Muted, fontSize = 12.sp)
                }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
                Round("⏮\uFE0E", 56) { Link.send("mpris $id previous ${p.name}") }
                Round(if (p.playing) "⏸\uFE0E" else "▶\uFE0E", 76, filled = true) { Link.send("mpris $id play-pause ${p.name}") }
                Round("⏭\uFE0E", 56) { Link.send("mpris $id next ${p.name}") }
            }
            Volume(id)
            Lyrics(p, pos, Modifier.weight(1f))
        }
    }
}

/** The computer's default output: a slider, and a tap on the label mutes it. */
@Composable
private fun Volume(id: String) {
    val sinks by MediaScreen.sinks.collectAsState()
    val s = sinks.values.firstOrNull { it.default } ?: sinks.values.firstOrNull() ?: return
    var dragging by remember { mutableStateOf<Float?>(null) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(if (s.muted) "Muted" else "Volume", color = if (s.muted) Pink else Muted, fontSize = 14.sp,
            modifier = Modifier.clickable { Link.send("volume $id ${if (s.muted) "unmute" else "mute"} ${s.name}") }.padding(end = 12.dp))
        Slider(
            value = dragging ?: s.volume.toFloat(), valueRange = 0f..s.max.coerceAtLeast(1).toFloat(),
            onValueChange = { dragging = it },
            onValueChangeFinished = { dragging?.let { Link.send("volume $id set ${it.toInt()} ${s.name}") }; dragging = null },
            colors = sliderColors(), modifier = Modifier.weight(1f),
        )
    }
}

/** Lyrics from LRCLIB; timed ones follow the song and keep the current line in view. */
@Composable
private fun Lyrics(p: Player, pos: Long, modifier: Modifier) {
    val lyrics by produceState<Lyrics?>(null, p.title, p.artist) { value = null; value = LyricsSource.find(p.title, p.artist, p.lengthMs) }
    val l = lyrics ?: return Box(modifier)
    if (l.lines.isEmpty()) return Box(modifier)
    val current = if (l.timed) l.lines.indexOfLast { it.atMs <= pos } else -1
    val list = rememberLazyListState()
    LaunchedEffect(current) { if (current > 2) list.animateScrollToItem(current - 2) }
    LazyColumn(modifier.fillMaxWidth(), state = list, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        itemsIndexed(l.lines) { i, line ->
            Text(
                line.text, fontSize = if (i == current) 22.sp else 18.sp,
                color = when { !l.timed -> White; i == current -> Pink; else -> Muted },
                fontWeight = if (i == current) FontWeight.Bold else FontWeight.Normal,
                textAlign = TextAlign.Start,
                modifier = Modifier.clickable(enabled = l.timed) { Link.send("mpris ${p.device} position ${line.atMs} ${p.name}") },
            )
        }
    }
}

@Composable
private fun Art(file: String?) {
    val bitmap = remember(file) { file?.let { runCatching { BitmapFactory.decodeFile(it) }.getOrNull() } }
    val m = Modifier.size(96.dp).clip(RoundedCornerShape(16.dp))
    if (bitmap != null) Image(bitmap.asImageBitmap(), null, m, contentScale = ContentScale.Crop)
    else Box(m.background(Line))
}

@Composable
private fun Round(label: String, size: Int, filled: Boolean = false, onClick: () -> Unit) {
    Box(
        Modifier.size(size.dp).clip(CircleShape).background(if (filled) Pink else Line).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { Text(label, color = White, fontSize = (size / 2.6).sp) }
}

@Composable
private fun sliderColors() = SliderDefaults.colors(thumbColor = Pink, activeTrackColor = Pink, inactiveTrackColor = Line)

fun clock(ms: Long): String = (ms / 1000).let { s -> "%d:%02d".format(s / 60, s % 60) }
