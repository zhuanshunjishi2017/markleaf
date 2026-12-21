package com.markleaf.app.documents

import android.content.Context
import androidx.core.content.FileProvider
import com.markleaf.app.export.ExportController
import java.io.File
import java.util.UUID

class MarkdownShareProvider : FileProvider()

internal object MarkdownShare {
    private const val RETENTION_MS = 24L * 60 * 60 * 1000

    fun write(cache: File, title: String, markdown: String): File {
        val root = File(cache, "markdown-share")
        val cutoff = System.currentTimeMillis() - RETENTION_MS
        root.listFiles()?.filter { it.lastModified() < cutoff }?.forEach { it.deleteRecursively() }
        // Separate directories keep an earlier recipient's attachment stable across edits.
        val dir = File(root, UUID.randomUUID().toString())
        check(dir.mkdirs())
        val name = title.substringAfterLast('/').substringAfterLast('\\')
        val stem = ExportController.sanitizeFileName(name.substringBeforeLast('.'))
        return File(dir, "$stem.md").apply { writeText(markdown, Charsets.UTF_8) }
    }

    fun uri(context: Context, file: File) =
        FileProvider.getUriForFile(context, "${context.packageName}.share", file)
}
