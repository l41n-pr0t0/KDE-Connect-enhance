package io.github.l41n_pr0t0.klink

import java.io.File
import java.util.Locale
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element

class TextsTest {
    /** Text name → its placeholders. */
    private fun texts(file: File): Map<String, List<String>> {
        val root = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(file).documentElement
        fun all(tag: String) = root.getElementsByTagName(tag).let { l -> (0 until l.length).map { l.item(it) as Element } }
        fun holes(e: Element) = Regex("%\\d\\$[sd]").findAll(e.textContent).map { it.value }.sorted().toList()
        // Languages have different quantities, but each one shows the same values.
        val items = all("item").groupBy { (it.parentNode as Element).getAttribute("name") }
            .mapValues { (_, forms) -> forms.map(::holes).distinct().flatten() }
        return all("string").associate { it.getAttribute("name") to holes(it) } + items
    }

    @Test
    fun everyLanguageHasEveryText() {
        val english = texts(File("src/main/res/values/strings.xml"))
        val others = File("src/main/res").listFiles { f -> f.name.startsWith("values-") }!!.map { File(it, "strings.xml") }.filter { it.exists() }
        assertTrue(others.isNotEmpty())
        for (f in others) assertEquals(f.path, english, texts(f))
    }

    /** Settings offers exactly the languages there are texts for. */
    @Test
    fun everyLanguageIsOffered() {
        val folders = File("src/main/res").listFiles { f -> File(f, "strings.xml").exists() }!!.map { it.name.removePrefix("values").removePrefix("-") }
        val tags = folders.map { if (it.isEmpty()) "en" else it.removePrefix("b+").replace("+", "-").replace("-r", "-") }
        assertEquals(tags.map(Locale::forLanguageTag).toSet(), Languages.tags.map(Locale::forLanguageTag).toSet())
    }

    /** The core's failure codes and the app's messages for them are the same set. */
    @Test
    fun everyFailureHasAMessage() {
        val rust = File("../desktop/klink/src/failure.rs").readText().substringAfter("CODES: &[&str] = &[").substringBefore("];")
        assertEquals(Regex("\"([a-z-]+)\"").findAll(rust).map { it.groupValues[1] }.toSet(), FAILURES.keys)
    }
}
