import AppKit
import WebKit

/// Render each slice at the requested output resolution, independent of display scale.
final class ImageHTMLExporter: NSObject, WKNavigationDelegate {
    private var webView: WKWebView?
    private var completion: ((Result<[URL], Error>) -> Void)?
    private var saveBaseURL: URL?
    private var options: ExportOptions?
    private var strongSelf: ImageHTMLExporter?
    private var watchdog: DispatchWorkItem?
    private var urls: [URL] = []

    enum ImageExportError: LocalizedError {
        case timeout, snapshotFailed, invalidOptions, cancelled

        var errorDescription: String? {
            switch self {
            case .timeout: return L10n.t("图像导出超时")
            case .snapshotFailed: return L10n.t("无法生成图像内容")
            case .invalidOptions: return L10n.t("图像导出参数无效")
            case .cancelled: return L10n.t("已取消图像预览")
            }
        }
    }

    func export(
        html: String,
        options: ExportOptions,
        saveBaseURL: URL,
        completion: @escaping (Result<[URL], Error>) -> Void
    ) {
        guard ImageExportPolicy.isValid(options) else {
            completion(.failure(ImageExportError.invalidOptions))
            return
        }
        self.completion = completion
        self.saveBaseURL = saveBaseURL
        self.options = options
        self.strongSelf = self
        urls = []

        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        // Start small so scrollHeight measures content, including short documents.
        let webView = WKWebView(frame: NSRect(x: 0, y: 0, width: options.imageContentWidth, height: 1),
                                configuration: configuration)
        webView.navigationDelegate = self
        self.webView = webView
        // The macOS width setting is the entire bitmap, including the document
        // gutters. Fit before fonts, math and scrollHeight are measured.
        var page = html
        if let end = page.range(of: "</head>") {
            page.insert(contentsOf: """
                <style>
                body.markleaf-export-image,
                body.markleaf-export-image #export-root,
                body.markleaf-export-image .markleaf-document {
                    box-sizing: border-box;
                    width: 100%;
                }
                </style>
                """, at: end.lowerBound)
        }
        webView.loadHTMLString(page, baseURL: nil)
        let watchdog = DispatchWorkItem { [weak self] in self?.finish(.failure(ImageExportError.timeout)) }
        self.watchdog = watchdog
        DispatchQueue.main.asyncAfter(deadline: .now() + 60, execute: watchdog)
    }

    func cancel() {
        finish(.failure(ImageExportError.cancelled))
    }

    private func finish(_ result: Result<[URL], Error>) {
        guard let completion else { return }
        self.completion = nil
        watchdog?.cancel()
        webView?.stopLoading()
        webView?.navigationDelegate = nil
        webView = nil
        completion(result)
        strongSelf = nil
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        finish(.failure(error))
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        finish(.failure(error))
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        // Fonts and images can change wrapping and document height after didFinish.
        webView.callAsyncJavaScript("""
            await document.fonts.ready;
            await Promise.all(Array.from(document.images, image => image.decode().catch(() => {})));
            const height = Math.max(document.documentElement.scrollHeight, document.body.scrollHeight);
            const pages = window.__markleafImagePages?.(Math.ceil(height * scale), scale, limit) ?? [];
            const paint = document.createElement('canvas').getContext('2d');
            paint.fillStyle = getComputedStyle(document.body).backgroundColor;
            paint.fillRect(0, 0, 1, 1);
            return {height, pages, background: Array.from(paint.getImageData(0, 0, 1, 1).data)};
            """, arguments: ["scale": options?.imageScale ?? 1, "limit": options?.imageMaxHeight ?? 12000], in: nil, in: .page) { [weak self] result in
            guard let self, self.webView === webView, let options = self.options else { return }
            guard case .success(let value) = result, let metrics = value as? [String: Any],
                  let height = metrics["height"] as? Double, let pages = metrics["pages"] as? [[Int]],
                  let rgba = metrics["background"] as? [Double], rgba.count == 4,
                  height.isFinite, height > 0, height * options.imageScale < Double(Int.max) else {
                self.finish(.failure(ImageExportError.snapshotFailed))
                return
            }
            let pixelHeight = Int(ceil(height * options.imageScale))
            webView.setFrameSize(NSSize(width: options.imageContentWidth, height: height))
            self.captureFullPage(webView, totalPixelHeight: pixelHeight, pages: pages, rgba: rgba)
        }
    }

    private func captureFullPage(_ webView: WKWebView, totalPixelHeight: Int, pages: [[Int]], rgba: [Double]) {
        guard self.webView === webView, let options, let baseURL = saveBaseURL else { return }
        let pixelWidth = Int(options.imageContentWidth * options.imageScale)
        let configuration = WKSnapshotConfiguration()
        configuration.rect = NSRect(x: 0, y: 0, width: options.imageContentWidth,
                                    height: Double(totalPixelHeight) / options.imageScale)
        // WebKit's snapshotWidth is in points; its bitmap includes backing scale.
        let backingScale = webView.window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 1
        configuration.snapshotWidth = NSNumber(value: Double(pixelWidth) / backingScale)
        webView.takeSnapshot(with: configuration) { [weak self] image, error in
            guard let self, self.webView === webView else { return }
            do {
                guard let image else { throw error ?? ImageExportError.snapshotFailed }
                try autoreleasepool {
                    guard let cgImage = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
                        throw ImageExportError.snapshotFailed
                    }
                    let outputWidth = cgImage.width
                    let outputHeight = cgImage.height
                    let maxHeight = Int(options.imageMaxHeight)
                    // Legacy HTML supplied by external callers has no page planner.
                    let slices = pages.isEmpty ? stride(from: 0, to: outputHeight, by: maxHeight).map {
                        [$0, min(maxHeight, outputHeight - $0), 0, 0]
                    } : pages
                    let sliceCount = slices.count
                    var offset = 0
                    for (index, page) in slices.enumerated() {
                        guard page.count == 4, page[0] == offset, page[1] > 0,
                              page.dropFirst().allSatisfy({ (0...maxHeight).contains($0) }),
                              page[1] + page[2] + page[3] <= maxHeight, page[1] <= outputHeight - offset else {
                            throw ImageExportError.snapshotFailed
                        }
                        let pixelY = offset
                        let sliceHeight = page[1]
                        let canvasHeight = sliceHeight + page[2] + page[3]
                        offset += sliceHeight
                        guard index != sliceCount - 1 || offset == outputHeight else { throw ImageExportError.snapshotFailed }
                        let target = sliceCount == 1 ? baseURL : baseURL.deletingLastPathComponent()
                            .appendingPathComponent(String(format: "%@-%02d.%@",
                                baseURL.deletingPathExtension().lastPathComponent, index + 1, baseURL.pathExtension))
                        // CGImage cropping uses pixel coordinates from the top edge.
                        guard let slice = cgImage.cropping(to: CGRect(x: 0, y: pixelY, width: outputWidth, height: sliceHeight)),
                              let context = CGContext(data: nil, width: outputWidth, height: canvasHeight,
                                  bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
                            throw ImageExportError.snapshotFailed
                        }
                        let rect = CGRect(x: 0, y: page[3], width: outputWidth, height: sliceHeight)
                        if options.imageFormat == "jpg" {
                            context.setFillColor(NSColor.white.cgColor)
                            context.fill(rect)
                        }
                        context.interpolationQuality = .high
                        if canvasHeight != sliceHeight {
                            let canvas = CGRect(x: 0, y: 0, width: outputWidth, height: canvasHeight)
                            if options.imageFormat == "jpg" { context.fill(canvas) }
                            context.setFillColor(red: rgba[0] / 255, green: rgba[1] / 255,
                                                 blue: rgba[2] / 255, alpha: rgba[3] / 255)
                            context.fill(canvas)
                        }
                        context.draw(slice, in: rect)
                        guard let bitmap = context.makeImage(),
                              let data = NSBitmapImageRep(cgImage: bitmap).representation(
                                using: options.imageFormat == "jpg" ? .jpeg : .png,
                                properties: [.compressionFactor: options.imageJpegQuality / 100]) else {
                            throw ImageExportError.snapshotFailed
                        }
                        try data.write(to: target, options: .atomic)
                        self.urls.append(target)
                    }
                }
                self.finish(.success(self.urls))
            } catch {
                self.finish(.failure(error))
            }
        }
    }
}
