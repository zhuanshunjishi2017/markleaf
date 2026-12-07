package com.markleaf.app.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.markleaf.app.L10n
import com.markleaf.app.updates.Release

/** 检查更新的对话框状态。下载中的进度与错误由宿主驱动。 */
internal sealed class UpdateUi {
    object Idle : UpdateUi()
    /** 自动检查进行中：不弹窗。 */
    object CheckingSilently : UpdateUi()
    object Checking : UpdateUi()
    data class UpToDate(val version: String, val build: String) : UpdateUi()
    data class UpdateAvailable(val release: Release, val versionNotes: String, val currentVersion: String, val currentBuild: String) : UpdateUi() {
        val version: String get() = release.tagName
    }
    data class Failed(val title: String, val message: String) : UpdateUi()
    data class Downloading(val progress: Float) : UpdateUi()
}

/** 检查更新的全部界面：手动检查的等待、已是最新、发现新版本、失败、下载中。 */
@Composable
internal fun UpdateDialog(state: UpdateUi, onDismiss: () -> Unit, onAction: (UpdateAction) -> Unit) {
    when (state) {
        UpdateUi.Idle, UpdateUi.CheckingSilently -> Unit
        UpdateUi.Checking -> AlertDialog(
            onDismissRequest = { onAction(UpdateAction.Cancel) },
            title = { Text(L10n.t("正在检查更新…")) },
            text = {},
            confirmButton = {},
            dismissButton = { TextButton(onClick = { onAction(UpdateAction.Cancel) }) { Text(L10n.t("取消")) } },
        )
        is UpdateUi.UpToDate -> AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(L10n.t("当前已是最新版本")) },
            text = { Text(L10n.f("当前版本 %s（构建 %s）", state.version, state.build)) },
            confirmButton = { TextButton(onClick = onDismiss) { Text(L10n.t("好")) } },
        )
        is UpdateUi.UpdateAvailable -> AlertDialog(
            onDismissRequest = { onAction(UpdateAction.Later) },
            title = { Text(L10n.f("发现新版本 %s", state.version)) },
            text = {
                Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                    Text(L10n.f("当前版本 %s（构建 %s）", state.currentVersion, state.currentBuild))
                    if (state.versionNotes.isNotEmpty()) {
                        Text(
                            state.versionNotes,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(top = 8.dp),
                        )
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { onAction(UpdateAction.Download) }) { Text(L10n.t("下载更新")) }
            },
            dismissButton = {
                Column {
                    TextButton(onClick = { onAction(UpdateAction.OpenReleases) }) { Text(L10n.t("前往 GitHub Releases")) }
                    TextButton(onClick = { onAction(UpdateAction.Skip) }) { Text(L10n.t("跳过此版本")) }
                    TextButton(onClick = { onAction(UpdateAction.Later) }) { Text(L10n.t("稍后")) }
                }
            },
        )
        is UpdateUi.Failed -> AlertDialog(
            onDismissRequest = { onAction(UpdateAction.Cancel) },
            title = { Text(state.title) },
            text = { Text(state.message) },
            confirmButton = { TextButton(onClick = { onAction(UpdateAction.Retry) }) { Text(L10n.t("重试")) } },
            dismissButton = { TextButton(onClick = { onAction(UpdateAction.Cancel) }) { Text(L10n.t("取消")) } },
        )
        is UpdateUi.Downloading -> AlertDialog(
            onDismissRequest = {},
            title = { Text(L10n.t("正在下载更新")) },
            text = {
                LinearProgressIndicator(
                    progress = { state.progress },
                    modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
                )
            },
            confirmButton = {},
            dismissButton = {
                TextButton(onClick = { onAction(UpdateAction.Cancel) }) { Text(L10n.t("取消")) }
            },
        )
    }
}

internal enum class UpdateAction { Cancel, Retry, Download, OpenReleases, Skip, Later }
