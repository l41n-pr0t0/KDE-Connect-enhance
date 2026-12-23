package io.github.l41n_pr0t0.klink

import androidx.compose.ui.res.stringResource
import android.os.Bundle
import androidx.appcompat.app.AppCompatActivity
import androidx.activity.compose.setContent
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Find my phone: shown over the lock screen while the phone rings. */
class FindActivity : AppCompatActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Look.load(this)
        setShowWhenLocked(true)
        setTurnScreenOn(true)
        val name = intent.getStringExtra("name")?.ifBlank { null } ?: getString(R.string.your_computer)
        setContent {
            Themed {
                LaunchedEffect(Unit) { Everyday.ringing.collect { if (!it) finish() } }
                val t by rememberInfiniteTransition(label = "ring").animateFloat(
                    0f, 1f, infiniteRepeatable(tween(2000, easing = LinearEasing)), label = "t",
                )
                Column(Modifier.fillMaxSize().padding(start = 24.dp, end = 24.dp, top = 72.dp, bottom = 32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(stringResource(R.string.looking_for_phone, name), color = Fg, fontSize = 34.sp, fontWeight = FontWeight.Bold,
                        lineHeight = 39.sp, letterSpacing = spacing((-0.5).sp), textAlign = TextAlign.Center)
                    Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                        Box(Modifier.size(260.dp).border(1.dp, Accent.copy(alpha = 0.2f), CircleShape))
                        Box(Modifier.size(200.dp).scale(0.6f + t).alpha(0.9f * (1 - t)).border(2.dp, Accent, CircleShape))
                        Box(Modifier.size(120.dp).clip(CircleShape).background(Accent.copy(alpha = 0.14f)).border(1.5.dp, Accent, CircleShape),
                            contentAlignment = Alignment.Center) { Glyph(Icons.BELL, Accent, 44.dp) }
                    }
                    Primary(stringResource(R.string.found_it), Modifier.fillMaxWidth(), height = 64.dp) { Everyday.current?.stopRinging(); finish() }
                }
            }
        }
    }

    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations) finish()
    }
}
