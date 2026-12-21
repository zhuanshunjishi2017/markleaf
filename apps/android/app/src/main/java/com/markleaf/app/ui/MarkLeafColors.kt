package com.markleaf.app.ui

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import com.markleaf.app.editor.StyleAssets

private fun Color.contrast(other: Color): Float {
    val a = luminance() + .05f
    val b = other.luminance() + .05f
    return maxOf(a, b) / minOf(a, b)
}

private fun Color.ink(): Color = if (contrast(Color.White) > contrast(Color.Black)) Color.White else Color.Black

/** Keep Material component states and geometry, deriving surfaces from the active document. */
internal fun markLeafColors(theme: StyleAssets.ColorTheme?, systemDark: Boolean): ColorScheme {
    if (theme == null) return if (systemDark) darkColorScheme() else lightColorScheme()
    val palette = theme.preview
    fun token(key: String) = palette[key]?.let { Color(it) }
    val page = token("bg-primary") ?: if (theme.isDark) Color(0xff161616) else Color.White
    val dark = page.luminance() < .18f
    val base = if (dark) darkColorScheme() else lightColorScheme()
    val fallback = page.ink()
    val surface = token("bg-secondary")?.takeIf { it.contrast(fallback) >= 4.5f }
        ?.let { lerp(it, page, .55f) }?.takeIf { it.contrast(fallback) >= 4.5f } ?: page
    fun readable(color: Color): Color {
        for (step in 0..20) {
            val candidate = lerp(color, fallback, step / 20f)
            if (candidate.contrast(page) >= 4.5f && candidate.contrast(surface) >= 4.5f) return candidate
        }
        return fallback
    }
    val text = readable(token("text-primary") ?: fallback)
    val muted = readable(token("text-secondary") ?: lerp(text, surface, .3f))
    val accent = readable(token("theme-light") ?: token("icon") ?: text)
    val selected = token("bg-selected") ?: lerp(surface, accent, .16f)
    val selectedInk = text.takeIf { it.contrast(selected) >= 4.5f } ?: selected.ink()
    return base.copy(
        background = surface, onBackground = text, surface = surface, onSurface = text,
        surfaceVariant = selected, onSurfaceVariant = muted, surfaceTint = Color.Transparent,
        surfaceContainerLowest = page, surfaceContainerLow = page, surfaceContainer = surface,
        surfaceContainerHigh = lerp(surface, text, .035f), surfaceContainerHighest = selected,
        surfaceBright = if (dark) surface else page, surfaceDim = if (dark) page else surface,
        primary = accent, onPrimary = accent.ink(), secondary = accent, onSecondary = accent.ink(),
        tertiary = accent, onTertiary = accent.ink(),
        primaryContainer = selected, onPrimaryContainer = selectedInk,
        secondaryContainer = selected, onSecondaryContainer = selectedInk,
        tertiaryContainer = selected, onTertiaryContainer = selectedInk,
        outline = muted, outlineVariant = lerp(surface, text, .2f),
        inverseSurface = text, inverseOnSurface = surface, inversePrimary = surface,
    )
}
