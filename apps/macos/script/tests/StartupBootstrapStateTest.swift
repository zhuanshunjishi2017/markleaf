import Foundation

func expect(_ condition: @autoclosure () -> Bool, _ message: String) {
    guard condition() else {
        fputs("FAIL: \(message)\n", stderr)
        exit(1)
    }
}

// 启动阶段收到的「打开方式」请求早于 applicationDidFinishLaunching：
// 此时只能缓存，不能丢。
var initial = StartupBootstrapState()
expect(initial.cacheIncomingDocumentsIfNeeded(["/docs/a.md"]), "an early open request must be cached")
expect(initial.cacheIncomingDocumentsIfNeeded(["/docs/b.md", "/docs/a.md", "/docs/c.md"]),
       "further early open requests must be cached as well")
let completion = initial.complete()
expect(completion == .createInitialWindow(documentPath: "/docs/a.md", additionalDocumentPaths: ["/docs/b.md", "/docs/c.md"]),
       "without a restorable session the first request opens the initial window and the rest follow in order")
expect(initial.complete() == .noOp, "bootstrap completes only once")
expect(initial.completeByRestoringSession().isEmpty, "an already completed launch has nothing left to hand over")
expect(!initial.cacheIncomingDocumentsIfNeeded(["/docs/late.md"]),
       "after launch a later open request must go straight to the regular router")

// 回归：启动行为为「恢复上次会话」时，缓存的文件必须被交出来，
// 而不是随会话还原一起消失。
var restored = StartupBootstrapState()
expect(restored.cacheIncomingDocumentsIfNeeded(["/docs/a.md", "/docs/b.md"]),
       "an early open request must be cached before a session restore")
expect(restored.completeByRestoringSession() == ["/docs/a.md", "/docs/b.md"],
       "a restored session must hand over every document requested at launch, in order")
expect(restored.completeByRestoringSession().isEmpty, "pending launch documents are handed over only once")
expect(restored.complete() == .noOp, "a restored session must not also create an initial window")
expect(!restored.cacheIncomingDocumentsIfNeeded(["/docs/late.md"]),
       "after the restore a later open request must go straight to the regular router")

// 没有启动文件的普通启动：恢复会话后没有任何待打开的文档。
var plain = StartupBootstrapState()
expect(plain.completeByRestoringSession().isEmpty, "a plain launch has no pending documents to open")
expect(plain.complete() == .noOp, "completing by restore still finishes the bootstrap")

// 端到端时序：缓存 → 恢复会话 → 交还 → 常规外部文件路由。
// 「在外部文件中新建标签页」模式下，恢复出的窗口里必须出现要打开的文件。
var launch = StartupBootstrapState()
let requested = URL(fileURLWithPath: "/docs/requested.md")
expect(launch.cacheIncomingDocumentsIfNeeded([IncomingFileRouter.normalized(requested).path]),
       "the launch-time open request is cached while the app is still starting")
var newTabs: [URL] = []
for path in launch.completeByRestoringSession() {
    IncomingFileRouter.route(
        urls: [URL(fileURLWithPath: path)],
        mode: .newTab,
        activeEditor: true,
        openDocuments: [URL(fileURLWithPath: "/docs/restored.md")],
        activateExisting: { _ in expect(false, "the requested file is not the restored one") },
        replaceActive: { _ in expect(false, "new-tab mode must not replace the restored tab") },
        newTabInActiveWindow: { newTabs.append($0) },
        createWindow: { _ in expect(false, "a restored window is available, so no extra window is needed") }
    )
}
expect(newTabs == [IncomingFileRouter.normalized(requested)],
       "after a session restore the requested document must open as a new tab")

print("PASS")
