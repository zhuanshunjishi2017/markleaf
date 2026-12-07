package com.markleaf.app.ui

import com.markleaf.app.L10n
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** 「更多」菜单里的说明性对话框：关于。 */

/** 关于对话框（对齐桌面「关于 MarkLeaf」面板：名称、版本、构建号、简介）。
 *  桌面的面板不带链接；这里补「项目主页」和「GitHub 仓库」，与「在线帮助」同一地址。 */
@Composable
fun AboutDialog(version: String, build: String, onDismiss: () -> Unit, onOpenLink: (String) -> Unit) {
    val repository = "https://github.com/zhuanshunjishi2017/markleaf"
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(L10n.t("关于 MarkLeaf")) },
        text = {
            Column {
                Text("MarkLeaf", style = MaterialTheme.typography.titleMedium)
                Text(
                    L10n.t("Markdown 编辑器"),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    L10n.f("版本 %s（构建 %s）", version, build),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 4.dp),
                )
                LinkRow(L10n.t("项目主页"), Modifier.padding(top = 8.dp)) { onOpenLink(repository) }
                LinkRow(L10n.t("GitHub 仓库")) { onOpenLink(repository) }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(L10n.t("关闭")) } },
    )
}

@Composable
private fun LinkRow(label: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Text(
        label,
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.primary,
        modifier = modifier.clickable(onClick = onClick).padding(vertical = 6.dp),
    )
}
