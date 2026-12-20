package com.markleaf.app.ui

import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import com.markleaf.app.L10n
import com.markleaf.app.editor.StyleAssets
import com.markleaf.app.editor.UserThemes
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
internal fun ThemeImport(themes: List<StyleAssets.ColorTheme>, onInstalled: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var pending by remember { mutableStateOf<UserThemes.Candidate?>(null) }
    var busy by remember { mutableStateOf(false) }
    fun notifyUser(message: String) = Toast.makeText(context, message, Toast.LENGTH_LONG).show()
    fun install(candidate: UserThemes.Candidate) {
        busy = true
        scope.launch {
            try {
                withContext(Dispatchers.IO) { StyleAssets.install(context, candidate) }
                onInstalled()
                notifyUser(L10n.f("已导入主题“%s”", candidate.theme.name))
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                notifyUser(L10n.t("无法保存主题"))
            } finally {
                busy = false
            }
        }
    }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        busy = true
        scope.launch {
            try {
                val candidate = withContext(Dispatchers.IO) { UserThemes.read(context, uri) }
                val existing = themes.find { it.id == candidate.theme.id }
                if (existing == null) {
                    install(candidate)
                } else {
                    pending = candidate
                    busy = false
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                busy = false
                notifyUser(L10n.t("无法导入，请选择包含六位十六进制背景色和文字色的 colors-*.css 文件。"))
            }
        }
    }
    TextButton(enabled = !busy, onClick = { picker.launch(arrayOf("*/*")) }) {
        Text(L10n.t("添加主题…"))
    }
    pending?.let { candidate ->
        AlertDialog(
            onDismissRequest = { pending = null },
            text = { Text(L10n.f("主题“%s”已存在，是否覆盖？", candidate.theme.id + ".css")) },
            confirmButton = {
                TextButton(onClick = { pending = null; install(candidate) }) { Text(L10n.t("覆盖")) }
            },
            dismissButton = {
                TextButton(onClick = { pending = null }) { Text(L10n.t("取消")) }
            },
        )
    }
}
