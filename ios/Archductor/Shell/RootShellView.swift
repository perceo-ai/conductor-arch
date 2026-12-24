import ArchcarKit
import SwiftUI

/// The whole app: the sidebar on the left and one pane beside it, the way
/// the desktop is laid out.
struct RootShellView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.colorScheme) private var systemScheme
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    @AppStorage(AppearancePreference.storageKey) private var appearance = AppearancePreference.dark

    @State private var shell = ShellState()
    @State private var showMissingChat = false

    private var scheme: ColorScheme { appearance.colorScheme ?? systemScheme }
    private var palette: Palette { scheme == .light ? Theme.light : Theme.dark }

    var body: some View {
        HStack(spacing: 0) {
            if shell.sidebarShown {
                SidebarView()
                    .frame(width: ShellMetrics.sidebarWidth(compact: verticalSizeClass == .compact))
                    .transition(.move(edge: .leading))
            } else {
                VStack {
                    SidebarToggle()
                    Spacer(minLength: 0)
                }
                .padding(.vertical, ShellMetrics.gap)
                .frame(width: ShellMetrics.collapsedRail)
            }
            Rectangle()
                .fill(palette.border)
                .frame(width: ShellMetrics.border)
                .ignoresSafeArea()
            ShellPane()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(palette.bg.ignoresSafeArea())
        .environment(shell)
        // A tapped notification opens its chat in the pane. A chat that no
        // longer exists gets an alert and the pane stays where it was.
        .onChange(of: model.chatOpenRequest, initial: true) { _, request in
            switch request {
            case .found(let workspace, let threadID):
                shell.open(workspace: workspace, threadID: threadID)
                model.clearChatOpenRequest()
            case .notFound:
                showMissingChat = true
                model.clearChatOpenRequest()
            case nil:
                break
            }
        }
        // The pane's workspace belongs to the machine being left.
        .onChange(of: model.activeDaemon?.id) { _, _ in
            shell.route = .attention
            shell.filter = ""
        }
        .alert("Chat not found", isPresented: $showMissingChat) {
            Button("OK", role: .cancel) {}
        } message: {
            Text("That chat is no longer available. It may have been deleted.")
        }
        .environment(\.palette, palette)
        .tint(palette.accent)
        .preferredColorScheme(appearance.colorScheme)
    }
}

/// The pane beside the sidebar: whatever the route names.
private struct ShellPane: View {
    @Environment(AppModel.self) private var model
    @Environment(ShellState.self) private var shell
    @Environment(\.palette) private var palette

    var body: some View {
        if shell.route == .settings {
            // Reachable with no machine at all: it is where one is added.
            DaemonsView()
        } else if model.activeDaemon == nil {
            EmptyStateView(
                title: "No machine yet",
                systemImage: AppIcon.machine.rawValue,
                detail: "Add the computer that runs Archductor to see its workspaces.",
                action: (label: "Open Settings", run: { shell.route = .settings }))
        } else if let error = model.connectionError {
            EmptyStateView(
                title: "Not connected",
                systemImage: "wifi.exclamationmark",
                detail: error,
                action: (
                    label: "Try again",
                    run: {
                        guard let machine = model.activeDaemon else { return }
                        Task { await model.activate(machine) }
                    }
                ))
        } else if let store = model.workspaces {
            routed(store)
        } else {
            VStack(spacing: ShellMetrics.gap) {
                ProgressView().tint(palette.textMuted)
                Text("Connecting…").font(Typeface.secondary).foregroundStyle(palette.textMuted)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    @ViewBuilder
    private func routed(_ store: WorkspacesStore) -> some View {
        switch shell.route {
        case .dashboard:
            DashboardPage(store: store)
        case .attention, .settings:
            AttentionView()
        case .history:
            HistoryPage(store: store)
        case .workspace(let id):
            if let workspace = store.workspaces.first(where: { $0.id == id }) {
                WorkspacePane(workspace: workspace)
                    // Keyed by id alone. A rename (the daemon names a fresh
                    // workspace after its first message) must not rebuild the
                    // pane under someone typing; the pane renames its stores.
                    .id(workspace.id)
            } else {
                missingWorkspace
            }
        case .chat(let workspaceID, let threadID):
            if let workspace = store.workspaces.first(where: { $0.id == workspaceID }) {
                WorkspacePane(workspace: workspace, opening: threadID)
                    .id("\(workspace.id)|\(threadID)")
            } else {
                missingWorkspace
            }
        case .archductor(let id):
            NavigationStack { ArchductorChatScreen(archductorID: id) }
                .id(id)
        }
    }

    private var missingWorkspace: some View {
        EmptyStateView(
            title: "This workspace is not here",
            systemImage: "square.dashed",
            detail: "It was deleted or moved to another machine.")
    }
}
