import QuartzCore
import RuneView
import UIKit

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
