// Linux 专有的界面词条:macOS 两张表里没有的文案写在这里,键是简体中文原文,
// 占位写法与桌面表相同(%@ / %d / %%)。
//
// 每行是 (键, 繁体, English, 日本語)。三种译文必须齐全,也不许收进桌面表已有的键
// ——tests/l10n.rs 逐条校验;确属有意盖掉 macOS 译文的放 OVERRIDES。

/// Linux 专有词条。
pub const ENTRIES: &[(&str, &str, &str, &str)] = &[
    ("%d 个文档均无更改", "%d 個文件均無變更", "No changes in %d documents", "%d 件のドキュメントに変更はありません"),
    ("%d 个新文档请逐个选择保存位置", "%d 個新文件請逐一選擇儲存位置", "Choose a location for each of %d new documents", "新規ドキュメント %d 件の保存先を順に選択してください"),
    ("PDF 导出超时", "PDF 匯出逾時", "PDF export timed out", "PDF の書き出しがタイムアウトしました"),
    ("不支持的像素格式", "不支援的像素格式", "Unsupported pixel format", "サポートされていないピクセル形式"),
    ("不支持此图片来源", "不支援此圖片來源", "Unsupported image source", "この画像の取得元はサポートされていません"),
    ("保存全部：%@", "全部儲存：%@", "Save All: %@", "すべて保存：%@"),
    ("保存剪贴板图片失败：%@", "儲存剪貼簿圖片失敗：%@", "Failed to save the clipboard image: %@", "クリップボードの画像を保存できませんでした：%@"),
    ("下载原始图片失败", "下載原始圖片失敗", "Downloading the original image failed", "元の画像のダウンロードに失敗しました"),
    ("下载原始图片超时，请稍后重试。", "下載原始圖片逾時，請稍後重試。", "Downloading the original image timed out. Try again later.", "元の画像のダウンロードがタイムアウトしました。後でもう一度お試しください。"),
    ("写入失败：%@", "寫入失敗：%@", "Write failed: %@", "書き込みに失敗しました：%@"),
    ("图像导出失败：%@", "圖像匯出失敗：%@", "Image export failed: %@", "画像の書き出しに失敗しました：%@"),
    ("图片超过 64 MiB 大小限制。", "圖片超過 64 MiB 大小限制。", "Image exceeds the 64 MiB size limit.", "画像が64 MiBのサイズ制限を超えています。"),
    ("在文件管理器中显示", "在檔案管理員中顯示", "Reveal in File Manager", "ファイルマネージャに表示"),
    ("复制图片失败：%@", "複製圖片失敗：%@", "Failed to copy image: %@", "画像のコピーに失敗しました：%@"),
    ("导出失败：%@", "匯出失敗：%@", "Export failed: %@", "書き出しに失敗しました：%@"),
    ("导出超时", "匯出逾時", "Export timed out", "書き出しがタイムアウトしました"),
    ("导出的图片数据无效。", "匯出的圖片資料無效。", "The exported image data is invalid.", "書き出した画像データが無効です。"),
    ("尚未加载编辑器状态", "尚未載入編輯器狀態", "Editor status not loaded yet", "エディタの状態はまだ読み込まれていません"),
    ("已保存 %@", "已儲存 %@", "Saved %@", "%@ を保存しました"),
    ("已关闭只读模式", "已關閉唯讀模式", "Read-only mode off", "読み取り専用モードをオフ"),
    ("已关闭工作区", "已關閉工作區", "Workspace closed", "ワークスペースを閉じました"),
    ("已导出图像", "已匯出影像", "Image exported", "画像を書き出しました"),
    ("已应用样式与配色", "已套用樣式與配色", "Style and color scheme applied", "スタイルと配色を適用しました"),
    ("已开启只读模式", "已開啟唯讀模式", "Read-only mode on", "読み取り専用モードをオン"),
    ("已打开 %@", "已開啟 %@", "Opened %@", "%@ を開きました"),
    ("已插入 %d 张图片", "已插入 %d 張圖片", "Inserted %d images", "%d 枚の画像を挿入しました"),
    ("已显示状态栏", "已顯示狀態列", "Status bar shown", "ステータスバーを表示しました"),
    ("已移动到 %@", "已移動到 %@", "Moved to %@", "%@ に移動しました"),
    ("已移动到工作区根", "已移動到工作區根目錄", "Moved to the workspace root", "ワークスペースのルートに移動しました"),
    ("已请求保存 %d 个", "已請求儲存 %d 個", "Save requested for %d", "%d 件の保存を要求しました"),
    ("已隐藏状态栏", "已隱藏狀態列", "Status bar hidden", "ステータスバーを隠しました"),
    ("打印失败：%@", "列印失敗：%@", "Printing failed: %@", "印刷に失敗しました：%@"),
    ("按名称升序", "依名稱遞增", "Sort by Name (Ascending)", "名前の昇順"),
    ("按名称降序", "依名稱遞減", "Sort by Name (Descending)", "名前の降順"),
    ("文件夹将连同内容一起删除。", "資料夾將連同內容一起刪除。", "The folder and all its contents will be deleted.", "フォルダとその中身はすべて削除されます。"),
    ("新建 Markdown 文档", "新增 Markdown 文件", "New Markdown Document", "Markdown ドキュメントを新規作成"),
    ("新建文件夹…", "新增資料夾…", "New Folder…", "新規フォルダ…"),
    ("新建纯文本文件", "新增純文字檔案", "New Plain Text File", "プレーンテキストファイルを新規作成"),
    ("名称不能为空", "名稱不能為空", "The name cannot be empty", "名前を空にすることはできません"),
    ("名称不能包含路径分隔符", "名稱不能包含路徑分隔符", "The name cannot contain a path separator", "名前にパス区切り文字を含めることはできません"),
    ("无 HOME 目录，无法定位回收站", "沒有 HOME 目錄，無法定位回收桶", "No HOME directory; the Trash cannot be located", "HOME ディレクトリがないため、ゴミ箱を見つけられません"),
    ("无法导出 PDF：%@", "無法匯出 PDF：%@", "Cannot export PDF: %@", "PDF を書き出せません：%@"),
    ("无法打开文件管理器：%@", "無法開啟檔案管理員：%@", "Cannot open the file manager: %@", "ファイルマネージャを開けませんでした：%@"),
    ("无法导出 PDF：打印没有生成文件", "無法匯出 PDF：列印沒有產生檔案", "Cannot export PDF: printing produced no file", "PDF を書き出せません：印刷でファイルが生成されませんでした"),
    ("无法导出 PDF：找不到可用的 PDF 打印机", "無法匯出 PDF：找不到可用的 PDF 印表機", "Cannot export PDF: no PDF printer is available", "PDF を書き出せません：利用できる PDF プリンターがありません"),
    ("无法读取 %@", "無法讀取 %@", "Could not read %@", "%@ を読み込めません"),
    ("无法读取 %@：%@", "無法讀取 %@：%@", "Could not read %@: %@", "%@ を読み込めません：%@"),
    ("无目标路径", "沒有目標路徑", "No target path", "保存先のパスがありません"),
    ("未命名文档无法在工作区定位", "未命名文件無法在工作區定位", "The untitled document cannot be located in the workspace", "無題のドキュメントはワークスペースで見つけられません"),
    ("未命名文档没有路径", "未命名文件沒有路徑", "The untitled document has no path", "無題のドキュメントにパスがありません"),
    ("未命名文档请使用「另存为」", "未命名文件請使用「另存新檔」", "Use “Save As” for an untitled document", "無題のドキュメントには「別名で保存」を使ってください"),
    ("未能插入图片", "未能插入圖片", "Failed to insert image", "画像を挿入できませんでした"),
    ("标+", "標+", "H+", "見+"),
    ("标-", "標-", "H-", "見-"),
    ("此功能在 Linux 版尚未支持：%@", "此功能在 Linux 版尚未支援：%@", "This feature is not available in the Linux version yet: %@", "この機能は Linux 版ではまだサポートされていません：%@"),
    ("没有可导出的文档", "沒有可匯出的文件", "No document to export", "書き出せるドキュメントがありません"),
    ("没有可重新打开的标签", "沒有可重新開啟的標籤", "No closed tab to reopen", "開き直せるタブはありません"),
    ("没有打开的文档", "沒有開啟的文件", "No document open", "開いているドキュメントがありません"),
    ("没有最近项目", "沒有最近項目", "No Recent Items", "最近の項目はありません"),
    ("版本 %@", "版本 %@", "Version %@", "バージョン %@"),
    ("确定删除 %@？%@", "確定要刪除 %@？%@", "Delete %@? %@", "%@ を削除しますか？%@"),
    ("移动失败：%@", "移動失敗：%@", "Failed to move: %@", "移動に失敗しました：%@"),
    ("读取失败：%@", "讀取失敗：%@", "Failed to read: %@", "読み込みに失敗しました：%@"),
    ("过滤标题", "篩選標題", "Filter Headings", "見出しを絞り込み"),
    ("错误：%@", "錯誤：%@", "Error: %@", "エラー：%@"),
    ("预览失败（仍可导出）", "預覽失敗（仍可匯出）", "Preview unavailable. You can still export.", "プレビューを表示できません（書き出しは可能です）"),
    // 保存冲突(照 Windows 的措辞)。「比较」是 Windows 专属的对话框,Linux 不做。
    ("检测到外部修改", "偵測到外部修改", "External Change Detected", "外部変更を検出"),
    ("强制覆盖", "強制覆蓋", "Force Overwrite", "強制上書き"),
    (
        "磁盘上的“%@”已被其他程序修改。MarkLeaf 不会静默覆盖该版本。\n\n请选择如何处理当前编辑内容：",
        "磁碟上的「%@」已被其他程式修改。MarkLeaf 不會靜默覆蓋該版本。\n\n請選擇如何處理目前編輯內容：",
        "“%@” on disk has been modified by another program. MarkLeaf will not silently overwrite that version.\n\nChoose how to handle your current edits:",
        "ディスク上の「%@」が他のプログラムによって変更されました。MarkLeaf はそのバージョンを黙って上書きしません。\n\n現在の編集内容をどのように処理しますか？",
    ),
    ("已取消保存，外部版本未被覆盖", "已取消儲存，外部版本未被覆蓋", "Save cancelled — external version was not overwritten", "保存をキャンセル — 外部バージョンは上書きされませんでした"),
    // 主菜单的形态(视图菜单里的勾选):菜单栏还是汉堡按钮。Linux 专有。
    ("显示菜单栏", "顯示選單列", "Show Menu Bar", "メニューバーを表示"),
    ("已显示菜单栏", "已顯示選單列", "Menu bar shown", "メニューバーを表示しました"),
    ("已隐藏菜单栏", "已隱藏選單列", "Menu bar hidden", "メニューバーを隠しました"),
    // 偏好设置(五页窗口):恢复默认、快捷键入口与 Ctrl+滚轮选项。
    ("确定要恢复当前页面的默认设置吗？", "確定要恢復目前頁面的預設設定嗎？", "Restore the default settings for this page?", "このページの設定を既定値に戻しますか？"),
    ("已恢复默认设置", "已恢復預設設定", "Default settings restored", "設定を既定値に戻しました"),
    ("只恢复当前页面，不删除最近项目与会话。", "只會恢復目前頁面，不會刪除最近項目與工作階段。", "Only this page is reset. Recent items and the session are kept.", "このページだけを既定値に戻します。最近使った項目とセッションは保持されます。"),
    ("跟随系统", "跟隨系統", "Follow System", "システムに従う"),
    ("繁體中文", "繁體中文", "Traditional Chinese", "繁體中文"),
    ("日本語", "日本語", "Japanese", "日本語"),
    ("韩语", "韓語", "Korean", "韓国語"),
    ("完成", "完成", "Done", "完了"),
    ("选择字体…", "選擇字型…", "Choose Font…", "フォントを選択…"),
    ("字号", "字號", "Font Size", "フォントサイズ"),
    ("行高", "行高", "Line Height", "行の高さ"),
    ("正文最大宽度", "內文最大寬度", "Maximum Content Width", "本文の最大幅"),
    ("CJK 自动间距", "CJK 自動間距", "CJK Auto Spacing", "CJK 自動スペース"),
    ("自适应对齐", "自適應對齊", "Adaptive Justification", "適応配置"),
    ("允许拖动表格列宽", "允許拖曳表格欄寬", "Allow Dragging Table Columns", "表の列幅をドラッグで変更"),
    ("CJK 语言", "CJK 語言", "CJK Language", "CJK 言語"),
    ("Shift+回车硬换行", "Shift+Enter 硬換行", "Shift+Enter Hard Break", "Shift+Enter で強制改行"),
    ("转义字面符号", "轉義字面符號", "Escape Literal Symbols", "リテラル記号をエスケープ"),
    ("反引号", "反引號", "Backtick", "バッククォート"),
    ("波浪号", "波浪號", "Tilde", "チルダ"),
    ("星号", "星號", "Asterisk", "アスタリスク"),
    ("短横线", "短橫線", "Dash", "ハイフン"),
    ("加号", "加號", "Plus", "プラス"),
    ("全字匹配", "全字符合", "Whole Word", "単語単位"),
    ("已替换 %d 处", "已替換 %d 處", "Replaced %d occurrences", "%d 件置換しました"),
    ("Markdown 语法", "Markdown 語法", "Markdown Syntax", "Markdown 構文"),
    ("转义 Markdown 字面符号", "轉義 Markdown 字面符號", "Escape Markdown Literal Symbols", "Markdown リテラル記号をエスケープ"),
    ("使用 Ctrl + 滚轮进行缩放", "使用 Ctrl + 滾輪進行縮放", "Zoom with Ctrl + scroll wheel", "Ctrl + ホイールでズーム"),
];

/// 有意盖掉桌面表译文的键。
pub const OVERRIDES: &[(&str, &str, &str, &str)] = &[
    ("上: %@mm, 下: %@mm\n左: %@mm, 右: %@mm", "上: %@mm、下: %@mm\n左: %@mm、右: %@mm", "Top: %@mm, Bottom: %@mm\nLeft: %@mm, Right: %@mm", "上: %@mm、下: %@mm\n左: %@mm、右: %@mm"),
];

/// 查补充表(覆盖优先)。语言不在三语种内时返回 None。
pub fn lookup(language: &str, key: &str) -> Option<&'static str> {
    let index = match language {
        "zh-Hant" => 1,
        "en-US" => 2,
        "ja-JP" => 3,
        _ => return None,
    };
    let entry = OVERRIDES
        .iter()
        .chain(ENTRIES)
        .find(|entry| entry.0 == key)?;
    Some(match index {
        1 => entry.1,
        2 => entry.2,
        _ => entry.3,
    })
}
