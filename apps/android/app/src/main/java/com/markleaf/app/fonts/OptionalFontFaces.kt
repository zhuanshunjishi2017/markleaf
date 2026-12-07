package com.markleaf.app.fonts

import android.content.Context
import java.io.File

/** 拦截器供字体的 URL 路径前缀（EditorWebViewFactory 的 assets.local 源下）。 */
internal const val FONT_URL_PREFIX = "/fonts/"

/** 拦截器路径 `/fonts/<packId>/<file>`。 */
internal fun fontRequestPath(packId: String, fileName: String): String = "$FONT_URL_PREFIX$packId/$fileName"

/** 已安装的可选字体生成的 @font-face 规则；未安装任何字体包时为空串。
 *  族名、字重、字形取自目录里每个字体的显式声明（见 OptionalFontCatalog.FontFile）。 */
internal fun optionalFontFaces(context: Context): String = fontFaceRules(OptionalFontStore(context).installedFontFiles())

/** 把「(字体包, 字体文件)」列表转成 @font-face 规则。URL 指向拦截器的
 *  `/fonts/<packId>/<file>`，这里必须是包的 id 而不是对象本身。 */
internal fun fontFaceRules(fonts: List<Pair<OptionalFontCatalog.Pack, OptionalFontCatalog.FontFile>>): String =
    fonts.joinToString("\n") { (pack, file) ->
        file.families.joinToString("\n") { family ->
            // 桌面靠系统字体注册让样式里的通用族名自然匹配；安卓用 @font-face 逐个声明。
            // 同一族名下多个同描述符的文件会被合并成一个字体族（浏览器按需取字形）。
            "@font-face{font-family:\"$family\";src:url(\"https://assets.local${fontRequestPath(pack.id, file.fileName)}\") " +
                "format(\"truetype\");font-weight:${file.weight};font-style:${file.style};font-display:swap;}"
        }
    }

/** 供拦截器调用：把 `/fonts/<packId>/<file>` 解析到应用私有目录里的字体文件。
 *  只接受已安装包清单内的文件名，拒绝任何路径分隔符。 */
internal fun resolveInstalledFont(context: Context, packId: String, fileName: String): File? {
    if (packId.isEmpty() || fileName.isEmpty() || fileName.contains('/') || fileName.contains('\\') || packId.contains('/')) {
        return null
    }
    val pack = OptionalFontCatalog.pack(packId) ?: return null
    if (pack.files.none { it.fileName == fileName }) return null
    val file = File(OptionalFontStore(context).packDirectory(packId), fileName)
    return file.takeIf { it.isFile }
}
