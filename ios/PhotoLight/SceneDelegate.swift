import UIKit

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options connectionOptions: UIScene.ConnectionOptions
    ) {
        guard let windowScene = scene as? UIWindowScene else {
            return
        }

        // Winit 0.30 creates its UIWindow without a UIWindowScene. The
        // bridge attaches Winit's windows to this scene.
        PhotoLightSetWindowScene(windowScene)

        // Launched from the app icon's quick action.
        if let shortcut = connectionOptions.shortcutItem {
            _ = photoLightHandleShortcut(shortcut)
        }
    }

    func windowScene(
        _ windowScene: UIWindowScene,
        performActionFor shortcutItem: UIApplicationShortcutItem,
        completionHandler: @escaping (Bool) -> Void
    ) {
        completionHandler(photoLightHandleShortcut(shortcutItem))
    }
}
