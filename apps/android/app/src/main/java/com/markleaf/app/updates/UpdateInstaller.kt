package com.markleaf.app.updates

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import java.io.File

/** 把校验通过的安装包交给系统安装器。
 *
 *  Android 8.0 起安装未知来源的应用需要用户在本应用详情页显式授权
 *  （「允许来自此来源的应用」）。流程：canRequestPackageInstalls() 为真则直接
 *  调起安装器；否则先跳设置页，用户授权返回后再调起。 */
internal object UpdateInstaller {
    /** 请求「允许安装未知应用」时用的 requestCode，宿主在 onActivityResult 里据此重试安装。 */
    const val REQUEST_INSTALL_PERMISSION = 7101

    fun installPermissionGranted(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.O || context.packageManager.canRequestPackageInstalls()

    /** 申请安装权限：跳到本应用的「安装未知应用」设置页。 */
    fun requestInstallPermission(activity: Activity) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        runCatching {
            activity.startActivity(
                Intent(
                    Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:${activity.packageName}"),
                )
            )
        }
    }

    /** 调起系统安装器安装 [apk]。用户在系统界面里确认后才会真正安装。
     *  调起失败时返回 false（安装包保留，用户可重试）。 */
    fun install(activity: Activity, apk: File): Boolean {
        val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.updates", apk)
        val intent = Intent(Intent.ACTION_INSTALL_PACKAGE).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        return runCatching { activity.startActivity(intent) }.isSuccess
    }
}
