import ArchcarKit
import SwiftUI

/// The whole app: the sidebar on the left and one pane beside it, the way
/// the desktop is laid out.
struct RootShellView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.colorScheme) private var systemScheme
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    @AppStorage(AppearancePreference.storageKey) private var appearance = AppearancePreference.dark

    @State private var showMissingChat = false

    private var shell: ShellState { model.shell }
    private var scheme: ColorScheme { appearance.colorScheme ?? systemScheme }
    private var palette: Palette { scheme == .light ? Theme.light : Theme.dark }

    var body: some View {
        GeometryReader { geometry in
            content
                .onAppear { shell.update(width: geometry.size.width) }
                .onChange(of: geometry.size.width) { _, width in shell.update(width: width) }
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
            case .archductor(let id, _):
                shell.show(.archductor(id: id))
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
            shell.startOver(at: model.shellPlace)
        }
        // Written down as it changes too: a crash gives no notice.
        .onChange(of: shell.route) { _, _ in model.keepPlaces() }
        .alert("Chat not found", isPresented: $showMissingChat) {
            Button("OK", role: .cancel) {}
        } message: {
            Text("That chat is no longer available. It may have been deleted.")
        }
        .environment(\.palette, palette)
        .environment(\.settling, model.isSettling)
        .tint(palette.accent)
        .preferredColorScheme(appearance.colorScheme)
    }

    /// The sidebar and the pane, side by side or one over the other.
    ///
    /// One structure for both, with the pane always there: it holds an open
    /// diff or a place in a chat, and taking it down to show the sidebar, or
    /// to turn the phone, would lose them.
    private var content: some View {
        let split = shell.layout == .split
        let sidebarWidth = ShellMetrics.sidebarWidth(compact: verticalSizeClass == .compact)
        let leading = split ? (shell.sidebarShown ? sidebarWidth : ShellMetrics.collapsedRail) : 0
        return ZStack(alignment: .topLeading) {
            // Above the pane, not inset over it: a page with its own
            // navigation stack does not count the inset, and drew its
            // heading under the toggle.
            VStack(alignment: .leading, spacing: 0) {
                if !split {
                    SidebarToggle()
                        .padding(.horizontal, ShellMetrics.gap)
                        .padding(.vertical, ShellMetrics.tight)
                }
                ShellPane()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .padding(.leading, split ? leading + ShellMetrics.border : 0)
            // Still drawn while the sidebar slides over it, which covers it.
            .inReach(split || !shell.sidebarShown)

            if split {
                Rectangle()
                    .fill(palette.border)
                    .frame(width: ShellMetrics.border)
                    .padding(.leading, leading)
                    // Not past the sides: beside the notch that would move it.
                    .ignoresSafeArea(edges: .vertical)
            }
            if shell.sidebarShown {
                SidebarView()
                    .frame(maxWidth: split ? sidebarWidth : .infinity, maxHeight: .infinity)
                    // What it slides over does not show through it.
                    .background(palette.bg)
                    .slides(from: .leading)
                    // On its way out, too.
                    .zIndex(1)
            } else if split {
                SidebarToggle()
                    .padding(.vertical, ShellMetrics.gap)
                    .frame(width: ShellMetrics.collapsedRail)
            }
        }
        // The pane stays when it is hidden, so a field in it would keep the
        // keyboard.
        .onChange(of: shell.sidebarShown) { _, _ in if !split { Keyboard.dismiss() } }
    }
}

extension View {
    /// Keeps a view alive but out of sight, out of reach and unspoken.
    func shown(_ shown: Bool) -> some View {
        opacity(shown ? 1 : 0).inReach(shown)
    }

    /// Whether it can be touched and is spoken, whatever is drawn over it.
    func inReach(_ inReach: Bool) -> some View {
        allowsHitTesting(inReach).accessibilityHidden(!inReach)
    }
}

/// The pane beside the sidebar: whatever the route names.
private struct ShellPane: View {
    @Environment(AppModel.self) private var model
    @Environment(ShellState.self) private var shell
    @Environment(\.palette) private var palette

    var body: some View {
        ZStack { page }.fadesIn(on: shell.route)
    }

    @ViewBuilder
    private var page: some View {
        if shell.route == .settings {
            // Reachable with no machine at all: it is where one is added.
            DaemonsView()
        } else if !model.isLoaded {
            Color.clear
        } else if model.activeDaemon == nil {
            EmptyStateView(
                title: "No machine yet",
                systemImage: AppIcon.machine.rawValue,
                detail: "Add the computer that runs Archductor to see its workspaces.",
                action: (label: "Open Settings", run: { shell.show(.settings) }))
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
        } else if let store = model.workspaces, let session = model.session, let machine = model.activeDaemon {
            routed(store, session: session, machine: machine)
        } else {
            VStack(spacing: ShellMetrics.gap) {
                ProgressView().tint(palette.textMuted)
                Text("Connecting…").font(Typeface.secondary).foregroundStyle(palette.textMuted)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    @ViewBuilder
    private func routed(_ store: WorkspacesStore, session: DaemonSession, machine: SavedDaemon) -> some View {
        switch shell.route {
        case .dashboard:
            DashboardPage(store: store)
        case .attention, .settings:
            AttentionView()
        case .history:
            HistoryPage(store: store)
        case .workspace(let id):
            if let workspace = store.workspaces.first(where: { $0.id == id }) {
                let pane = model.paneStates.state(daemon: machine.id, workspace: id)
                WorkspacePane(
                    workspace: workspace, pane: pane, stores: pane.stores(session: session, workspace: workspace))
                    // Keyed by id alone. A rename (the daemon names a fresh
                    // workspace after its first message) must not rebuild the
                    // pane under someone typing; the pane renames its stores.
                    .id(workspace.id)
            } else {
                missingWorkspace
            }
        case .archductor(let id):
            NavigationStack { ArchductorChatScreen(
                    archductorID: id, session: session,
                    pane: model.paneStates.state(daemon: machine.id, archductor: id))
            }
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
