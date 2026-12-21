package io.github.l41n_pr0t0.klink

import android.content.Context
import androidx.activity.ComponentActivity
import androidx.compose.runtime.Composable

/**
 * Phase 4 (ADR-044): SMS and contacts, calls, network signal.
 * Owned by this phase: this file and any new file named PhoneData*.kt. Hooks: [start] and [stop] run in
 * KlinkService, [onLine] gets every core event line, [Tiles] draws on the device screen, and
 * [PhoneDataActivity] is declared in the manifest for a full screen.
 */
object PhoneData {
    fun start(context: Context) {}
    fun onLine(line: String) {}
    fun stop() {}
    @Composable fun Tiles(d: Device) {}
}

class PhoneDataActivity : ComponentActivity()
