// MarkLeaf for Linux: 在 WebKitGTK 中提供 window.chrome.webview (WebView2) 兼容桥。
// 与 macOS shim 的差异:
//   1. postMessage 走字符串传输(JSON.stringify),Rust 侧统一按字符串解析,
//      规避 JSC 值桥接的版本差异(对齐 Android 桥的取舍)。
//   2. 无需 URL 重写:Linux 图片走原生 markleaf-asset:// 自定义 scheme,
//      由内核 native-capabilities 的 assetOrigin Linux 分支直接产出。
//   3. 选区看护(见下):WebKitGTK 失焦时会清掉页面选区,macOS 的 WKWebView 不会。
(function () {
  'use strict';
  if (window.chrome && window.chrome.webview && typeof window.chrome.webview.postMessage === 'function') {
    return;
  }
  var listeners = [];
  var webview = {
    hostPlatform: 'Linux',
    postMessage: function (message) {
      window.webkit.messageHandlers.markleafHost.postMessage(JSON.stringify(message));
    },
    postMessageWithAdditionalObjects: function (message) {
      // WebKitGTK 消息处理器无法序列化 File 对象;与 macOS 同,仅转发消息体。
      window.webkit.messageHandlers.markleafHost.postMessage(JSON.stringify(message));
    },
    addEventListener: function (type, listener) {
      if (type === 'message' && typeof listener === 'function') {
        listeners.push(listener);
      }
    }
  };
  try {
    Object.defineProperty(window, 'chrome', { value: window.chrome || {}, writable: true, configurable: true });
    Object.defineProperty(window.chrome, 'webview', { value: webview, writable: true, configurable: true });
  } catch (e) {
    window.chrome = window.chrome || {};
    window.chrome.webview = webview;
  }

  // ---- 选区看护 ----
  // WebKitGTK 在 WebView 失去键盘焦点时清掉页面选区;内核这时还没收到 blur,跟着把状态里的
  // 选区也塌缩掉(macOS 的 WKWebView 不清选区,内核因此没有防着这一手)。会抢焦点的对话框
  // 和菜单浮层都必须看护选区:不布防的话「插入超链接」会落在光标处而不是刚才的选区上,
  // 「选中文字 › 主菜单 › 加粗」也落不到选中的文字上。
  //   宿主弹出前调 __markleafLinux.armSelection(id):记下内核最后一次有焦点时的选区;
  //   此后第一条宿主命令执行前恢复,命令就落在原来的选区上;
  //   关闭时宿主调 releaseSelection(id):没有命令来过(取消、直接收起)就在这时恢复,与 macOS 一致。
  // id 区分各家的看护:从主菜单里打开对话框时,对话框接手,菜单关闭发出的收防不能撤掉它。
  // 没布防时这里什么都不做:查找栏等失焦期间由内核自己移动选区的流程不受影响。
  var lastSelection = null;
  var selectionGuard = null;

  function editorView() {
    var element = document.querySelector('.ProseMirror');
    // Tiptap 把 Editor 实例挂在它的根节点上。
    return element && element.editor ? element.editor.view : null;
  }

  // 记书签而不是选区本身:书签能在之后的文档上重新解析,而选区实例只认它诞生时的那个文档对象。
  function rememberSelection(view) {
    lastSelection = { bookmark: view.state.selection.getBookmark(), doc: view.state.doc };
  }

  // selectionchange 早于内核处理这次变化:下一轮再读状态。
  // 只在编辑器确实有焦点时记:失焦那一瞬间的 selectionchange 报的是被清掉的选区。
  document.addEventListener('selectionchange', function () {
    setTimeout(function () {
      var view = editorView();
      if (view && document.hasFocus() && document.activeElement === view.dom) rememberSelection(view);
    }, 0);
  });

  function armSelection(id) {
    // 每次都重新布防:后来者(菜单里打开的对话框)接手,沿用同一份选区。
    selectionGuard = lastSelection ? { id: id, bookmark: lastSelection.bookmark, doc: lastSelection.doc } : null;
  }

  function restoreGuardedSelection() {
    var guard = selectionGuard;
    selectionGuard = null;
    if (!guard) return;
    var view = editorView();
    // 布防之后文档变了(对话框开着时内核自己提交了修改):旧位置不可信,不恢复。
    if (!view || !view.state.doc.eq(guard.doc)) return;
    var selection = guard.bookmark.resolve(view.state.doc);
    if (!view.state.selection.eq(selection)) view.dispatch(view.state.tr.setSelection(selection));
    keepAfterRefocus(view);
  }

  // 宿主经 evaluateJavaScript 调用这两个入口。
  window.__markleafLinux = {
    armSelection: armSelection,
    releaseSelection: function (id) {
      // 不是自己的看护(已被别家接手):什么都不做。
      if (selectionGuard && selectionGuard.id === id) restoreGuardedSelection();
    },
  };

  // ---- 焦点回到编辑器时保住选区 ----
  // 对话框、菜单关闭后焦点回到 WebView,但 WebKitGTK 在页面层面处理「获得焦点」要晚上几百毫秒,
  // 并且会把它失焦那一刻记下的(已被清掉的)选区写回页面,内核有焦点了就跟着改:刚恢复的选区
  // 会再次消失,连着做第二次「选中文字 › 菜单 › 斜体」就落空。
  // 所以看护恢复选区之后(或命令执行完之后)记下当时内核的选区,编辑器一有焦点就盯一小会儿:
  // 选区被清掉就写回去。只有这之后用户又有新的操作(鼠标、键盘)才作罢:那些操作自己会放光标。
  // 触发这次命令或取消的点击本身不算:它发生在记下选区之前。
  var refocusSelection = null;
  var lastGesture = 0;
  function noteGesture() { lastGesture = Date.now(); }
  document.addEventListener('mousedown', noteGesture, true);
  document.addEventListener('keydown', noteGesture, true);
  document.addEventListener('touchstart', noteGesture, true);

  function keepAfterRefocus(view) {
    refocusSelection = { bookmark: view.state.selection.getBookmark(), doc: view.state.doc, notedAt: Date.now() };
  }

  document.addEventListener('focus', function (event) {
    var pending = refocusSelection;
    refocusSelection = null;
    var view = editorView();
    if (!pending || !view || event.target !== view.dom) return;
    keepSelectionAfterRefocus(pending.bookmark, pending.doc, pending.notedAt, [50, 150, 400]);
  }, true);

  function keepSelectionAfterRefocus(bookmark, doc, notedAt, delays) {
    if (!delays.length) return;
    setTimeout(function () {
      if (lastGesture > notedAt) return;
      var view = editorView();
      if (!view || !view.state.doc.eq(doc)) return;
      var selection = bookmark.resolve(view.state.doc);
      if (view.state.selection.eq(selection)) {
        // 还没被清:再看下一次(写回的时机不固定)。
        keepSelectionAfterRefocus(bookmark, doc, notedAt, delays.slice(1));
        return;
      }
      view.dispatch(view.state.tr.setSelection(selection));
    }, delays[0]);
  }

  // 宿主→前端方向不走本桥:宿主经 evaluateJavaScript 直接 window.postMessage,
  // 这里按 macOS shim 同款过滤规则把它分发给协议监听者。
  window.addEventListener('message', function (event) {
    var data = event && event.data;
    if (data && typeof data === 'object' && typeof data.protocolVersion === 'number') {
      var command = data.type === 'command' && data.payload ? data.payload.command : null;
      if (command) {
        var armedBy = selectionGuard ? selectionGuard.id : null;
        restoreGuardedSelection();
        // 命令执行完内核的选区可能已经换了位置(查找下一条、右键菜单收尾时的恢复):
        // 下一轮记下新的。右键菜单收尾的 endContextMenu 若在对话框布防期间到达,
        // 看护已被上面收走,而用户随后确认的那条命令还需要它:按新的选区重新布防。
        setTimeout(function () {
          var view = editorView();
          if (!view) return;
          rememberSelection(view);
          if (armedBy !== null) keepAfterRefocus(view);
          // 沿用原来的编号:之后对话框关闭时的收防才对得上。
          if (armedBy !== null && command === 'endContextMenu' && selectionGuard === null && lastSelection) {
            selectionGuard = { id: armedBy, bookmark: lastSelection.bookmark, doc: lastSelection.doc };
          }
        }, 0);
      }
      for (var i = 0; i < listeners.length; i++) {
        try { listeners[i]({ data: data }); } catch (e) { /* ignore */ }
      }
    }
  });
})();
