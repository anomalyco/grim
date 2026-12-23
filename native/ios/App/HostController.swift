import QuartzCore
import QuickLook
import RuneView
import SafariServices
import UIKit

// MARK: - App-side iOS host bridge
//
// Services Rune's stock iOS shell does not provide. The Rust crate calls these through the
// `@_cdecl` entry points below (crates/app/src/ios_host.rs).

private final class HostPreviewSource: NSObject, QLPreviewControllerDataSource {
    let url: URL

    init(_ url: URL) {
        self.url = url
    }

    func numberOfPreviewItems(in controller: QLPreviewController) -> Int { 1 }

    func previewController(_ controller: QLPreviewController, previewItemAt index: Int) -> QLPreviewItem {
        url as NSURL
    }
}

private var hostBrowser: SFSafariViewController?
private var hostPreview: QLPreviewController?
private var hostPreviewSource: HostPreviewSource?
private var hostScopedURLs: [String: URL] = [:]
private let hostScopedLock = NSLock()

private func hostTopViewController() -> UIViewController? {
    let windows = UIApplication.shared.connectedScenes
        .compactMap { $0 as? UIWindowScene }
        .flatMap { $0.windows }
    let window = windows.first { $0.isKeyWindow } ?? windows.first
    var top = window?.rootViewController
    while let presented = top?.presentedViewController {
        top = presented
    }
    return top
}

@_cdecl("grim_open_in_app")
func grimOpenInApp(_ urlUtf8: UnsafePointer<CChar>?) -> Bool {
    guard let urlUtf8 else { return false }
    let raw = String(cString: urlUtf8)
    guard let url = URL(string: raw),
          let scheme = url.scheme?.lowercased(),
          scheme == "http" || scheme == "https"
    else { return false }
    let present = { () -> Bool in
        guard let top = hostTopViewController() else { return false }
        hostBrowser?.dismiss(animated: false)
        let sheet = SFSafariViewController(url: url)
        hostBrowser = sheet
        top.present(sheet, animated: true)
        return true
    }
    if Thread.isMainThread { return present() }
    var ok = false
    DispatchQueue.main.sync { ok = present() }
    return ok
}

@_cdecl("grim_dismiss_in_app_browser")
func grimDismissInAppBrowser() {
    let dismiss = {
        hostBrowser?.dismiss(animated: true)
        hostBrowser = nil
    }
    if Thread.isMainThread { dismiss() } else { DispatchQueue.main.async(execute: dismiss) }
}

@_cdecl("grim_preview_file")
func grimPreviewFile(_ pathUtf8: UnsafePointer<CChar>?) -> Bool {
    guard let pathUtf8 else { return false }
    let path = String(cString: pathUtf8)
    var isDir: ObjCBool = false
    guard FileManager.default.fileExists(atPath: path, isDirectory: &isDir), !isDir.boolValue else {
        return false
    }
    let url = URL(fileURLWithPath: path)
    let present = { () -> Bool in
        guard let top = hostTopViewController() else { return false }
        let preview = QLPreviewController()
        let source = HostPreviewSource(url)
        preview.dataSource = source
        hostPreviewSource = source
        hostPreview = preview
        top.present(preview, animated: true)
        return true
    }
    if Thread.isMainThread { return present() }
    var ok = false
    DispatchQueue.main.sync { ok = present() }
    return ok
}

@_cdecl("grim_request_paste_action")
func grimRequestPasteAction() -> Bool {
    let paste = { () -> Bool in
        UIApplication.shared.sendAction(#selector(UIResponder.paste(_:)), to: nil, from: nil, for: nil)
    }
    if Thread.isMainThread { return paste() }
    var sent = false
    DispatchQueue.main.sync { sent = paste() }
    return sent
}

@_cdecl("grim_security_scoped_bookmark")
func grimSecurityScopedBookmark(
    _ pathUtf8: UnsafePointer<CChar>?,
    _ outLen: UnsafeMutablePointer<Int>?
) -> UnsafeMutableRawPointer? {
    guard let pathUtf8, let outLen else { return nil }
    let url = URL(fileURLWithPath: String(cString: pathUtf8))
    do {
        let data = try url.bookmarkData(
            options: [],
            includingResourceValuesForKeys: nil,
            relativeTo: nil
        )
        guard !data.isEmpty, let buffer = malloc(data.count) else { return nil }
        data.copyBytes(to: buffer.assumingMemoryBound(to: UInt8.self), count: data.count)
        outLen.pointee = data.count
        return buffer
    } catch {
        return nil
    }
}

@_cdecl("grim_resolve_security_scoped_bookmark")
func grimResolveSecurityScopedBookmark(
    _ data: UnsafeRawPointer?,
    _ len: Int,
    _ outRefreshed: UnsafeMutablePointer<UnsafeMutableRawPointer?>?,
    _ outRefreshedLen: UnsafeMutablePointer<Int>?
) -> UnsafeMutablePointer<CChar>? {
    guard let data, len > 0 else { return nil }
    let bytes = Data(bytes: data, count: len)
    var stale = false
    do {
        let url = try URL(
            resolvingBookmarkData: bytes,
            options: [],
            relativeTo: nil,
            bookmarkDataIsStale: &stale
        )
        let path = url.resolvingSymlinksInPath().path
        _ = url.startAccessingSecurityScopedResource()
        hostScopedLock.lock()
        hostScopedURLs[path] = url
        hostScopedLock.unlock()
        if stale, let outRefreshed, let outRefreshedLen,
           let fresh = try? url.bookmarkData(
               options: [],
               includingResourceValuesForKeys: nil,
               relativeTo: nil
           ),
           !fresh.isEmpty, let buffer = malloc(fresh.count) {
            fresh.copyBytes(to: buffer.assumingMemoryBound(to: UInt8.self), count: fresh.count)
            outRefreshed.pointee = buffer
            outRefreshedLen.pointee = fresh.count
        }
        return path.withCString { strdup($0) }
    } catch {
        return nil
    }
}

@_cdecl("grim_stop_security_scoped_access")
func grimStopSecurityScopedAccess(_ pathUtf8: UnsafePointer<CChar>?) {
    guard let pathUtf8 else { return }
    let path = URL(fileURLWithPath: String(cString: pathUtf8)).resolvingSymlinksInPath().path
    hostScopedLock.lock()
    let url = hostScopedURLs.removeValue(forKey: path)
    hostScopedLock.unlock()
    url?.stopAccessingSecurityScopedResource()
}

@_cdecl("grim_free")
func grimFree(_ ptr: UnsafeMutableRawPointer?) {
    free(ptr)
}

/// Minimal UIKit host: the whole interface is Rune (`RuneViewController` + `CAMetalLayer`-backed
/// `RuneView`); `RuneViewController` handles lifecycle pause/resume, memory warnings, safe areas,
/// and the software keyboard inset. System chrome (status bar, home indicator, deferred edges)
/// is delegated to it below, so the preferences come from the Rust app's `SystemChrome` — Grim
/// uses the platform defaults, which also keeps the iPadOS windowed-mode chrome (traffic
/// lights, menu bar, grabber) clear of the content through the safe area.
final class HostController: UIViewController {
    private var runeController: RuneViewController?

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 0.969, green: 0.961, blue: 0.945, alpha: 1.0)

        let controller = RuneViewController(factory: { grim_ios_create_view() })
        addChild(controller)
        controller.view.frame = view.bounds
        controller.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(controller.view)
        controller.didMove(toParent: self)
        runeController = controller
        setNeedsStatusBarAppearanceUpdate()
        setNeedsUpdateOfHomeIndicatorAutoHidden()
        setNeedsUpdateOfScreenEdgesDeferringSystemGestures()
    }

    override var supportedInterfaceOrientations: UIInterfaceOrientationMask {
        UIDevice.current.userInterfaceIdiom == .pad ? .all : .allButUpsideDown
    }
    override var childForStatusBarHidden: UIViewController? { runeController }
    override var childForStatusBarStyle: UIViewController? { runeController }
    override var childForHomeIndicatorAutoHidden: UIViewController? { runeController }
    override var childForScreenEdgesDeferringSystemGestures: UIViewController? { runeController }
}
