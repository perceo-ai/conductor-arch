import SwiftUI

@main
struct ArchductorApp: App {
    @UIApplicationDelegateAdaptor(RemoteNotificationDelegate.self) private var notificationDelegate
    @State private var model = AppModel()
    @Environment(\.scenePhase) private var scenePhase

    init() {
        // Before any bar exists. The UIKit appearance proxies are read when a
        // bar is created, so applying them from a view's `onAppear` leaves the
        // first bar on its system colours.
        Appearance.apply()
    }

    var body: some Scene {
        WindowGroup {
            RootShellView()
                .environment(model)
                .task {
                    RemoteNotificationDelegate.onDeviceToken = { token in
                        Task { await model.registerRemoteDeviceToken(token) }
                    }
                    await model.load()
                }
        }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active {
                Task { await model.handleForeground() }
            } else {
                model.handleLeavingFront()
            }
        }
    }
}
