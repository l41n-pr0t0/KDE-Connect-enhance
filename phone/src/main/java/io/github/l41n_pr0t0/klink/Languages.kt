package io.github.l41n_pr0t0.klink

import android.content.Context
import android.icu.text.LocaleDisplayNames
import android.icu.util.ULocale
import androidx.appcompat.app.AppCompatDelegate
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import androidx.core.os.LocaleListCompat
import java.text.Collator
import java.util.Locale

/**
 * The app's language: Android's own per-app setting on 13 and later, AppCompat's copy of it
 * below. Null is the system's language; a language without a translation falls back to English.
 */
object Languages {
    /** One per res/values-* folder (TextsTest checks), plus English. */
    val tags = listOf(
        "en", "ar", "as", "bn", "de", "es", "fr", "gu", "he", "hi", "id", "it", "ja", "kn", "ko", "ml", "mr", "nl", "or", "pa",
        "pt-BR", "pt-PT", "ru", "ta", "te", "ur", "zh-Hans",
    )

    /** The language's own name for itself. */
    fun name(tag: String): String = Locale.forLanguageTag(tag).let { l ->
        LocaleDisplayNames.getInstance(ULocale.forLocale(l), LocaleDisplayNames.DialectHandling.DIALECT_NAMES).localeDisplayName(l).replaceFirstChar { it.titlecase(l) }
    }

    val sorted: List<String> by lazy { tags.sortedWith(compareBy(Collator.getInstance(Locale.ROOT), ::name)) }

    fun chosen(): String? {
        val now = AppCompatDelegate.getApplicationLocales()[0] ?: return null
        // As Locale, since Android writes Hebrew and Indonesian in two ways (he or iw, id or in).
        return tags.firstOrNull { Locale.forLanguageTag(it) == now } ?: tags.firstOrNull { Locale.forLanguageTag(it).language == now.language }
    }

    fun choose(tag: String?) = AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags(tag.orEmpty()))

    /** Asked once, on a new install; an update keeps what is set. */
    fun unasked(context: Context): Boolean {
        if (Look.prefs(context).getBoolean("language_asked", false)) return false
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        return info.firstInstallTime >= info.lastUpdateTime // later for a second Android user
    }

    fun asked(context: Context) = Look.prefs(context).edit { putBoolean("language_asked", true) }
}

/** This context with the app's language, for text made outside an activity (needed before Android 13). */
internal fun Context.localized(): Context = ContextCompat.getContextForLanguage(this)

@Composable
internal fun LanguageRows() {
    val chosen = Languages.chosen()
    for (tag in remember { listOf(null) + Languages.sorted }) {
        val on = tag == chosen
        HorizontalDivider(color = Line, thickness = 1.dp)
        Row(
            Modifier.fillMaxWidth().heightIn(min = 56.dp).semantics { selected = on }.clickable { Languages.choose(tag) }.padding(horizontal = 20.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(tag?.let(Languages::name) ?: stringResource(R.string.system_default), color = Fg, fontSize = 16.sp,
                fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
            if (on) Glyph(Icons.CHECK, Accent)
        }
    }
    HorizontalDivider(color = Line, thickness = 1.dp)
}

/** The first start's only question. */
@Composable
internal fun FirstLanguage(onDone: () -> Unit) = Column(Modifier.fillMaxSize()) {
    Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
        Text(stringResource(R.string.language), color = Fg, fontSize = 40.sp, fontWeight = FontWeight.Bold, lineHeight = 48.sp,
            modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 40.dp, bottom = 12.dp))
        LanguageRows()
    }
    Primary(stringResource(R.string.done), Modifier.fillMaxWidth().padding(20.dp), onClick = onDone)
}
