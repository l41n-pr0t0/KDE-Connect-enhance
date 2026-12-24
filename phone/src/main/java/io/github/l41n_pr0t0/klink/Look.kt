package io.github.l41n_pr0t0.klink

import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.unit.TextUnit
import android.view.View
import androidx.compose.ui.res.stringResource
import android.app.Activity
import android.content.ComponentName
import android.content.Context
import androidx.annotation.StringRes
import android.content.pm.PackageManager
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.draw.scale
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.edit
import androidx.core.view.WindowCompat

/**
 * The look chosen in Settings (ADR-037, ADR-046): theme, accent colour and app icon. The colours
 * below are read while drawing, so a change in Settings redraws every open screen.
 */
object Look {
    enum class Theme(@param:StringRes val label: Int) {
        System(R.string.theme_system), Light(R.string.theme_light), Dark(R.string.theme_dark), Black(R.string.theme_black)
    }

    /** Name, light shade (dark screens), mid shade (light screens): the K colours of the logo sheet. */
    val presets = listOf(
        Triple("Barbie Pink", 0xFFFF66B3, 0xFFE0218A),
        Triple("Moss", 0xFF7FCB8A, 0xFF4E9A5C),
        Triple("Rose", 0xFFF0899F, 0xFFC2526B),
        Triple("Blue", 0xFF7DB8E8, 0xFF4A86C0),
        Triple("Lavender", 0xFFC4B5F5, 0xFF8E78D9),
    )

    /** What a preset is called on screen; its name above is the saved key. */
    @Composable
    fun presetLabel(name: String): String = when (name) {
        "Barbie Pink" -> stringResource(R.string.colour_pink)
        "Moss" -> stringResource(R.string.colour_moss)
        "Rose" -> stringResource(R.string.colour_rose)
        "Blue" -> stringResource(R.string.colour_blue)
        "Lavender" -> stringResource(R.string.colour_lavender)
        else -> name
    }

    var theme by mutableStateOf(Theme.Black)

    /** A preset's name, or "#RRGGBB" for a colour of the user's own. */
    var accent by mutableStateOf(presets[0].first)
    var icon by mutableStateOf(AppIcon.K)
    internal var systemDark by mutableStateOf(true)
    private var loaded = false

    val dark: Boolean get() = when (theme) { Theme.Light -> false; Theme.System -> systemDark; else -> true }

    fun load(context: Context) {
        Opt.load(context)
        if (loaded) return
        loaded = true
        val p = prefs(context)
        theme = Theme.entries.firstOrNull { it.name == p.getString("theme", null) } ?: Theme.Black
        accent = p.getString("accent", null) ?: presets[0].first
        icon = AppIcon.entries.firstOrNull { it.name == p.getString("icon", null) } ?: AppIcon.K
    }

    fun save(context: Context) = prefs(context).edit {
        putString("theme", theme.name); putString("accent", accent); putString("icon", icon.name)
    }

    fun accentColor(value: String = accent, onDark: Boolean = dark): Color {
        if (value.startsWith("#")) return runCatching { Color(android.graphics.Color.parseColor(value)) }.getOrDefault(Color(presets[0].third))
        val p = presets.firstOrNull { it.first == value } ?: presets[0]
        return Color(if (onDark) p.second else p.third)
    }

    fun prefs(context: Context) = context.getSharedPreferences("look", Context.MODE_PRIVATE)
}

/** One launcher entry per icon (activity-alias in the manifest); the chosen one is the only one enabled. */
enum class AppIcon(@param:StringRes val label: Int, val icon: Int, val foreground: Int, val color: Long) {
    K(R.string.icon_k_pink, R.drawable.rc_icon_k, R.drawable.rc_fg_k, 0xFFE0218A),
    K_MOSS(R.string.icon_k_moss, R.drawable.rc_icon_k_moss, R.drawable.rc_fg_k_moss, 0xFF4E9A5C),
    K_ROSE(R.string.icon_k_rose, R.drawable.rc_icon_k_rose, R.drawable.rc_fg_k_rose, 0xFFC2526B),
    K_BLUE(R.string.icon_k_blue, R.drawable.rc_icon_k_blue, R.drawable.rc_fg_k_blue, 0xFF4A86C0),
    K_LAVENDER(R.string.icon_k_lavender, R.drawable.rc_icon_k_lavender, R.drawable.rc_fg_k_lavender, 0xFF8E78D9),
    C(R.string.icon_c_grey, R.drawable.rc_icon_c, R.drawable.rc_fg_c, 0xFFB8B8BD),
    C_MOSS(R.string.icon_c_moss, R.drawable.rc_icon_c_moss, R.drawable.rc_fg_c_moss, 0xFF4E9A5C),
    C_ROSE(R.string.icon_c_rose, R.drawable.rc_icon_c_rose, R.drawable.rc_fg_c_rose, 0xFFC2526B),
    C_BLUE(R.string.icon_c_blue, R.drawable.rc_icon_c_blue, R.drawable.rc_fg_c_blue, 0xFF4A86C0);

    fun select(context: Context) {
        val pm = context.packageManager
        // The new entry first, so the launcher is never left without one. Android closes the
        // app's windows when the entry they were opened from is switched off.
        for (i in listOf(this) + entries.filter { it != this }) {
            pm.setComponentEnabledSetting(
                ComponentName(context.packageName, "${context.packageName}.Icon_${i.name}"),
                if (i == this) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                PackageManager.DONT_KILL_APP,
            )
        }
        Look.icon = this
        Look.save(context)
    }
}

private class Palette(val bg: Long, val surface: Long, val raised: Long, val line: Long, val fg: Long, val muted: Long)

private val BLACK = Palette(0xFF000000, 0xFF141417, 0xFF202024, 0xFF2C2C32, 0xFFF5F5F7, 0xFFA1A1AA)
private val DARK = Palette(0xFF16161A, 0xFF1E1E23, 0xFF26262C, 0xFF2E2E35, 0xFFF5F5F7, 0xFFA1A1AA)
private val LIGHT = Palette(0xFFFFFFFF, 0xFFF3F3F5, 0xFFE8E8EC, 0xFFE0E0E5, 0xFF0B0B0C, 0xFF6B6B73)

private val palette: Palette get() = when {
    !Look.dark -> LIGHT
    Look.theme == Look.Theme.Black -> BLACK
    else -> DARK
}

internal val Bg: Color get() = Color(palette.bg)
internal val Surface: Color get() = Color(palette.surface)
internal val Raised: Color get() = Color(palette.raised)
internal val Line: Color get() = Color(palette.line)
internal val Fg: Color get() = Color(palette.fg)
internal val Muted: Color get() = Color(palette.muted)
internal val Accent: Color get() = Look.accentColor()

/** Every screen's root: the theme's background, system bar icons to match, inside the safe area. */
@Composable
fun Themed(controls: Boolean = false, content: @Composable BoxScope.() -> Unit) {
    val system = isSystemInDarkTheme()
    val view = LocalView.current
    val dark = Look.dark
    val bg = Bg
    SideEffect {
        Look.systemDark = system
        (view.context as? Activity)?.window?.let {
            WindowCompat.getInsetsController(it, view).apply { isAppearanceLightStatusBars = !dark; isAppearanceLightNavigationBars = !dark }
            it.decorView.setBackgroundColor(bg.toArgb())
            // The theme's own bar backgrounds would stay dark in the Light theme.
            @Suppress("DEPRECATION") run { it.navigationBarColor = android.graphics.Color.TRANSPARENT; it.statusBarColor = android.graphics.Color.TRANSPARENT }
            if (android.os.Build.VERSION.SDK_INT >= 29) it.isNavigationBarContrastEnforced = false
        }
    }
    // [controls]: a mouse, gamepad or player keeps its left and right in Hebrew and Urdu too.
    CompositionLocalProvider(LocalLayoutDirection provides if (controls) LayoutDirection.Ltr else LocalLayoutDirection.current) {
        Box(Modifier.fillMaxSize().background(Bg).safeDrawingPadding(), content = content)
    }
}

// ---- shared parts ------------------------------------------------------------------------------

/** A line icon: SVG path data on a 24-unit grid, as in the mock-ups. */
@Composable
fun Glyph(path: String, color: Color = Fg, size: Dp = 22.dp, modifier: Modifier = Modifier, fill: String? = null, fillColor: Color = color) {
    val parsed = PathParser().parsePathString(path).toPath()
    val filled = fill?.let { PathParser().parsePathString(it).toPath() }
    // Back and forward arrows follow the reading direction.
    val flip = LocalLayoutDirection.current == LayoutDirection.Rtl && (path == Icons.BACK || path == Icons.CHEVRON)
    Canvas(modifier.size(size).scale(if (flip) -1f else 1f, 1f)) {
        scale(this.size.width / 24f, pivot = androidx.compose.ui.geometry.Offset.Zero) {
            filled?.let { drawPath(it, fillColor) }
            drawPath(parsed, color, style = Stroke(width = 1.8f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

/** Each paired device's icon and colour, picked from its ⋮ menu on home. */
object DeviceLook {
    /** Saved key, shape, name on screen. */
    val icons = listOf(
        Triple("Computer", Icons.COMPUTER, R.string.device_computer),
        Triple("Laptop", "M4 5h16v10H4zM2 19h20", R.string.device_laptop),
        Triple("Tablet", "M5 3h14v18H5zM11 18h2", R.string.device_tablet),
        Triple("Phone", Icons.PHONE_SOUND, R.string.device_phone),
        Triple("TV", Icons.TV, R.string.device_tv),
    )
    /** id → "icon name|colour", colour is a preset name or "" for the text colour. */
    private val looks = mutableStateMapOf<String, String>()
    private var loaded = false

    private fun prefs(context: Context) = context.getSharedPreferences("device_look", Context.MODE_PRIVATE)

    fun load(context: Context) {
        if (loaded) return
        loaded = true
        prefs(context).all.forEach { (k, v) -> if (v is String) looks[k] = v }
    }

    fun icon(id: String): String = looks[id]?.substringBefore('|')?.let { n -> icons.firstOrNull { it.first == n }?.second } ?: Icons.COMPUTER
    fun colorName(id: String): String = looks[id]?.substringAfter('|', "") ?: ""
    @Composable fun color(id: String): Color = colorName(id).let { if (it.isEmpty()) Fg else Look.accentColor(it) }

    fun set(context: Context, id: String, icon: String? = null, color: String? = null) {
        val name = icon ?: looks[id]?.substringBefore('|') ?: icons[0].first
        val v = "$name|${color ?: colorName(id)}"
        looks[id] = v
        prefs(context).edit { putString(id, v) }
    }
}

object Icons {
    const val BACK = "M15 18l-6-6 6-6"
    const val MORE = "M12 5h0M12 12h0M12 19h0"
    const val GEAR = "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"
    const val CHEVRON = "M9 6l6 6-6 6"
    const val COMPUTER = "M3 5h18v11H3zM8 20h8M12 16v4"
    const val UP_ARROW = "M12 19V5M5 12l7-7 7 7"
    const val PLUS = "M12 5v14M5 12h14"
    const val CLOSE = "M6 6l12 12M18 6L6 18"
    const val CHECK = "M5 12.5l4.5 4.5L19 7"
    const val REFRESH = "M20 12a8 8 0 1 1-2.3-5.7M20 4v5h-5"
    const val INPUT = "M12 3v4M12 17v4M3 12h4M17 12h4"
    const val PEN = "M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"
    const val SLIDES = "M3 4h18v12H3zM9 20h6M12 16v4"
    const val CLIPBOARD = "M9 2h6v4H9zM9 4H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V6a2 2 0 0 0-2-2h-2"
    const val COPY = "M9 9h11v12H9zM5 15H4V3h11v2"
    const val MONITOR = "M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM8 21h8m-4-4v4"
    const val MIRROR = "M3 4h13v10H3zM17 8h4v12h-4zM7 18h6"
    const val BELL = "M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9M13.7 21a2 2 0 0 1-3.4 0"
    const val MUSIC = "M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zM21 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z"
    const val GAMEPAD = "M6 11h4M8 9v4M15 12h0M18 10h0M7 6h10a5 5 0 0 1 5 5v1a5 5 0 0 1-9 3h-2a5 5 0 0 1-9-3v-1a5 5 0 0 1 5-5z"
    const val TV = "M3 7h18v12H3zM8 3l4 4 4-4"
    const val TERMINAL = "M4 17l6-6-6-6M12 19h8"
    const val CAMERA = "M3 8h4l2-3h6l2 3h4v12H3zM12 17a4 4 0 1 0 0-8 4 4 0 0 0 0 8z"
    const val SPEAKER = "M4 9h4l5-4v14l-5-4H4zM17 9a4 4 0 0 1 0 6M19.5 6.5a8 8 0 0 1 0 11"
    const val PHONE_SOUND = "M7 2h10v20H7zM11 18h2"
    const val STOP = "M6 6h12v12H6z"
    const val FULLSCREEN = "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"
    const val PREVIOUS = "M15 19l-7-7 7-7"
    const val NEXT = "M9 5l7 7-7 7"
    const val POINTER = "M12 9.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5zM12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16z"
    const val KEYBOARD = "M2 6h20v12H2zM6 10h0M10 10h0M14 10h0M18 10h0M7 14h10"
    const val TYPE_SEND = "M4 6h16M4 12h10M4 18h7M17 15l4 3-4 3"
    const val FILE = "M14 3H6v18h12V7zM14 3v4h4"
    const val FOLDER = "M3 6a2 2 0 0 1 2-2h4l2 3h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"
    const val SYNC = "M3 6a2 2 0 0 1 2-2h4l2 3h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM9 15l-2-2 2-2M7 13h9M14 17l2-2"
    const val HISTORY = "M4 12a8 8 0 1 0 2.3-5.7M4 4v5h5M12 8v4l3 2"
    const val MEDIA = "M3 5h18v14H3zM3 15l5-5 4 4 3-3 6 6"
    const val HAND = "M18 11V6a2 2 0 0 0-4 0M14 10V4a2 2 0 0 0-4 0v2M10 10.5V6a2 2 0 0 0-4 0v8a8 8 0 0 0 16 0v-2a2 2 0 1 0-4 0"
    const val DROP = "M12 3c3 4 6 7.5 6 11a6 6 0 0 1-12 0c0-3.5 3-7 6-11z"
    const val UP = "M6 15l6-6 6 6"
    const val DOWN = "M6 9l6 6 6-6"
    const val LEFT = "M15 6l-6 6 6 6"
    const val RIGHT = "M9 6l6 6-6 6"
    const val TV_BACK = "M9 14L4 9l5-5M4 9h11a5 5 0 0 1 0 10h-3"
    const val HOME = "M3 11l9-7 9 7M5 10v10h14V10"
    const val MIC = "M12 3a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3zM19 11a7 7 0 0 1-14 0M12 18v3"
    const val LOCK = "M5 11h14v10H5zM8 11V7a4 4 0 0 1 8 0v4"
    const val UNLOCKED = "M5 11h14v10H5zM7 11V7a5 5 0 0 1 9.9-1"
    const val PLAY = "M7 4l13 8-13 8z"
    const val SLIDERS = "M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0"
}

/** What a screen reader says for this. */
fun Modifier.describe(text: String) = semantics { contentDescription = text }

/** The top bar of a feature screen: back, a small title, then [actions]. */
@Composable
fun TopBar(title: String, onBack: () -> Unit, actions: @Composable RowScope.() -> Unit = {}) {
    Row(Modifier.fillMaxWidth().height(64.dp).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(Icons.BACK, stringResource(R.string.back), onBack)
        Text(title, color = Fg, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
        actions()
    }
}

@Composable
fun IconButton(path: String, label: String, onClick: () -> Unit, color: Color = Fg) {
    Box(
        Modifier.size(48.dp).clip(RoundedCornerShape(24.dp)).clickable(onClick = onClick).describe(label),
        contentAlignment = Alignment.Center,
    ) { Glyph(path, color) }
}

/** The filled white (black in the light theme) button for a screen's main action. */
@Composable
fun Primary(text: String, modifier: Modifier = Modifier, icon: String? = null, height: Dp = 56.dp, onClick: () -> Unit) {
    Row(
        modifier.height(height).clip(RoundedCornerShape(18.dp)).background(Fg).clickable(onClick = onClick).padding(horizontal = 20.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
    ) {
        icon?.let { Glyph(it, Bg) }
        Text(text, color = Bg, fontWeight = FontWeight.Bold, maxLines = lines(text), autoSize = TextAutoSize.StepBased(minFontSize = 10.sp, maxFontSize = 16.sp))
    }
}

/** Two lines for a label of several words; one word shrinks instead of breaking in the middle. */
internal fun lines(label: String) = if (' ' in label) 2 else 1

/** A bordered button on the surface colour. */
@Composable
fun Secondary(text: String, modifier: Modifier = Modifier, icon: String? = null, height: Dp = 52.dp, onClick: () -> Unit) {
    Row(
        modifier.height(height).clip(RoundedCornerShape(16.dp)).background(Surface).border(1.dp, Line, RoundedCornerShape(16.dp))
            .clickable(onClick = onClick).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    ) {
        icon?.let { Glyph(it, Fg, 20.dp) }
        Text(text, color = Fg, fontWeight = FontWeight.SemiBold, maxLines = lines(text), autoSize = TextAutoSize.StepBased(minFontSize = 10.sp, maxFontSize = 15.sp))
    }
}

/** An on/off switch in the accent colour. */
@Composable
fun Toggle(on: Boolean, onChange: (Boolean) -> Unit) = ToggleMark(on, Modifier.clickable { onChange(!on) })

/** How [Toggle] looks, for a row that is itself the switch. */
@Composable
internal fun ToggleMark(on: Boolean, modifier: Modifier = Modifier) {
    Row(
        Modifier.size(52.dp, 32.dp).clip(RoundedCornerShape(16.dp)).background(if (on) Accent else Raised)
            .then(modifier).padding(4.dp),
        horizontalArrangement = if (on) Arrangement.End else Arrangement.Start,
    ) { Box(Modifier.size(24.dp).clip(RoundedCornerShape(12.dp)).background(if (on) Color.White else Muted)) }
}

/** Letter spacing for translated text; none in right-to-left languages, as it pulls joined Arabic letters apart. */
@Composable
internal fun spacing(size: TextUnit): TextUnit = if (LocalConfiguration.current.layoutDirection == View.LAYOUT_DIRECTION_RTL) 0.sp else size
