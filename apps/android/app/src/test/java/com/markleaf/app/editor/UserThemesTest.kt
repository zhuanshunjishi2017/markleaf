package com.markleaf.app.editor

import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class UserThemesTest {
    private val context = ApplicationProvider.getApplicationContext<android.content.Context>()
    private val css = "/* @name: Paper\n@mode: dark */ :root { --bg-primary: #112233; --text-primary: #ffffff; }"

    @Test fun overwriteAndReload() {
        val name = "colors-paper.css"
        val candidate = UserThemes.parse(name, css)
        assertTrue(candidate.theme.isDark)
        assertEquals("Paper", candidate.theme.name)
        StyleAssets.install(context, candidate)
        StyleAssets.install(context, UserThemes.parse(name, css.replace("112233", "556677")))
        assertEquals(1, StyleAssets.colorThemes(context).count { it.id == "colors-paper" })
        val saved = UserThemes.load(context).single { it.theme.id == "colors-paper" }
        assertEquals(0xff556677.toInt(), saved.theme.preview["bg-primary"])
        assertEquals(saved.css, StyleAssets.readColorThemeCss(context, "colors-paper"))
    }

    @Test fun rejectsInvalidInput() {
        listOf("other.css", "colors-../a.css", "colors-.css").forEach {
            assertThrows(IllegalArgumentException::class.java) { UserThemes.parse(it, css) }
        }
        assertThrows(IllegalArgumentException::class.java) {
            UserThemes.parse("colors-test.css", css.replace("#112233", "no-color"))
        }
    }

    @Test fun acceptsAllBundledPalettes() {
        context.assets.list("editor/styles")!!.filter { it.startsWith("colors-") }.forEach {
            val source = context.assets.open("editor/styles/$it").bufferedReader().use { reader -> reader.readText() }
            assertEquals(StyleAssets.previewColors(source), UserThemes.parse(it, source).theme.preview)
        }
    }
}
