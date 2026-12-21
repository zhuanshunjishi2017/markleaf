package com.markleaf.app.ui

import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.sp
import com.markleaf.app.fonts.OptionalFontStore
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.markleaf.app.L10n
import com.markleaf.app.editor.StyleAssets

@Composable
internal fun ThemeSettingsDialog(
    prefs: EditorPrefs,
    themes: List<StyleAssets.ColorTheme>,
    activeId: String,
    styles: List<Pair<String, String>>,
    missing: Map<String, List<String>>,
    onChange: (EditorPrefs) -> Unit,
    onThemesChanged: () -> Unit,
    onDismiss: () -> Unit,
) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    val grid = rememberLazyGridState()
    // 全屏 Dialog 的内容原点可能已避开状态栏，而测量高度仍包含系统栏。
    val insets = WindowInsets.safeDrawing.asPaddingValues()
    val bottomClearance = insets.calculateTopPadding() + insets.calculateBottomPadding()
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize()) {
            Column(Modifier.safeDrawingPadding().padding(bottom = bottomClearance)) {
                Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(L10n.t("主题设置"), Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                    if (tab == 0) ThemeImport(themes, onThemesChanged)
                    TextButton(onClick = onDismiss) { Text(L10n.t("关闭")) }
                }
                TabRow(selectedTabIndex = tab) {
                    listOf("颜色主题", "排版样式").forEachIndexed { index, label ->
                        Tab(selected = tab == index, onClick = { tab = index }, text = { Text(L10n.t(label)) })
                    }
                }
                if (tab == 0) {
                    val compact = LocalConfiguration.current.screenHeightDp < 520
                    val defaults = listOf(false, true).associateWith { dark ->
                        StyleAssets.resolveColorThemeId(prefs.colorTheme, true, dark,
                            prefs.defaultLightTheme, prefs.defaultDarkTheme, themes)
                    }
                    val controls: @Composable () -> Unit = {
                        Column {
                            HorizontalDivider()
                            SwitchRow(L10n.t("与操作系统同步"), prefs.followSystemTheme) {
                                onChange(prefs.copy(followSystemTheme = it))
                            }
                            for (dark in listOf(false, true)) {
                                DefaultThemeRow(
                                    label = L10n.t(if (dark) "默认深色主题" else "默认浅色主题"),
                                    options = themes.filter { it.isDark == dark },
                                    selectedId = defaults.getValue(dark),
                                ) { id ->
                                    onChange(if (dark) prefs.copy(defaultDarkTheme = id)
                                        else prefs.copy(defaultLightTheme = id))
                                }
                            }
                        }
                    }
                    LazyVerticalGrid(
                        modifier = Modifier.weight(1f),
                        columns = GridCells.Adaptive(136.dp),
                        state = grid,
                        contentPadding = PaddingValues(16.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        if (compact) item(span = { GridItemSpan(maxLineSpan) }) { controls() }
                        for (dark in listOf(false, true)) {
                            val options = themes.filter { it.isDark == dark }
                            if (options.isEmpty()) continue
                            item(span = { GridItemSpan(maxLineSpan) }) {
                                Text(L10n.t(if (dark) "深色" else "浅色"), style = MaterialTheme.typography.titleSmall)
                            }
                            val selected = if (prefs.followSystemTheme) defaults.getValue(dark) else activeId
                            items(options, key = { it.id }) { theme ->
                                ThemeCard(theme, theme.id == selected, theme.id == activeId) {
                                    onChange(when {
                                        !prefs.followSystemTheme -> prefs.copy(colorTheme = theme.id)
                                        dark -> prefs.copy(defaultDarkTheme = theme.id)
                                        else -> prefs.copy(defaultLightTheme = theme.id)
                                    })
                                }
                            }
                        }
                    }
                    if (!compact) Box(Modifier.padding(horizontal = 16.dp)) { controls() }
                } else {
                    LazyVerticalGrid(
                        columns = GridCells.Adaptive(240.dp),
                        contentPadding = PaddingValues(16.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        items(styles, key = { it.first }) { (id, name) ->
                            TypographyCard(id, L10n.t(name), prefs.styleId == id, missing[id].orEmpty()) {
                                onChange(prefs.copy(styleId = id))
                            }
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DefaultThemeRow(
    label: String,
    options: List<StyleAssets.ColorTheme>,
    selectedId: String,
    onSelect: (String) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    val current = options.firstOrNull { it.id == selectedId }
    Row(
        Modifier.fillMaxWidth().clickable(enabled = options.isNotEmpty(), role = Role.Button) {
            expanded = true
        }.heightIn(min = 48.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
        Box(Modifier.weight(1f)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(current?.let { L10n.t(it.name) } ?: "—", Modifier.weight(1f),
                    textAlign = TextAlign.End, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.primary)
                ExposedDropdownMenuDefaults.TrailingIcon(expanded)
            }
            DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
                options.forEach { theme ->
                    DropdownMenuItem(
                        text = { Text(L10n.t(theme.name)) },
                        trailingIcon = {
                            if (theme.id == selectedId) Icon(
                                androidx.compose.ui.res.painterResource(com.markleaf.app.R.drawable.ic_menu_check),
                                contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                        },
                        onClick = { expanded = false; onSelect(theme.id) },
                    )
                }
            }
        }
    }
}

@Composable
private fun ThemeCard(theme: StyleAssets.ColorTheme, selected: Boolean, active: Boolean, choose: () -> Unit) {
    val shape = MaterialTheme.shapes.medium
    val colors = MaterialTheme.colorScheme
    val palette = theme.preview
    val bg = palette["bg-primary"]?.let { Color(it) } ?: if (theme.isDark) Color.Black else Color.White
    val ink = palette["text-primary"]?.let { Color(it) } ?: if (theme.isDark) Color.White else Color.Black
    val accent = (palette["theme-light"] ?: palette["icon"])?.let { Color(it) } ?: colors.primary
    Column(
        Modifier.clip(shape).selectable(selected, role = Role.RadioButton, onClick = choose)
            .border(if (selected) 2.dp else 1.dp, if (selected) colors.primary else colors.outlineVariant, shape)
            .padding(8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Canvas(Modifier.fillMaxWidth().height(72.dp).clip(MaterialTheme.shapes.small)) {
            val w = size.width
            val h = size.height
            drawRect(bg)
            drawRect(palette["bg-secondary"]?.let { Color(it) } ?: ink.copy(alpha = .06f), size = Size(w * .28f, h))
            drawRect(accent, Offset(w * .06f, h * .16f), Size(w * .14f, h * .06f))
            drawRect(ink, Offset(w * .35f, h * .16f), Size(w * .32f, h * .09f))
            repeat(3) { i ->
                drawRect(ink.copy(alpha = .68f), Offset(w * .35f, h * (.42f + .16f * i)),
                    Size(w * (if (i == 2) .38f else .58f), h * .045f))
            }
        }
        Text((if (active) "✓  " else "") + L10n.t(theme.name), Modifier.padding(top = 6.dp),
            textAlign = TextAlign.Center, style = MaterialTheme.typography.labelLarge)
    }
}

@Composable
private fun TypographyCard(id: String, label: String, selected: Boolean, missing: List<String>, choose: () -> Unit) {
    val context = LocalContext.current
    val fallback: FontFamily = when (id) {
        "sans", "minimal" -> FontFamily.SansSerif
        "notebook" -> FontFamily.Cursive
        else -> FontFamily.Serif
    }
    val family by produceState(fallback, id, missing) {
        val preferred = when (id) {
            "notebook" -> "LXGW WenKai"
            "latex" -> "Latin Modern Roman"
            "retro-print" -> "KingHwaOldSong"
            else -> return@produceState
        }
        value = withContext(Dispatchers.IO) {
            val store = OptionalFontStore(context)
            val (pack, file) = store.installedFontFiles().firstOrNull { (_, f) ->
                preferred in f.families && f.weight in listOf("normal", "400") && f.style == "normal"
            } ?: return@withContext fallback
            runCatching {
                FontFamily(android.graphics.Typeface.createFromFile(store.packDirectory(pack.id).resolve(file.fileName)))
            }.getOrDefault(fallback)
        }
    }
    val colors = MaterialTheme.colorScheme
    val shape = MaterialTheme.shapes.medium
    Column(
        Modifier.clip(shape).selectable(selected, role = Role.RadioButton, onClick = choose)
            .border(if (selected) 2.dp else 1.dp, if (selected) colors.primary else colors.outlineVariant, shape)
            .padding(16.dp),
    ) {
        Text("MarkLeaf", fontFamily = family, fontSize = 20.sp, fontWeight = FontWeight.Bold)
        Text("山川与湖泊 · Ink & Paper", fontFamily = family, fontSize = 15.sp,
            lineHeight = if (id == "notebook") 28.sp else 23.sp)
        Text("x = 42", fontFamily = FontFamily.Monospace, fontSize = 13.sp, color = colors.onSurfaceVariant)
        HorizontalDivider(Modifier.padding(vertical = 10.dp))
        Text((if (selected) "✓  " else "") + label, style = MaterialTheme.typography.labelLarge)
        if (missing.isNotEmpty()) {
            Text(L10n.t("缺字体") + " · " + missing.joinToString(", "),
                style = MaterialTheme.typography.labelSmall, color = colors.tertiary)
        }
    }
}
