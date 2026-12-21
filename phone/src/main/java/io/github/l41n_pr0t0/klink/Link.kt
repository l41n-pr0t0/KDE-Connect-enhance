package io.github.l41n_pr0t0.klink

import android.net.LocalSocket
import android.net.LocalSocketAddress
import java.io.IOException
import java.io.OutputStream
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/**
 * The app's line to the core: commands out and event lines in over the control socket, the
 * same protocol the desktop widget speaks (`klink ctl`).
 */
object Link {
    private val lines = MutableSharedFlow<String>(extraBufferCapacity = 256)
    val events: SharedFlow<String> = lines
    private val writer = Executors.newSingleThreadExecutor()
    @Volatile private var out: OutputStream? = null

    /** Keeps a connection open, reconnecting while the core starts or restarts. */
    fun connect(scope: CoroutineScope, path: String) {
        scope.launch(Dispatchers.IO) {
            while (isActive) {
                try {
                    LocalSocket().use { s ->
                        s.connect(LocalSocketAddress(path, LocalSocketAddress.Namespace.FILESYSTEM))
                        out = s.outputStream
                        lines.tryEmit("link-up")
                        s.inputStream.bufferedReader().forEachLine { lines.tryEmit(it) }
                    }
                } catch (_: IOException) {
                }
                out = null
                delay(500)
            }
        }
    }

    fun send(command: String) {
        writer.execute {
            try {
                out?.apply { write("$command\n".toByteArray()); flush() }
            } catch (_: IOException) {
            }
        }
    }
}
