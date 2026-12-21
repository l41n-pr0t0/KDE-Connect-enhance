package io.github.l41n_pr0t0.klink

import android.content.Context
import androidx.activity.ComponentActivity
import androidx.compose.runtime.Composable

/**
 * Phase 5 (ADR-044): media screen with lyrics, volume, sound either way, mirroring setup (Wireless debugging), USB actions.
 * Owned by this phase: this file and any new file named MediaScreen*.kt. Hooks: [start] and [stop] run in
 * KlinkService, [onLine] gets every core event line, [Tiles] draws on the device screen, and
 * [MediaScreenActivity] is declared in the manifest for a full screen.
 */
object MediaScreen {
    fun start(context: Context) {}
    fun onLine(line: String) {}
    fun stop() {}
    @Composable fun Tiles(d: Device) {}
}

class MediaScreenActivity : ComponentActivity()
