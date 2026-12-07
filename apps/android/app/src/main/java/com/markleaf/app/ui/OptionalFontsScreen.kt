package com.markleaf.app.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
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

/** 安装可选字体（对齐桌面 OptionalFontsWindowController）：每个字体包一行，
 *  列出所用排版样式、字体包、状态；可安装、卸载、查看许可证。
 *  字体只在 MarkLeaf 内生效（应用私有目录 + WebView 拦截器），不安装到系统。 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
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
    var selected by remember { mutableStateOf(setOf<String>()) }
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
        progressFraction = 0f
        progressText = L10n.f("正在连接 %s…", packs.first().displayName)
        scope.launch {
            var changed = false
            for ((index, pack) in packs.withIndex()) {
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
                } else {
                    failure = failureMessage(result as OptionalFontStore.InstallResult.Failed)
                    break
                }
            }
            busy = false
            progressText = ""
            progressFraction = null
            selected = emptySet()
            refresh()
            if (changed) onInstalledChanged()
        }
    }

    fun uninstall(packs: List<Pack>) {
        confirm = null
        packs.forEach { store.uninstall(it) }
        selected = emptySet()
        refresh()
        onInstalledChanged()
    }

    val installableMissing = OptionalFontCatalog.packs.filter {
        it.isInstallable && statuses[it.id] != Status.INSTALLED
    }
    val installedSelected = OptionalFontCatalog.packs.filter { it.id in selected && statuses[it.id] == Status.INSTALLED }

    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { Text(L10n.t("安装可选字体")) },
        text = {
            Column(modifier = Modifier.verticalScroll(rememberScrollState())) {
                // 窗口里只说明「不装进系统」；许可证的知情同意放在安装前的确认框里
                Text(
                    L10n.t("这些字体只在 MarkLeaf 内生效，不会安装到系统。"),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                // 表头与数据行共用一组列宽。复选框放在行首、不占文字列的宽度：
                // 「Computer Modern」是不可断的长词，挤在复选框旁边会被从中间断开。
                // 复选框关掉 48dp 的最小触控尺寸——整行本来就可点击切换，
                // 它实际多占的宽度会把后面的列挤得和表头对不齐。
                Row(modifier = Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 4.dp)) {
                    Spacer(Modifier.width(CHECKBOX_WIDTH))
                    Column(Modifier.weight(COL_STYLE).padding(end = COLUMN_GAP)) {
                        Text(L10n.t("所用排版样式"), style = MaterialTheme.typography.labelLarge, maxLines = 1)
                    }
                    Column(Modifier.weight(COL_PACK).padding(end = COLUMN_GAP)) {
                        Text(L10n.t("字体包"), style = MaterialTheme.typography.labelLarge, maxLines = 1)
                    }
                    Column(Modifier.weight(COL_STATUS)) {
                        Text(L10n.t("状态"), style = MaterialTheme.typography.labelLarge, maxLines = 1)
                    }
                }
                HorizontalDivider()
                OptionalFontCatalog.packs.forEach { pack ->
                    val installed = statuses[pack.id] == Status.INSTALLED
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .toggleable(
                                value = pack.id in selected,
                                enabled = pack.isInstallable && !busy,
                                onValueChange = { checked ->
                                    selected = if (checked) selected + pack.id else selected - pack.id
                                },
                            )
                            .padding(vertical = 2.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Box(Modifier.width(CHECKBOX_WIDTH)) {
                            if (pack.isInstallable) {
                                androidx.compose.runtime.CompositionLocalProvider(
                                    androidx.compose.material3.LocalMinimumInteractiveComponentEnforcement provides false,
                                ) {
                                    Checkbox(checked = pack.id in selected, enabled = !busy, onCheckedChange = null)
                                }
                            }
                        }
                        Text(
                            L10n.t(styleDisplayName(pack.styleId)),
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.weight(COL_STYLE).padding(end = COLUMN_GAP),
                        )
                        Text(
                            pack.displayName,
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.weight(COL_PACK).padding(end = COLUMN_GAP),
                        )
                        Column(Modifier.weight(COL_STATUS)) {
                            Text(statusText(pack, statuses[pack.id]), style = MaterialTheme.typography.bodySmall)
                            if (pack.licenseUrl != null) {
                                Text(
                                    L10n.t("查看许可证"),
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.primary,
                                    modifier = Modifier.clickable { onOpenLink(pack.licenseUrl) },
                                )
                            }
                        }
                    }
                }
                if (busy) {
                    LinearProgressIndicator(
                        progress = { progressFraction ?: 0f },
                        modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                    )
                    if (progressText.isNotEmpty()) {
                        Text(progressText, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(top = 4.dp))
                    }
                }
                failure?.let {
                    Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(top = 8.dp))
                }
            }
        },
        confirmButton = {
            Row {
                TextButton(
                    enabled = !busy && installableMissing.any { it.id in selected },
                    onClick = { confirm = Confirm.Install(installableMissing.filter { it.id in selected }) },
                ) { Text(L10n.t("安装所选")) }
                TextButton(
                    enabled = !busy && installableMissing.isNotEmpty(),
                    onClick = { confirm = Confirm.Install(installableMissing) },
                ) { Text(L10n.t("安装全部可用字体")) }
            }
        },
        dismissButton = {
            Row {
                TextButton(
                    enabled = !busy && installedSelected.isNotEmpty(),
                    onClick = { confirm = Confirm.Uninstall(installedSelected) },
                ) { Text(L10n.t("卸载所选")) }
                TextButton(onClick = onDismiss) { Text(L10n.t("关闭")) }
            }
        },
    )

    when (val pending = confirm) {
        is Confirm.Install -> AlertDialog(
            onDismissRequest = { confirm = null },
            title = { Text(L10n.t("安装字体")) },
            text = { Text(L10n.t("这些字体只在 MarkLeaf 内生效，不会安装到系统。继续即表示你同意相应字体许可证。")) },
            confirmButton = {
                TextButton(onClick = { install(pending.packs) }) { Text(L10n.t("继续安装")) }
            },
            dismissButton = {
                TextButton(onClick = { confirm = null }) { Text(L10n.t("取消")) }
            },
        )
        is Confirm.Uninstall -> AlertDialog(
            onDismissRequest = { confirm = null },
            title = { Text(L10n.t("卸载所选字体？")) },
            text = { Text(L10n.f("将移除 MarkLeaf 管理的“%s”字体文件。", pending.packs.joinToString("、") { it.displayName })) },
            confirmButton = {
                TextButton(onClick = { uninstall(pending.packs) }) { Text(L10n.t("卸载")) }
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
    data class Uninstall(val packs: List<Pack>) : Confirm()
}

private fun styleDisplayName(styleId: String): String = when (styleId) {
    "notebook" -> "笔记本"
    "latex" -> "LaTeX"
    "retro-print" -> "印刷品(铅字排印)"
    else -> styleId
}

private fun statusText(pack: Pack, status: Status?): String = when {
    !pack.isInstallable -> L10n.t(pack.unavailableReason ?: "该字体包暂不可自动安装。")
    status == Status.INSTALLED -> L10n.t("已由 MarkLeaf 安装")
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

/** 字体包表格的三列宽度：表头和数据行必须用同一组权重，否则列对不齐。
 *  第一列的表头「所用排版样式」是这一列最宽的内容，要放得下。 */
private val COL_STYLE = 1.2f
private val COL_PACK = 1.2f
private val COL_STATUS = 1.1f

/** 行首复选框占的宽度（不可安装的包没有复选框，留空对齐）。复选框本身是 20dp。 */
private val CHECKBOX_WIDTH = 28.dp

/** 字体包表格里列与列之间的间距。 */
private val COLUMN_GAP = 8.dp

