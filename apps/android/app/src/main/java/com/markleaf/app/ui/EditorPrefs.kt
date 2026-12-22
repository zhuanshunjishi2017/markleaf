package com.markleaf.app.ui

import android.content.SharedPreferences

/** 编辑器外观偏好（字段与默认值对齐桌面 AppSettings 同名项）。
 *  SharedPreferences 持久化；改值即生效（applyVisualVariables / ApplyStyles / 缩放）。 */
data class EditorPrefs(
    val fontSize: Int = 16,
    val lineHeight: Double = 1.75,
    val maxWidth: Int = 820,
    val ignoreMaxWidth: Boolean = false,
    val cjkSpacing: Boolean = true,
    val tableColumnResize: Boolean = true,
    val zoom: Int = 100,
    val styleId: String = "serif",
    val colorTheme: String = DEFAULT_LIGHT_THEME,
    val sourceFontSize: Int = 14,
    val sourceFontFamily: String = "monospace",
    val cjkLanguage: String = "zh-Hans",
    // 桌面 1.7.8.5 起默认关闭（效果不达标，后续版本继续打磨）
    val adaptiveJustification: Boolean = false,
    val codeHighlight: Boolean = true,
    val blockHandle: Boolean = true,
    val sourceIndent: Int = 2,
    val codeFence: String = "backtick",
    val emphasisMarker: String = "asterisk",
    val bulletMarker: String = "dash",
    val exitBlockOnEmptyEnter: Boolean = false,
    val useShiftEnterHardBreak: Boolean = true,
    val snapshotInterval: Int = 30,
    val displayLanguage: String = "",
    val recordRecent: Boolean = true,
    // 桌面「启动」组「启动操作」：新建空白文档 / 恢复最后工作区 / 恢复完整会话。
    // Android 单窗口无多会话标签，restoreSession 行为与 openLastWorkspace 一致
    // （都重开最近工作区），保留同一枚举便于与桌面设置语义对应。
    val startupAction: String = "newDocument",
    val autoSave: Boolean = false,
    val saveOnSwitch: Boolean = true,
    val defaultEncoding: String = "UTF-8",
    val defaultNewline: String = "LF",
    // 桌面 Markdown 行为子窗口其余三项
    val escapeLiteralSymbols: Boolean = false,
    val escapeMarkdownLiteralSymbols: Boolean = false,
    val codeBlockSpellcheck: Boolean = false,
    // 桌面外观页「文档外观」：与操作系统同步 + 默认浅/深色主题
    val followSystemTheme: Boolean = true,
    val defaultLightTheme: String = DEFAULT_LIGHT_THEME,
    val defaultDarkTheme: String = DEFAULT_DARK_THEME,
    // 桌面编辑器页「缩放视图」；pinchZoom 对应桌面「⌘ + 滚轮缩放」的触屏等价项
    val restoreZoomOnOpen: Boolean = true,
    val pinchZoom: Boolean = true,
    // 桌面图片页
    val prefixRelativeWithDotSlash: Boolean = true,
    // 桌面图片页「插入图片方式」：SAF 插入时复制到 assets 或引用原图。
    // 引用仅对文档目录树内的图片可用（编辑器资源解析按文档目录行走），
    // 树外图片回退复制并提示。clipboardImageHandling / imageDefaultDirectory
    // 依赖任意目录文件路径，scoped storage 下无可靠映射，不提供。
    val fileImageHandling: String = "copyToAssets",
    // 桌面 Markdown 行为「不安全强调」：ask=每次询问；literal/html=记住选择
    // 不再询问（对应桌面 unsafeEmphasisAction + suppressUnsafeEmphasisPrompt）
    val unsafeEmphasis: String = "ask",
    // 桌面源码字体设置：源码中文字体（空 = 系统默认；发送时组合为
    // 西文, 中文, monospace，与桌面 sourceFontFamily 组装一致）
    val sourceCjkFontFamily: String = "",
    // 顶栏快捷操作（自定义候选池，逗号分隔 id，展示顺序=池顺序）：
    // undo/redo/save/sourceToggle/newDoc/export/find；缺失 id 忽略，
    // 空值回退默认三件套 undo,redo,save
    val quickActions: String = "undo,redo,save",
    // 桌面文件页「历史记录」：记录最近文件夹
    val recordRecentFolders: Boolean = true,
    // 桌面外观页「状态栏」自定义（对齐 StatusBarSettings；侧栏切换/命令状态为桌面专属字段）
    val statusBarVisible: Boolean = true,
    val statusBarPosition: Boolean = true,
    val statusBarBlockType: Boolean = true,
    val statusBarEncoding: Boolean = true,
    val statusBarNewline: Boolean = true,
    val statusBarModeToggle: Boolean = true,
    val statusBarZoom: Boolean = true,
    val statusBarWordCount: Boolean = true,
    // 桌面通用页「更新」：启动后自动检查（默认开，对齐桌面 autoCheckForUpdates）
    val autoCheckForUpdates: Boolean = true,
    // 用户点过「跳过此版本」的版本号；只对自动检查生效，手动检查不受影响
    val skippedUpdateVersion: String = "",
) {
    val resolvedDisplayLanguage: String get() = displayLanguage.ifEmpty { detectDisplayLanguage() }

    fun save(sp: SharedPreferences) {
        sp.edit()
            .putInt(PREF_FONT_SIZE, fontSize)
            .putFloat(PREF_LINE_HEIGHT, lineHeight.toFloat())
            .putInt(PREF_MAX_WIDTH, maxWidth)
            .putBoolean(PREF_IGNORE_MAX_WIDTH, ignoreMaxWidth)
            .putBoolean(PREF_CJK_SPACING, cjkSpacing)
            .putBoolean(PREF_TABLE_COLUMN_RESIZE, tableColumnResize)
            .putInt(PREF_ZOOM, zoom)
            .putString(PREF_STYLE_ID, styleId)
            .putString(PREF_COLOR_THEME, colorTheme)
            .putInt(PREF_SOURCE_FONT_SIZE, sourceFontSize)
            .putString(PREF_SOURCE_FONT_FAMILY, sourceFontFamily)
            .putString(PREF_CJK_LANGUAGE, cjkLanguage)
            .putBoolean(PREF_ADAPTIVE_JUSTIFICATION, adaptiveJustification)
            .putBoolean(PREF_CODE_HIGHLIGHT, codeHighlight)
            .putBoolean(PREF_BLOCK_HANDLE, blockHandle)
            .putInt(PREF_SOURCE_INDENT, sourceIndent)
            .putString(PREF_CODE_FENCE, codeFence)
            .putString(PREF_EMPHASIS_MARKER, emphasisMarker)
            .putString(PREF_BULLET_MARKER, bulletMarker)
            .putBoolean(PREF_EXIT_BLOCK_ON_EMPTY_ENTER, exitBlockOnEmptyEnter)
            .putBoolean(PREF_USE_SHIFT_ENTER_HARD_BREAK, useShiftEnterHardBreak)
            .putInt(PREF_SNAPSHOT_INTERVAL, snapshotInterval)
            .putString(PREF_DISPLAY_LANGUAGE, displayLanguage)
            .putBoolean(PREF_RECORD_RECENT, recordRecent)
            .putString(PREF_STARTUP_ACTION, startupAction)
            .putBoolean(PREF_AUTO_SAVE, autoSave)
            .putBoolean(PREF_SAVE_ON_SWITCH, saveOnSwitch)
            .putString(PREF_DEFAULT_ENCODING, defaultEncoding)
            .putString(PREF_DEFAULT_NEWLINE, defaultNewline)
            .putBoolean(PREF_ESCAPE_LITERAL_SYMBOLS, escapeLiteralSymbols)
            .putBoolean(PREF_ESCAPE_MARKDOWN_LITERAL_SYMBOLS, escapeMarkdownLiteralSymbols)
            .putBoolean(PREF_CODE_BLOCK_SPELLCHECK, codeBlockSpellcheck)
            .putBoolean(PREF_FOLLOW_SYSTEM_THEME, followSystemTheme)
            .putString(PREF_DEFAULT_LIGHT_THEME, defaultLightTheme)
            .putString(PREF_DEFAULT_DARK_THEME, defaultDarkTheme)
            .putBoolean(PREF_RESTORE_ZOOM_ON_OPEN, restoreZoomOnOpen)
            .putBoolean(PREF_PINCH_ZOOM, pinchZoom)
            .putBoolean(PREF_PREFIX_RELATIVE_WITH_DOT_SLASH, prefixRelativeWithDotSlash)
            .putString(PREF_FILE_IMAGE_HANDLING, fileImageHandling)
            .putString(PREF_UNSAFE_EMPHASIS, unsafeEmphasis)
            .putString(PREF_SOURCE_CJK_FONT_FAMILY, sourceCjkFontFamily)
            .putString(PREF_QUICK_ACTIONS, quickActions)
            .putBoolean(PREF_RECORD_RECENT_FOLDERS, recordRecentFolders)
            .putBoolean(PREF_STATUS_BAR_VISIBLE, statusBarVisible)
            .putBoolean(PREF_STATUS_BAR_POSITION, statusBarPosition)
            .putBoolean(PREF_STATUS_BAR_BLOCK_TYPE, statusBarBlockType)
            .putBoolean(PREF_STATUS_BAR_ENCODING, statusBarEncoding)
            .putBoolean(PREF_STATUS_BAR_NEWLINE, statusBarNewline)
            .putBoolean(PREF_STATUS_BAR_MODE_TOGGLE, statusBarModeToggle)
            .putBoolean(PREF_STATUS_BAR_ZOOM, statusBarZoom)
            .putBoolean(PREF_STATUS_BAR_WORD_COUNT, statusBarWordCount)
            .putBoolean(PREF_AUTO_CHECK_UPDATES, autoCheckForUpdates)
            .putString(PREF_SKIPPED_UPDATE_VERSION, skippedUpdateVersion)
            .apply()
    }

    companion object {
        /** 默认浅/深色主题（对齐桌面 AppSettings：apple-blue / apple-dark）。 */
        const val DEFAULT_LIGHT_THEME = "colors-apple-blue"
        const val DEFAULT_DARK_THEME = "colors-apple-dark"

        private const val PREF_FONT_SIZE = "fontSize"
        private const val PREF_LINE_HEIGHT = "lineHeight"
        private const val PREF_MAX_WIDTH = "maxWidth"
        private const val PREF_IGNORE_MAX_WIDTH = "ignoreMaxWidth"
        private const val PREF_CJK_SPACING = "cjkSpacing"
        private const val PREF_TABLE_COLUMN_RESIZE = "tableColumnResize"
        private const val PREF_ZOOM = "zoom"
        private const val PREF_STYLE_ID = "styleId"
        private const val PREF_COLOR_THEME = "colorTheme"
        private const val PREF_SOURCE_FONT_SIZE = "sourceFontSize"
        private const val PREF_SOURCE_FONT_FAMILY = "sourceFontFamily"
        private const val PREF_CJK_LANGUAGE = "cjkLanguage"
        private const val PREF_ADAPTIVE_JUSTIFICATION = "adaptiveJustification"
        private const val PREF_CODE_HIGHLIGHT = "codeHighlight"
        private const val PREF_BLOCK_HANDLE = "blockHandle"
        private const val PREF_SOURCE_INDENT = "sourceIndent"
        private const val PREF_CODE_FENCE = "codeFence"
        private const val PREF_EMPHASIS_MARKER = "emphasisMarker"
        private const val PREF_BULLET_MARKER = "bulletMarker"
        private const val PREF_EXIT_BLOCK_ON_EMPTY_ENTER = "exitBlockOnEmptyEnter"
        private const val PREF_USE_SHIFT_ENTER_HARD_BREAK = "useShiftEnterHardBreak"
        private const val PREF_SNAPSHOT_INTERVAL = "snapshotInterval"
        private const val PREF_DISPLAY_LANGUAGE = "editorLanguage"
        private const val PREF_RECORD_RECENT = "recordRecent"
        private const val PREF_STARTUP_ACTION = "startupAction"
        private const val PREF_AUTO_SAVE = "autoSave"
        private const val PREF_SAVE_ON_SWITCH = "saveOnSwitch"
        private const val PREF_DEFAULT_ENCODING = "defaultEncoding"
        private const val PREF_DEFAULT_NEWLINE = "defaultNewline"
        private const val PREF_ESCAPE_LITERAL_SYMBOLS = "escapeLiteralSymbols"
        private const val PREF_ESCAPE_MARKDOWN_LITERAL_SYMBOLS = "escapeMarkdownLiteralSymbols"
        private const val PREF_CODE_BLOCK_SPELLCHECK = "codeBlockSpellcheck"
        private const val PREF_FOLLOW_SYSTEM_THEME = "followSystemTheme"
        private const val PREF_DEFAULT_LIGHT_THEME = "defaultLightTheme"
        private const val PREF_DEFAULT_DARK_THEME = "defaultDarkTheme"
        private const val PREF_RESTORE_ZOOM_ON_OPEN = "restoreZoomOnOpen"
        private const val PREF_PINCH_ZOOM = "pinchZoom"
        private const val PREF_PREFIX_RELATIVE_WITH_DOT_SLASH = "prefixRelativeWithDotSlash"
        private const val PREF_FILE_IMAGE_HANDLING = "fileImageHandling"
        private const val PREF_UNSAFE_EMPHASIS = "unsafeEmphasis"
        private const val PREF_SOURCE_CJK_FONT_FAMILY = "sourceCjkFontFamily"
        private const val PREF_QUICK_ACTIONS = "quickActions"
        private const val PREF_RECORD_RECENT_FOLDERS = "recordRecentFolders"
        private const val PREF_STATUS_BAR_VISIBLE = "statusBarVisible"
        private const val PREF_STATUS_BAR_POSITION = "statusBarPosition"
        private const val PREF_STATUS_BAR_BLOCK_TYPE = "statusBarBlockType"
        private const val PREF_STATUS_BAR_ENCODING = "statusBarEncoding"
        private const val PREF_STATUS_BAR_NEWLINE = "statusBarNewline"
        private const val PREF_STATUS_BAR_MODE_TOGGLE = "statusBarModeToggle"
        private const val PREF_STATUS_BAR_ZOOM = "statusBarZoom"
        private const val PREF_STATUS_BAR_WORD_COUNT = "statusBarWordCount"
        private const val PREF_AUTO_CHECK_UPDATES = "autoCheckForUpdates"
        private const val PREF_SKIPPED_UPDATE_VERSION = "skippedUpdateVersion"

        /** 可选编码（与桌面 DocumentEncodingPolicy 同名同序）。 */
        val ENCODING_CHOICES = listOf(
            "UTF-8",
            "UTF-8 with BOM",
            "UTF-16",
            "UTF-16 with BOM",
            "GB18030",
            "GBK",
            "GB2312",
            "Big5",
            "Shift_JIS",
            "US-ASCII",
        )

        /** 可选换行符（对齐桌面 newLinePopup）。 */
        val NEWLINE_CHOICES = listOf("LF", "CRLF")

        /** 源码字体（Android 通用字族；桌面为具体字体名）。 */
        val SOURCE_FONT_FAMILIES = listOf(
            "monospace" to "等宽",
            "serif" to "衬线",
            "sans-serif" to "无衬线",
        )

        /** 源码中文字体（空 = 系统默认；选项对齐源码字体列表）。 */
        val SOURCE_CJK_FONT_FAMILIES = listOf("" to "系统默认") + SOURCE_FONT_FAMILIES

        /** 插入图片方式（对齐桌面 fileImageHandling）。 */
        val FILE_IMAGE_HANDLINGS = listOf(
            "copyToAssets" to "复制到 assets",
            "referenceOriginal" to "引用原图",
        )

        /** 不安全强调（对齐桌面 unsafeEmphasisAction + suppressUnsafeEmphasisPrompt）。 */
        val UNSAFE_EMPHASIS_CHOICES = listOf(
            "ask" to "每次询问",
            "literal" to "保留 Markdown 字面量",
            "html" to "转换为 HTML",
        )

        /** 桌面「启动」组「启动操作」选项（对齐桌面 startupPopup 三项；
         *  restoreSession 在 Android 单窗口下与 openLastWorkspace 行为一致）。 */
        val STARTUP_ACTIONS = listOf(
            "newDocument" to "新建空白文档",
            "openLastWorkspace" to "恢复最后工作区",
            "restoreSession" to "恢复完整会话",
        )

        /** 顶栏快捷操作候选池（展示顺序=池顺序；sourceToggle 为双态标签）。 */
        val QUICK_ACTION_POOL = listOf(
            "undo" to "撤销",
            "redo" to "重做",
            "save" to "保存",
            "share" to "分享",
            "sourceToggle" to "源码/可视化",
            "newDoc" to "新建",
            "export" to "导出",
            "find" to "查找",
        )
        val QUICK_ACTION_DEFAULT = "undo,redo,save"

        /** 解析 quickActions：过滤未知 id，空/全无效回退默认。
         *  可显示数不在此截断：顶栏按屏幕宽度实测自适应（见 TopMenuBar），
         *  首选项勾选上限同样按宽度估算（见 PreferencesScreen）。 */
        fun parseQuickActions(raw: String?): List<String> {
            if (raw.isNullOrBlank()) return QUICK_ACTION_DEFAULT.split(',')
            val known = QUICK_ACTION_POOL.map { it.first }.toSet()
            val parsed = raw.split(',').map { it.trim() }.filter { it in known }
            return parsed.ifEmpty { QUICK_ACTION_DEFAULT.split(',') }
        }

        /** 代码围栏（对齐桌面 markdownCodeFence；展示名为桌面 L10n 键）。 */
        val CODE_FENCES = listOf("backtick" to "反引号 `", "tilde" to "波浪号 ~")

        /** 强调标记（对齐桌面 markdownEmphasisMarker）。 */
        val EMPHASIS_MARKERS = listOf("asterisk" to "星号 *", "underscore" to "下划线 _")

        /** 无序列表符号（对齐桌面 markdownBulletMarker）。 */
        val BULLET_MARKERS = listOf("dash" to "短横线 -", "asterisk" to "星号 *", "plus" to "加号 +")

        /** 显示语言（对齐桌面 displayLanguage；驱动宿主 L10n 与编辑器内核）。 */
        val DISPLAY_LANGUAGES = listOf(
            "" to "跟随系统",
            "zh-Hans" to "简体中文",
            "zh-Hant" to "繁體中文",
            "en" to "English",
            "ja" to "日本語",
        )

        /** 系统语言探测（对齐桌面 detectSystemLanguage）。 */
        fun detectDisplayLanguage(): String {
            val tag = java.util.Locale.getDefault().toLanguageTag()
            return when {
                tag.startsWith("zh-TW") || tag.startsWith("zh-HK") || tag.startsWith("zh-MO") ||
                    tag.startsWith("zh-Hant") -> "zh-Hant"
                tag.startsWith("ja") -> "ja"
                tag.startsWith("en") -> "en"
                else -> "zh-Hans"
            }
        }

        /** 中文排版语言（对齐桌面 CJKLanguageTag）。 */
        val CJK_LANGUAGES = listOf(
            "zh-Hans" to "简体中文",
            "zh-Hant" to "繁體中文",
            "ja" to "日本語",
            "ko" to "한국어",
        )

        fun load(sp: SharedPreferences): EditorPrefs = EditorPrefs(
            fontSize = sp.getInt(PREF_FONT_SIZE, 16).coerceIn(12, 24),
            lineHeight = sp.getFloat(PREF_LINE_HEIGHT, 1.75f).toDouble(),
            maxWidth = sp.getInt(PREF_MAX_WIDTH, 820),
            ignoreMaxWidth = sp.getBoolean(PREF_IGNORE_MAX_WIDTH, false),
            cjkSpacing = sp.getBoolean(PREF_CJK_SPACING, true),
            tableColumnResize = sp.getBoolean(PREF_TABLE_COLUMN_RESIZE, true),
            zoom = sp.getInt(PREF_ZOOM, 100).coerceIn(50, 200),
            styleId = sp.getString(PREF_STYLE_ID, "serif") ?: "serif",
            colorTheme = sp.getString(PREF_COLOR_THEME, DEFAULT_LIGHT_THEME) ?: DEFAULT_LIGHT_THEME,
            sourceFontSize = sp.getInt(PREF_SOURCE_FONT_SIZE, 14).coerceIn(12, 20),
            sourceFontFamily = sp.getString(PREF_SOURCE_FONT_FAMILY, "monospace") ?: "monospace",
            cjkLanguage = sp.getString(PREF_CJK_LANGUAGE, "zh-Hans") ?: "zh-Hans",
            // 缺省与桌面一致（macOS、Windows 都默认关闭，见上方字段处的说明）。安卓 1.7.9
            // 这里是 true：从没动过开关的用户升级后段落断行会变一次，更新内容里有交代
            adaptiveJustification = sp.getBoolean(PREF_ADAPTIVE_JUSTIFICATION, false),
            codeHighlight = sp.getBoolean(PREF_CODE_HIGHLIGHT, true),
            blockHandle = sp.getBoolean(PREF_BLOCK_HANDLE, true),
            sourceIndent = sp.getInt(PREF_SOURCE_INDENT, 2).coerceIn(1, 8),
            codeFence = sp.getString(PREF_CODE_FENCE, "backtick") ?: "backtick",
            emphasisMarker = sp.getString(PREF_EMPHASIS_MARKER, "asterisk") ?: "asterisk",
            bulletMarker = sp.getString(PREF_BULLET_MARKER, "dash") ?: "dash",
            exitBlockOnEmptyEnter = sp.getBoolean(PREF_EXIT_BLOCK_ON_EMPTY_ENTER, false),
            useShiftEnterHardBreak = sp.getBoolean(PREF_USE_SHIFT_ENTER_HARD_BREAK, true),
            snapshotInterval = sp.getInt(PREF_SNAPSHOT_INTERVAL, 30).coerceIn(10, 300),
            displayLanguage = sp.getString(PREF_DISPLAY_LANGUAGE, null).orEmpty(),
            recordRecent = sp.getBoolean(PREF_RECORD_RECENT, true),
            startupAction = sp.getString(PREF_STARTUP_ACTION, "newDocument") ?: "newDocument",
            autoSave = sp.getBoolean(PREF_AUTO_SAVE, false),
            saveOnSwitch = sp.getBoolean(PREF_SAVE_ON_SWITCH, true),
            defaultEncoding = sp.getString(PREF_DEFAULT_ENCODING, "UTF-8") ?: "UTF-8",
            defaultNewline = sp.getString(PREF_DEFAULT_NEWLINE, "LF") ?: "LF",
            escapeLiteralSymbols = sp.getBoolean(PREF_ESCAPE_LITERAL_SYMBOLS, false),
            escapeMarkdownLiteralSymbols = sp.getBoolean(PREF_ESCAPE_MARKDOWN_LITERAL_SYMBOLS, false),
            codeBlockSpellcheck = sp.getBoolean(PREF_CODE_BLOCK_SPELLCHECK, false),
            followSystemTheme = sp.getBoolean(PREF_FOLLOW_SYSTEM_THEME, true),
            defaultLightTheme = sp.getString(PREF_DEFAULT_LIGHT_THEME, DEFAULT_LIGHT_THEME) ?: DEFAULT_LIGHT_THEME,
            defaultDarkTheme = sp.getString(PREF_DEFAULT_DARK_THEME, DEFAULT_DARK_THEME) ?: DEFAULT_DARK_THEME,
            restoreZoomOnOpen = sp.getBoolean(PREF_RESTORE_ZOOM_ON_OPEN, true),
            pinchZoom = sp.getBoolean(PREF_PINCH_ZOOM, true),
            prefixRelativeWithDotSlash = sp.getBoolean(PREF_PREFIX_RELATIVE_WITH_DOT_SLASH, true),
            fileImageHandling = sp.getString(PREF_FILE_IMAGE_HANDLING, "copyToAssets") ?: "copyToAssets",
            unsafeEmphasis = sp.getString(PREF_UNSAFE_EMPHASIS, "ask") ?: "ask",
            sourceCjkFontFamily = sp.getString(PREF_SOURCE_CJK_FONT_FAMILY, "") ?: "",
            quickActions = sp.getString(PREF_QUICK_ACTIONS, QUICK_ACTION_DEFAULT) ?: QUICK_ACTION_DEFAULT,
            recordRecentFolders = sp.getBoolean(PREF_RECORD_RECENT_FOLDERS, true),
            statusBarVisible = sp.getBoolean(PREF_STATUS_BAR_VISIBLE, true),
            statusBarPosition = sp.getBoolean(PREF_STATUS_BAR_POSITION, true),
            statusBarBlockType = sp.getBoolean(PREF_STATUS_BAR_BLOCK_TYPE, true),
            statusBarEncoding = sp.getBoolean(PREF_STATUS_BAR_ENCODING, true),
            statusBarNewline = sp.getBoolean(PREF_STATUS_BAR_NEWLINE, true),
            statusBarModeToggle = sp.getBoolean(PREF_STATUS_BAR_MODE_TOGGLE, true),
            statusBarZoom = sp.getBoolean(PREF_STATUS_BAR_ZOOM, true),
            statusBarWordCount = sp.getBoolean(PREF_STATUS_BAR_WORD_COUNT, true),
            autoCheckForUpdates = sp.getBoolean(PREF_AUTO_CHECK_UPDATES, true),
            skippedUpdateVersion = sp.getString(PREF_SKIPPED_UPDATE_VERSION, "").orEmpty(),
        )
    }
}
