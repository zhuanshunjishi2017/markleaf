# MarkLeaf Linux 宿主

GTK4 + libadwaita + WebKitGTK 6.0 原生壳,与 Windows/macOS/Android/VS Code 端共享同一编辑内核(`packages/editor-web` dist 逐字节同源)。

## 功能(第一版)

- 可视化编辑与源码模式、工作区侧栏(树/搜索)、大纲、状态栏
- 多窗口 + 多标签(每标签常驻 WebView)、会话恢复、崩溃恢复(`.recovery.json` 共享格式)
- 原编码保留读写(BOM/GBK/UTF-16),无 BOM 的 UTF-16 也认得
- 保存(对齐两端):保存时磁盘上的文件已被别的程序改过,弹「检测到外部修改」——取消 / 重新加载 / 另存为… / 强制覆盖(Windows 的「比较」是平台专属,不做);另存为覆盖已有文件时只由保存框确认一次,不再报冲突;另存为改了扩展名(如 `.md` → `.txt`)后文档类型跟着变
- 外部修改(对齐 macOS):正在打开的文档被别的程序改动时问「重新加载 / 忽略」——文档有未保存的修改时说明重新加载会丢掉它们;选「忽略」后同一个变化不再追问;自己保存不触发提示;文件被外部删除时不动内容,只在状态栏说明(「文件已被外部删除」,有未保存的修改时是「…,当前内容未保存」)
- 编码切换(对齐 macOS 的三选一):状态栏编码菜单选了别的编码,问「按此编码重新打开」(丢掉当前内容,从磁盘重读;可能乱码时先再问一次)/「转换并保存为此编码」(把当前内容按新编码写回;当前内容写不进目标编码时不写,说明原因,编码退回)/「取消」;只读文档不换编码;US-ASCII 只写 ASCII(GBK 之外的扩展字符不算),GB2312 按 GBK 写(超集,兼容)
- 导出窗口(Ctrl+Shift+E,对齐 macOS「导出文档」):PDF / HTML / 长图(PNG、JPEG)三种格式,纸张、方向、页边距预设与自定义、HTML 页眉页脚、排版样式与配色方案,实时预览与页数/张数,「按上次设置导出」;打印走系统对话框
- 排版样式与配色主题(共享 `packages/styles` 样式目录)、深浅色跟随、四语言(zh-Hans/zh-Hant/en-US/ja-JP)、快捷键自定义(settings.json)
- 带参数的命令经对话框取参(对齐 macOS):插入/编辑超链接、插入表格(10×10 网格,可到 100×100)、插入脚注(编号 + 正文)、重设脚注编号、声明代码语言(常用语言 + 自定义)、编辑表格/图片标题、公式编号
- 选区看护:WebKitGTK 失焦时会清掉页面选区,对话框与菜单浮层弹出前后由页面脚本布防、恢复,命令落在原来的选区上;关闭后键盘焦点交还编辑器
- 其余需要宿主配合的命令(对齐 macOS):编辑公式源码、编辑/重新渲染/删除 Mermaid、转到脚注引用(找不到时提示)、转到脚注正文、删除脚注及引用、复制整段代码;代码块上的语言与复制按钮;查找栏显示「当前 / 总数」
- 图片命令(对齐两端):插入本地图片(校验扩展名与文件头,按设置拷到文档目录 `assets/`——同名自动编号——或引用原位置,文档未保存时引用原位置并提示)、更换选中的图片、插入来自互联网的图片(只写引用)、将图片另存为(按文件头识别格式,本地图片直接读、网络图片经页面的网络进程下载,30 秒与 64 MiB 上限);引用路径规则同 macOS(文档目录之内用相对路径,空格写成 `%20`)
- 剪贴板(对齐两端):「拷贝 / 拷贝为纯文本 / 拷贝为 Markdown / 拷贝为 HTML」由内核导出选区、宿主写系统剪贴板(格式化与 HTML 两种都同时提供 `text/html`,粘贴到富文本应用里保留格式),剪切再删去选区,「拷贝链接地址」只写地址;「粘贴 / 粘贴为纯文本」按文件 › 位图 › 文字与 HTML 的次序读剪贴板——文件管理器里复制的文件只取其中支持的图片,位图按设置存成 PNG(`clipboard-日期-时间.png`)放进文档目录 `assets/` 或图片默认目录,文字在可视化模式下照常解析 Markdown(代码块、行内代码等位置退回纯文本并提示),源码模式下一律按字面插入;键盘粘贴走 WebKit 自己的路径,页面里带图片的粘贴由内核转交宿主处理
- 拖放(对齐两端):从文件管理器把文件拖到编辑器上,图片按「文件图片」设置插入,Markdown / 纯文本文档在新标签打开,其余扩展名不处理;图片插在光标处,按拖入的先后
- 只读模式(对齐两端):「以只读方式打开」的文档从载入那一刻起就是只读;「视图 › 只读模式」切换,有未保存的修改时先走「保存 / 不保存 / 取消」;文件在磁盘上不可写的文档打开即只读且锁定,菜单解不开(状态栏说明「文件系统权限为只读」),另存为别的文件后才能编辑;对已在标签里、还能编辑的文档「以只读方式打开」先确认;只读时改文档的命令在宿主就被拦下(查找、拷贝、导出、视图命令照常),标签标题带「只读」
- 自定义 scheme:`markleaf://`(页面)与 `markleaf-asset://`(文档图片)

**已知降级**(显式声明,不静默):

- PDF 不支持页眉、页脚、页码与大纲书签:WebKitGTK 的打印管线不渲染固定定位元素,导出窗口的 PDF 页因此不显示页眉页脚选项(HTML 导出不受影响)。
- PDF 预览是不分页的排版预览加页数(页数来自一次真实的打印到文件),不是逐页预览:WebKitGTK 2.52 自带的 PDF 查看器加载文件时一直停在加载中。
- 带背景色打印时,页面底边距区域不上色(上、左、右边距正常)。
- 长图按高度分片(单文件整图可用);Unity 全局菜单。

## 构建(开发机为 macOS 时经容器)

```bash
# 0) 容器运行时:brew install colima && colima start(或 Docker Desktop)
# 1) 装配内核产物(宿主机):构建 editor dist → 注入 Linux shim → 资产清单
apps/linux/script/prepare_resources.sh
# 2) 构建/测试/冒烟/探针(容器,首次自动建镜像)
apps/linux/script/dev/container.sh build
apps/linux/script/dev/container.sh test
apps/linux/script/dev/container.sh clippy --workspace --all-targets -- -D warnings -A deprecated
apps/linux/script/dev/container.sh smoke
apps/linux/script/dev/container.sh probe <场景名>    # 按场景断言宿主行为:`probe list` 列出全部
# 3) 运行(容器内 xvfb;真机直接 cargo run)
apps/linux/script/dev/container.sh run bash -c \
  'Xvfb :97 -screen 0 1024x768x24 & sleep 1; DISPLAY=:97 GDK_BACKEND=x11 cargo run --bin markleaf'
```

Linux 真机(Ubuntu 24.04+/Fedora 40+):

```bash
sudo apt install libgtk-4-dev libadwaita-1-dev libwebkitgtk-6.0-dev build-essential pkg-config
corepack pnpm install:editor-web && corepack pnpm build:editor-web
MARKLEAF_USE_BUILT_EDITOR_WEB=1 apps/linux/script/prepare_resources.sh
cd apps/linux && cargo run --release --bin markleaf
```

## 环境变量(容器/无头调试用,真机无需)

- `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1`:容器无 user namespace 时 WebKit 沙箱豁免
- `GDK_BACKEND=x11`:无头运行(指定 Xvfb 的 `DISPLAY`)时必须设置。GTK 默认先试 Wayland:同一用户有桌面会话时(SSH 登录带着 `XDG_RUNTIME_DIR`),不设它就会连到真实桌面的合成器,窗口弹到桌面上、剪贴板写的也是桌面那一份,而不是 Xvfb
- `WEBKIT_DISABLE_COMPOSITING_MODE=1` / `WEBKIT_DISABLE_DMABUF_RENDERER=1` / `GSK_RENDERER=cairo`:无 GPU 显示环境
- `MARKLEAF_SMOKE_STRICT_PIXEL=1`:冒烟强制像素断言(默认无 GPU 环境降级告警)
- `MARKLEAF_EDITOR_ROOT`:编辑器资源目录(smoke 用)
- `MARKLEAF_STYLES_ROOT`:样式目录(缺省依次找可执行文件相对的 `share/markleaf/styles`、`resources/styles`、仓库的 `packages/styles`)

## 分发

- Flatpak:`apps/linux/script/flatpak/com.markleaf.MarkLeaf.yml`(org.gnome.Platform 48;沙箱权限 `--filesystem=home` 支撑工作区语义,理由见 appdata)
- AppImage:`apps/linux/script/appimage/build.sh`(实验性,ubuntu-24.04 栈捆绑)
- CI:`linux.yml`(push/PR)与 `release-linux.yml`(tag → Flatpak bundle + AppImage 挂 Release)

## 真机验收清单(发布前人工执行)

- [ ] GNOME 47+ 与 KDE 外观(HiDPI 缩放 1x/2x)
- [ ] Wayland 与 X11 会话各一次
- [ ] ibus 与 fcitx5 中文 IME(输入/选字/删除不丢字)
- [ ] 深浅色切换跟随系统
- [ ] 打开文件夹工作区:树/搜索/大纲、外部改动自动刷新
- [ ] 文档图片:相对路径与绝对路径的本地图片显示;引用工作区之外的图片、中文文件名、GIF/WebP;未命名文档里的相对路径图片不显示
- [ ] 右键菜单:光标在图片/表格/代码块/公式/脚注/Mermaid 上时出现各自的条目,置灰与桌面端一致;点子菜单里的条目后整个菜单收起;菜单关闭后不必点回正文就能继续输入
- [ ] 带参数的命令:插入超链接(地址为空或 scheme 不在白名单时「确定」不可用)、编辑超链接带出当前地址;插入表格默认 3×3,悬停网格点一下即选定;插入脚注(编号含方括号或正文为空时不可确认,重复编号有失败提示);重设脚注编号;声明代码语言(「未指定」清除声明);编辑表格标题;公式编号(光标不在块级公式里不弹)
- [ ] 选区与焦点:选中文字后经主菜单「格式 › 加粗」生效且选区仍在;取消对话框后选区仍在;菜单、对话框关闭后不必点回正文就能继续输入
- [ ] 代码块与脚注:点代码块上的语言按钮弹出选择器并改的是那个代码块;复制按钮与右键「复制整段代码」把代码放进剪贴板;光标在脚注定义上「转到引用」跳到引用处,没有引用时弹「找不到引用!」;查找栏显示「当前 / 总数」
- [ ] 图片命令:插入本地图片后文档目录下出现 `assets/` 且引用是相对路径;未保存的文档里插入则引用原位置并有提示;选中一张图片后「更换图片」换成新图而不是多出一张;改名成 `.png` 的文本文件被拒绝;「将图片另存为」写出的文件能打开;网络图片只写引用
- [ ] 剪贴板:选中文字后「拷贝 / 拷贝为 Markdown / 拷贝为 HTML」分别粘到纯文本应用与其他编辑器里内容正确;剪切删去选区;从别处拷来文字、「粘贴」与「粘贴为纯文本」的结果与桌面端一致;截图后直接 Ctrl+V、以及从文件管理器复制图片文件后「粘贴」,文档目录下出现 `assets/clipboard-*.png`
- [ ] 拖放:从文件管理器拖图片、Markdown 文档到编辑器上;光标在段落中间时图片插在光标处;拖一个不认识的文件什么都不发生
- [ ] 只读模式:菜单切换后不能编辑但能选字、拷贝、查找;有未保存修改时切只读弹出「保存 / 不保存 / 取消」,三个按钮的结果各自正确;`chmod -w` 的文件打开后是只读,菜单解不开,「另存为」到别的文件后恢复可编辑;标签标题带「只读」
- [ ] 保存:GBK 文件按原编码写回、UTF-16 BOM 保留;用别的程序改写正在编辑的文件后按保存,弹「检测到外部修改」,取消 / 重新加载 / 另存为… / 强制覆盖四个按钮的结果各自正确;另存为覆盖已有文件只问一次「是否替换」;另存为 `.txt` 后文档变成纯文本
- [ ] 外部修改:用别的程序改写正在打开的文件,弹出「文件已在外部修改」——重新加载后编辑器换成磁盘上的版本,忽略后内容不动且不再追问;有未保存修改时正文说明会丢修改;自己保存不弹框;删掉正在打开的文件,状态栏出现「文件已被外部删除」,内容还在
- [ ] 编码切换:状态栏选别的编码弹「更改文档编码」——「按此编码重新打开」后状态栏显示新编码且文档干净,「转换并保存为此编码」后文件按新编码重写,「取消」什么都不变;含 emoji 的文档转 US-ASCII 提示「当前内容无法无损转换为 US-ASCII。」且文件未动;转成 UTF-16 后关掉重开内容正确
- [ ] 崩溃恢复:kill -9 后重启恢复未保存内容
- [ ] 导出窗口:三种格式切换、预览随选项更新、页数/张数正确;PDF 的纸张/方向/边距生效
- [ ] HTML 导出自包含(图片内联、页眉页脚);长图 PNG/JPEG 的倍率与分片正确
- [ ] 打印对话框:浅色覆盖与背景色生效、分页正确
- [ ] Flatpak 安装包:portal 文件对话框、工作区目录访问
- [ ] AppImage 在 Ubuntu 22.04/24.04、Fedora 41、Arch 冒烟
- [ ] 大文档(≥1MB)打开/编辑流畅
- [ ] 主题所需字体缺失时的回退提示
