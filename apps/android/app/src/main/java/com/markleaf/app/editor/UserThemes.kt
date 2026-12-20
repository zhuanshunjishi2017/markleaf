package com.markleaf.app.editor

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.util.AtomicFile
import java.io.File

/** Only color declarations enter the editor and exported HTML. */
internal object UserThemes {
    private const val LIMIT = 256 * 1024
    private val filePattern = Regex("""colors-[\p{L}\p{N}_-][\p{L}\p{N} _.()-]*\.css""")
    private val declaration = Regex("""--([a-zA-Z][\w-]*)\s*:\s*#([\da-fA-F]{6})\s*(?:;|(?=\}))""")
    private val comments = Regex("""/\*[\s\S]*?\*/""")
    private val root = Regex(""":root\s*\{([^{}]*)\}""")

    data class Candidate(val theme: StyleAssets.ColorTheme, val css: String)

    fun parse(file: String, source: String): Candidate {
        require(file.length <= 80 && filePattern.matches(file))
        val (name, dark) = StyleAssets.parseThemeMeta(source)
        val body = root.find(comments.replace(source, ""))?.value ?: error("Missing :root")
        val palette = declaration.findAll(body).associate { it.groupValues[1] to it.groupValues[2] }
        require("bg-primary" in palette && "text-primary" in palette)
        val label = name.substringBefore("*/").trim().ifBlank { file.removeSuffix(".css").removePrefix("colors-") }
        require(label.length <= 100 && label.none { it.isISOControl() || it == '<' || it == '>' })
        val css = buildString {
            appendLine("/* @type: color-theme")
            appendLine("   @name: $label")
            appendLine("   @mode: ${if (dark) "dark" else "light"} */")
            appendLine(":root {")
            palette.forEach { (key, hex) -> appendLine("  --$key: #$hex;") }
            appendLine("}")
        }
        require(css.toByteArray().size <= LIMIT)
        val id = file.removeSuffix(".css")
        return Candidate(StyleAssets.ColorTheme(id, label, dark, StyleAssets.previewColors(css)), css)
    }

    fun read(context: Context, uri: Uri): Candidate {
        val resolver = context.contentResolver
        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        } ?: error("Missing filename")
        val bytes = ByteArray(LIMIT + 1)
        var size = 0
        requireNotNull(resolver.openInputStream(uri)).use { stream ->
            while (size < bytes.size) {
                val n = stream.read(bytes, size, bytes.size - size)
                if (n < 0) break
                size += n
            }
        }
        require(size in 1..LIMIT)
        return parse(name, bytes.decodeToString(endIndex = size, throwOnInvalidSequence = true))
    }

    private fun directory(context: Context) = File(context.filesDir, "color-themes")

    fun load(context: Context): List<Candidate> =
        directory(context).listFiles().orEmpty().filter { filePattern.matches(it.name) }
            .sortedBy { it.name }.mapNotNull {
                runCatching {
                    require(it.length() <= LIMIT)
                    parse(it.name, AtomicFile(it).readFully().decodeToString())
                }.getOrNull()
            }

    fun save(context: Context, candidate: Candidate) {
        val name = candidate.theme.id + ".css"
        require(filePattern.matches(name))
        val dir = directory(context)
        check(dir.isDirectory || dir.mkdirs())
        val file = AtomicFile(File(dir, name))
        val stream = file.startWrite()
        try {
            stream.write(candidate.css.toByteArray())
            file.finishWrite(stream)
        } catch (e: Exception) {
            file.failWrite(stream)
            throw e
        }
    }
}
