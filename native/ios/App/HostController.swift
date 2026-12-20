import QuartzCore
import RuneView
import UIKit

/// Minimal UIKit host: the whole interface is Rune (`RuneViewController` + `CAMetalLayer`-backed
/// `RuneView`); `RuneViewController` handles lifecycle pause/resume, memory warnings, safe areas,
/// the software keyboard inset and system-chrome preferences from the Rust app.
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
    }

    override var supportedInterfaceOrientations: UIInterfaceOrientationMask {
        UIDevice.current.userInterfaceIdiom == .pad ? .all : .allButUpsideDown
    }
    override var prefersStatusBarHidden: Bool { true }
    override var prefersHomeIndicatorAutoHidden: Bool { true }
}
