package com.markleaf.app.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import com.markleaf.app.editor.StyleAssets
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MarkLeafColorsTest {
    private fun contrast(a: Color, b: Color): Float {
        val x = a.luminance() + .05f
        val y = b.luminance() + .05f
        return maxOf(x, y) / minOf(x, y)
    }

    @Test fun shellFollowsPaperEvenWithNeutralSecondarySurface() {
        val colors = markLeafColors(StyleAssets.ColorTheme("test", "Paper", false,
            StyleAssets.previewColors("--bg-primary:#DEF8F0; --bg-secondary:#FCFCFD; --text-primary:#000000;")), true)
        assertTrue(colors.surface.green > colors.surface.red)
        assertEquals(Color.Black, colors.onSurface)
    }

    @Test fun missingOrLowContrastTokensStayReadable() {
        for (dark in listOf(false, true)) {
            val gray = 0xff777777.toInt()
            for (tokens in listOf(emptyMap(), mapOf("bg-primary" to gray, "theme-light" to gray,
                "text-secondary" to gray, "text-primary" to gray, "bg-selected" to gray))) {
                val colors = markLeafColors(StyleAssets.ColorTheme("test", "Test", dark, tokens), !dark)
                assertTrue(contrast(colors.onSurface, colors.surface) >= 4.5f)
                assertTrue(contrast(colors.onSurfaceVariant, colors.surface) >= 4.5f)
                assertTrue(contrast(colors.primary, colors.surface) >= 4.5f)
                assertTrue(contrast(colors.onPrimary, colors.primary) >= 4.5f)
                assertTrue(contrast(colors.onSecondaryContainer, colors.secondaryContainer) >= 4.5f)
            }
        }
    }
}
