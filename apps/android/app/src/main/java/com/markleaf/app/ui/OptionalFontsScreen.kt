package com.markleaf.app.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.markleaf.app.L10n
import com.markleaf.app.fonts.OptionalFontCatalog
import com.markleaf.app.fonts.OptionalFontStore
import kotlinx.coroutines.launch

private typealias Pack = OptionalFontCatalog.Pack
private typealias Status = OptionalFontStore.Status

/** 管理可选字体（对齐桌面 OptionalFontsWindowController）：每个字体包一行，
 *  列出所用排版样式、字体包、状态；可安装、卸载、查看许可证。
 *  字体只在 MarkLeaf 内生效（应用私有目录 + WebView 拦截器），不安装到系统。 */
@Composable
internal fun OptionalFontsHost(
    show: Boolean,
    onDismiss: () -> Unit,
    onInstalledChanged: () -> Unit,
    onOpenLink: (String) -> Unit,
) {
    if (!show) return
    val context = LocalContext.current
    val store = remember { OptionalFontStore(context) }
    val scope = rememberCoroutineScope()
    var statuses by remember { mutableStateOf(OptionalFontCatalog.packs.associate { it.id to store.status(it) }) }
    var busy by remember { mutableStateOf(false) }
    var progressText by remember { mutableStateOf("") }
    var progressFraction by remember { mutableStateOf<Float?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    var confirm by remember { mutableStateOf<Confirm?>(null) }

    fun refresh() {
        statuses = OptionalFontCatalog.packs.associate { it.id to store.status(it) }
    }

    /** 依次安装所选的字体包；任一完成后刷新状态并通知宿主重新下发样式。 */
    fun install(packs: List<Pack>) {
        if (packs.isEmpty()) return
        confirm = null
        busy = true
        failure = null
        // 第一个数据块到达前就给出反馈：慢网下连接 + 等响应头可能要十几秒，
        // 这段时间进度条是空的，没有文字看起来像卡死
        scope.launch {
            var changed = false
            for ((index, pack) in packs.withIndex()) {
                progressFraction = null
                progressText = L10n.f("正在连接 %s…", pack.displayName)
                val total = packs.size
                val result = store.install(pack) { step ->
                    progressText = when (step) {
                        is OptionalFontStore.Progress.Downloading ->
                            L10n.f("正在下载 %s（%s/%s）…", pack.displayName, index + 1, total)
                        is OptionalFontStore.Progress.Verifying ->
                            L10n.f("正在校验并安装 %s（%s/%s）…", pack.displayName, index + 1, total)
                    }
                    progressFraction = (step as? OptionalFontStore.Progress.Downloading)
                        ?.takeIf { it.total > 0 }?.let { it.read.toFloat() / it.total }
                }
                if (result is OptionalFontStore.InstallResult.Installed) {
                    changed = true
                    refresh()
                } else {
                    failure = failureMessage(result as OptionalFontStore.InstallResult.Failed)
                    break
                }
            }
            busy = false
            progressText = ""
            progressFraction = null
            refresh()
            if (changed) onInstalledChanged()
        }
    }

    fun uninstall(pack: Pack) {
        confirm = null
        store.uninstall(pack)
        refresh()
        onInstalledChanged()
    }

    val installableMissing = OptionalFontCatalog.packs.filter {
        it.isInstallable && statuses[it.id] != Status.INSTALLED
    }

    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { Text(L10n.t("管理可选字体")) },
        text = {
            Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                // 窗口里只说明「不装进系统」；许可证的知情同意放在安装前的确认框里
                Text(
                    L10n.t("这些字体只在 MarkLeaf 内生效，不会安装到系统。"),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                OptionalFontCatalog.packs.forEach { pack ->
                    val status = statuses[pack.id]
                    val installed = status == Status.INSTALLED
                    HorizontalDivider(Modifier.padding(top = 12.dp))
                    Row(Modifier.fillMaxWidth().padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f).padding(end = 8.dp)) {
                            Text(pack.displayName, style = MaterialTheme.typography.titleSmall)
                            Text(
                                L10n.t(styleDisplayName(pack.styleId)) + " · " + statusText(pack, status),
                                modifier = Modifier.padding(top = 4.dp),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        if (installed || pack.isInstallable) {
                            TextButton(
                                enabled = !busy,
                                colors = androidx.compose.material3.ButtonDefaults.textButtonColors(
                                    contentColor = if (installed) MaterialTheme.colorScheme.error
                                        else MaterialTheme.colorScheme.primary,
                                ),
                                onClick = {
                                    confirm = if (installed) Confirm.Uninstall(pack) else Confirm.Install(listOf(pack))
                                },
                            ) { Text(L10n.t(if (installed) "卸载" else "安装")) }
                        }
                    }
                    pack.licenseUrl?.let { url ->
                        Text(
                            L10n.t("查看许可证"),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.clickable { onOpenLink(url) }.padding(vertical = 8.dp),
                        )
                    }
                }
            }
        },
        confirmButton = {
            TextButton(enabled = !busy, onClick = onDismiss) { Text(L10n.t("关闭")) }
        },
        dismissButton = {
            when {
                busy -> Column(Modifier.fillMaxWidth()) {
                    val fraction = progressFraction
                    if (fraction == null) LinearProgressIndicator(Modifier.fillMaxWidth())
                    else LinearProgressIndicator(progress = { fraction }, modifier = Modifier.fillMaxWidth())
                    Text(progressText, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(top = 4.dp))
                }
                installableMissing.isNotEmpty() -> Column {
                    failure?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                    TextButton(onClick = { confirm = Confirm.Install(installableMissing) }) {
                        Text(L10n.t("安装全部未安装字体"))
                    }
                }
            }
        },
    )

    when (val pending = confirm) {
        is Confirm.Install -> AlertDialog(
            onDismissRequest = { confirm = null },
            title = { Text(L10n.t("安装字体")) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    pending.packs.forEach { Text(it.displayName, style = MaterialTheme.typography.titleSmall) }
                    Text(L10n.t("这些字体只在 MarkLeaf 内生效，不会安装到系统。继续即表示你同意相应字体许可证。"),
                        modifier = Modifier.padding(top = 12.dp))
                }
            },
            confirmButton = {
                TextButton(onClick = { install(pending.packs) }) { Text(L10n.t("继续安装")) }
            },
            dismissButton = {
                TextButton(onClick = { confirm = null }) { Text(L10n.t("取消")) }
            },
        )
        is Confirm.Uninstall -> AlertDialog(
            onDismissRequest = { confirm = null },
            title = { Text(L10n.t("卸载字体？")) },
            text = { Text(L10n.f("将移除 MarkLeaf 管理的“%s”字体文件。", pending.pack.displayName)) },
            confirmButton = {
                TextButton(onClick = { uninstall(pending.pack) }) { Text(L10n.t("卸载")) }
            },
            dismissButton = {
                TextButton(onClick = { confirm = null }) { Text(L10n.t("取消")) }
            },
        )
        null -> Unit
    }
}

private sealed class Confirm {
    data class Install(val packs: List<Pack>) : Confirm()
    data class Uninstall(val pack: Pack) : Confirm()
}

private fun styleDisplayName(styleId: String): String = when (styleId) {
    "notebook" -> "笔记本"
    "latex" -> "LaTeX"
    "retro-print" -> "印刷品(铅字排印)"
    else -> styleId
}

private fun statusText(pack: Pack, status: Status?): String = when {
    !pack.isInstallable -> L10n.t(pack.unavailableReason ?: "该字体包暂不可自动安装。")
    status == Status.INSTALLED -> L10n.t("已安装")
    status == Status.PARTIAL -> L10n.t("安装不完整，可重新安装")
    else -> L10n.t("未安装")
}

private fun failureMessage(result: OptionalFontStore.InstallResult.Failed): String = when (result.reason) {
    OptionalFontStore.Reason.NETWORK -> L10n.t("无法连接 GitHub，请检查网络连接后重试。")
    OptionalFontStore.Reason.CHECKSUM -> L10n.t("下载文件校验失败，未安装任何字体。")
    OptionalFontStore.Reason.ARCHIVE -> L10n.t("字体内部名称与清单不一致，未安装任何字体。")
    OptionalFontStore.Reason.IO -> L10n.t("下载或安装字体时发生错误，请稍后重试。")
    OptionalFontStore.Reason.UNAVAILABLE -> L10n.t("该字体包暂不可自动安装。")
}
