package com.markleaf.app.ui

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** EditorPrefs 的读取：与桌面共用的设置，缺省值要和桌面一致。 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class EditorPrefsTest {

    private val context = ApplicationProvider.getApplicationContext<Context>()

    @Test
    fun adaptiveJustificationIsOffByDefaultLikeTheDesktop() {
        // 「自适应两端对齐」在 macOS 和 Windows 上默认关闭。安卓 1.7.9 读取时缺省为开，
        // 同一份文档在两端排得不一样；对齐桌面后，从没动过开关的用户升级后段落断行会变一次
        // （更新内容 1.7.10 里有交代）。
        val fresh = context.getSharedPreferences("fresh", Context.MODE_PRIVATE)
        assertFalse(EditorPrefs.load(fresh).adaptiveJustification)
        // 数据类的缺省值是「恢复默认设置」的来源，两处必须是同一个值
        assertFalse(EditorPrefs().adaptiveJustification)
    }

    @Test
    fun adaptiveJustificationKeepsTheValueTheUserChose() {
        // 缺省只影响没存过这一项的；自己打开过的保持打开
        val prefs = context.getSharedPreferences("chosen", Context.MODE_PRIVATE)
        EditorPrefs().copy(adaptiveJustification = true).save(prefs)
        assertTrue(EditorPrefs.load(prefs).adaptiveJustification)
    }
}
