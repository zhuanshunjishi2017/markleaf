package com.markleaf.app.documents

/** Startup content policy shared by the Android host's ready handshake. */
data class StartupDocument(
    val markdown: String,
    val documentType: String,
)

object StartupDocumentPolicy {
    /** A normal launch is a clean untitled Markdown document; recovery wins when present.
     *  Closing the last document lands on the same clean document (MainActivity.closeDocument). */
    fun initialDocument(crashRestoreMarkdown: String?): StartupDocument =
        StartupDocument(markdown = crashRestoreMarkdown ?: "", documentType = "markdown")
}
