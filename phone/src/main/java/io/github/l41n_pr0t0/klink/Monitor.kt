package io.github.l41n_pr0t0.klink

import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.system.Os
import android.system.OsConstants
import android.view.MotionEvent
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewConfiguration
import android.view.WindowManager
import androidx.activity.compose.setContent
import androidx.appcompat.app.AppCompatActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.lifecycleScope
import java.io.File
import java.io.FileInputStream
import java.io.IOException
import java.util.Locale
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlin.math.hypot
import kotlinx.coroutines.launch

/** Cuts an H.264 byte stream into whole pictures: one ends where the next begins. */
class Pictures(private val onPicture: (ByteArray, Int) -> Unit) {
    private var buf = ByteArray(1 shl 18)
    private var size = 0
    private var at = 0
    private var hasSlice = false

    fun add(data: ByteArray, n: Int) {
        if (size + n > buf.size) buf = buf.copyOf(maxOf(buf.size * 2, size + n))
        data.copyInto(buf, size, 0, n)
        size += n
        // A start code, the unit's type, and the first bit of a slice (set: a new picture).
        while (at + 4 < size) {
            if (buf[at] != ZERO || buf[at + 1] != ZERO || buf[at + 2] != ONE) { at++; continue }
            val type = buf[at + 3].toInt() and 31
            val slice = type == 1 || type == 5
            if (hasSlice && (type in 6..9 || slice && buf[at + 4] < 0)) {
                val end = if (at > 0 && buf[at - 1] == ZERO) at - 1 else at
                onPicture(buf, end)
                buf.copyInto(buf, 0, end, size)
                size -= end
                at -= end
                hasSlice = false
            }
            hasSlice = hasSlice || slice
            at += 3
        }
    }

    private companion object {
        const val ZERO: Byte = 0
        const val ONE: Byte = 1
    }
}

/** This phone as an extra screen of a computer (ADR-053): its picture, and touches back. */
class MonitorActivity : AppCompatActivity() {
    private var device = ""
    private var pipe: File? = null
    private var surface: Surface? = null
    private var picture by mutableStateOf<Pair<Int, Int>?>(null)
    private var error by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Look.load(this)
        device = intent.getStringExtra("device") ?: return finish()
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        WindowCompat.getInsetsController(window, window.decorView).run {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
        lifecycleScope.launch {
            Link.events.collect { line ->
                if (!line.startsWith("monitor $device ")) return@collect
                val f = fields(line)
                when {
                    f["showing"] == "true" -> picture = (f["width"]?.toIntOrNull() ?: 0).coerceAtLeast(1) to (f["height"]?.toIntOrNull() ?: 0).coerceAtLeast(1)
                    f["error"] != null -> { picture = null; error = f["error"] }
                    else -> finish()
                }
            }
        }
        setContent {
            Themed {
                Box(Modifier.fillMaxSize().background(Color.Black), contentAlignment = Alignment.Center) {
                    // Behind the text from the start: the picture needs its surface when it comes.
                    val (w, h) = picture ?: (16 to 9)
                    AndroidView({ context -> SurfaceView(context).also(::watch) }, Modifier.aspectRatio(w.toFloat() / h))
                    if (picture == null) Box(Modifier.fillMaxSize().background(Color.Black), contentAlignment = Alignment.Center) {
                        Text(error ?: stringResource(R.string.allow_on_computer), color = Color.White, fontSize = 16.sp, textAlign = TextAlign.Center, modifier = Modifier.padding(32.dp))
                    }
                }
            }
        }
    }

    private fun watch(view: SurfaceView) {
        view.holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(holder: SurfaceHolder) { surface = holder.surface; begin(holder.surface) }
            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {}
            override fun surfaceDestroyed(holder: SurfaceHolder) { surface = null; end() }
        })
        view.setOnTouchListener { v, e -> touch(v, e); true }
    }

    private fun begin(surface: Surface) {
        picture = null
        error = null
        // A new pipe each time: a late end of the last stream cannot reach this one.
        val file = File(cacheDir, "monitor-${System.nanoTime()}.h264")
        if (runCatching { Os.mkfifo(file.path, "600".toInt(8)) }.isFailure) return finish()
        pipe = file
        thread(name = "Monitor") {
            try {
                FileInputStream(file).use { play(it, surface) }
            } catch (_: IOException) {
            } catch (_: IllegalStateException) {
                // The decoder gave up, or the surface went.
            }
            file.delete()
            runOnUiThread { if (pipe == file && error == null) finish() }
        }
        Link.send("monitor $device start ${file.path}")
    }

    private fun end() {
        val file = pipe ?: return
        pipe = null
        Link.send("monitor $device stop")
        // Nothing may have come: opening the other end lets the reader go.
        runCatching { Os.close(Os.open(file.path, OsConstants.O_WRONLY or OsConstants.O_NONBLOCK, 0)) }
    }

    private fun play(input: FileInputStream, surface: Surface) {
        val buf = ByteArray(1 shl 16)
        // Waits for the picture to start, so its size is known.
        var n = input.read(buf)
        if (n < 0) return
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, picture?.first ?: 1920, picture?.second ?: 1080)
        if (Build.VERSION.SDK_INT >= 30) format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        val free = LinkedBlockingQueue<Int>()
        val callbacks = HandlerThread("MonitorDecoder").apply { start() }
        val codec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        try {
            codec.setCallback(object : MediaCodec.Callback() {
                override fun onInputBufferAvailable(c: MediaCodec, i: Int) { free.add(i) }
                override fun onOutputBufferAvailable(c: MediaCodec, i: Int, info: MediaCodec.BufferInfo) {
                    runCatching { c.releaseOutputBuffer(i, true) }
                }
                override fun onError(c: MediaCodec, e: MediaCodec.CodecException) { free.add(-1) }
                override fun onOutputFormatChanged(c: MediaCodec, f: MediaFormat) {}
            }, Handler(callbacks.looper))
            codec.configure(format, surface, null, 0)
            codec.start()
            val pictures = Pictures { data, size ->
                val i = free.poll(2, TimeUnit.SECONDS) ?: -1
                val to = if (i < 0) null else codec.getInputBuffer(i)
                if (to == null || size > to.capacity()) throw IOException("decoder")
                to.clear()
                to.put(data, 0, size)
                codec.queueInputBuffer(i, 0, size, System.nanoTime() / 1000, 0)
            }
            while (n >= 0) {
                pictures.add(buf, n)
                n = input.read(buf)
            }
        } finally {
            codec.release()
            callbacks.quitSafely()
        }
    }

    /** The finger is down but not told yet: a second one makes it a scroll instead of a click. */
    private var waiting = false
    private var pressed = false
    private var scrolling = false
    private var from = 0f to 0f

    /** One finger is the mouse: a tap clicks, a move drags. Two fingers scroll. */
    private fun touch(view: View, e: MotionEvent) {
        val (w, h) = view.width.toFloat() to view.height.toFloat()
        if (picture == null || w == 0f || h == 0f) return
        fun send(what: String, x: Float, y: Float) = Link.send(String.format(Locale.ROOT, "monitor-touch %s %s %.5f %.5f", device, what, x, y))
        fun at(what: String, p: Pair<Float, Float>) = send(what, (p.first / w).coerceIn(0f, 1f), (p.second / h).coerceIn(0f, 1f))
        val press = Runnable { if (waiting) { waiting = false; pressed = true; at("down", from) } }
        val here = e.x to e.y
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                waiting = true; pressed = false; scrolling = false; from = here
                view.postDelayed(press, 150)
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (waiting) { waiting = false; scrolling = true }
                if (scrolling) from = middle(e)
            }
            MotionEvent.ACTION_MOVE -> {
                if (waiting && hypot(here.first - from.first, here.second - from.second) > ViewConfiguration.get(this).scaledTouchSlop) press.run()
                if (pressed) at("move", here)
                if (scrolling && e.pointerCount > 1) {
                    val m = middle(e)
                    send("scroll", ((m.first - from.first) / w).coerceIn(-1f, 1f), ((m.second - from.second) / h).coerceIn(-1f, 1f))
                    from = m
                }
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                if (e.actionMasked == MotionEvent.ACTION_UP) press.run()
                if (pressed) at("up", here)
                waiting = false; pressed = false; scrolling = false
            }
        }
    }

    private fun middle(e: MotionEvent) = (e.getX(0) + e.getX(1)) / 2 to (e.getY(0) + e.getY(1)) / 2
}
