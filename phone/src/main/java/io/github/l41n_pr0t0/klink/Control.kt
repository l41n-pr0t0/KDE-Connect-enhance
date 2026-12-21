package io.github.l41n_pr0t0.klink

import android.content.Context
import androidx.activity.ComponentActivity
import androidx.compose.runtime.Composable

/**
 * Phase 3 (ADR-044): Remote input, Type and send, Presentation, Drawing tablet, Game controller, TV remote, Run command with biometrics.
 * Owned by this phase: this file and any new file named Control*.kt. Hooks: [start] and [stop] run in
 * KlinkService, [onLine] gets every core event line, [Tiles] draws on the device screen, and
 * [ControlActivity] is declared in the manifest for a full screen.
 */
object Control {
    fun start(context: Context) {}
    fun onLine(line: String) {}
    fun stop() {}
    @Composable fun Tiles(d: Device) {}
}

class ControlActivity : ComponentActivity()
