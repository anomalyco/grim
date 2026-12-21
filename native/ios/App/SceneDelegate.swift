import RuneView
import UIKit

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    /// Security-scoped URLs handed to Grim by Files / other apps, kept alive so the access
    /// started for them remains valid while the app runs.
    private static var scopedURLs: [URL] = []

    func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options connectionOptions: UIScene.ConnectionOptions
    ) {
        guard let windowScene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: windowScene)
        window.rootViewController = HostController()
        window.makeKeyAndVisible()
        self.window = window
        for context in connectionOptions.urlContexts {
            Self.open(context.url)
        }
    }

    func scene(_ scene: UIScene, openURLContexts URLContexts: Set<UIOpenURLContext>) {
        for context in URLContexts {
            Self.open(context.url)
        }
    }

    private static func open(_ url: URL) {
        if url.isFileURL && url.startAccessingSecurityScopedResource() {
            scopedURLs.append(url)
        }
        RuneViewHandle.openURL(url)
    }
}
