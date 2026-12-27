import ArchcarKit
import SwiftUI

/// What the pane beside the sidebar is showing.
///
/// Workspaces and Archductors are held by id, so a rename (an agent renames a
/// workspace on its first message) keeps the pane where it is.
enum ShellRoute: Codable, Hashable {
    case dashboard
    case attention
    case history
    case settings
    case workspace(id: Int64)
    case archductor(id: Int64)
}

/// One chat of a workspace to bring to the front: where a tapped notification
/// or an Attention row lands.
struct ChatRequest: Equatable {
    let workspaceID: Int64
    let threadID: Int64
}

/// Where the shell was, as kept across launches.
struct ShellPlace: Codable {
    var route: ShellRoute
    /// Nil to leave it as it is.
    var sidebarShown: Bool?
    var foldedRepositories: Set<Int64>
    var archductorsFolded: Bool
    var historyFilter: String
    var settingsSection: String
    var scroll: [String: CGPoint]
}

/// The shell's own state: where the pane is, and how the sidebar is drawn.
@MainActor
@Observable
final class ShellState {
    var route: ShellRoute = .attention
    var sidebarShown = true
    var layout: MobileShellLayout = .split
    /// The sidebar's Filter box.
    var filter = ""
    /// Repositories whose workspaces are folded away, by repository id.
    var foldedRepositories: Set<Int64> = []
    var archductorsFolded = false
    var historyFilter = HistoryFilter.all
    var settingsSection = SettingsSection.machines
    /// How far the sidebar and the pages were scrolled.
    let scroll = ScrollMemory()
    /// A chat the pane has yet to bring to the front.
    private(set) var requestedChat: ChatRequest?
    /// The chat's composer has the keyboard. On a phone on its side the
    /// keyboard takes half the height, so the pane drops its bars meanwhile.
    var typing = false

    func update(width: CGFloat) {
        let next = MobileShellLayout.forWidth(Double(width))
        guard next != layout else { return }
        layout = next
        switch next {
        case .split:
            sidebarShown = true
        case .stacked:
            sidebarShown = route == .attention
        }
    }

    func show(_ route: ShellRoute) {
        self.route = route
        if layout == .stacked {
            withAnimation(Motion.page) { sidebarShown = false }
        }
    }

    /// Starts over for another machine, which may be the first one, as the
    /// app opens. At once: a page on its way out would show for a moment.
    func startOver(at place: ShellPlace?) {
        route = .attention
        if layout.reopensSidebarOnDaemonSwitch { sidebarShown = true }
        filter = ""
        restore(place)
    }

    func open(workspace: WorkspaceSummary, threadID: Int64? = nil) {
        requestedChat = threadID.map { ChatRequest(workspaceID: workspace.id, threadID: $0) }
        show(.workspace(id: workspace.id))
    }

    /// Hands the pane the chat it was asked to open, once.
    func takeRequestedChat(workspaceID: Int64) -> Int64? {
        guard let requestedChat, requestedChat.workspaceID == workspaceID else { return nil }
        self.requestedChat = nil
        return requestedChat.threadID
    }

    // --- Across launches ---------------------------------------------------

    var place: ShellPlace {
        ShellPlace(
            route: route, sidebarShown: sidebarShown, foldedRepositories: foldedRepositories,
            archductorsFolded: archductorsFolded, historyFilter: historyFilter.rawValue,
            settingsSection: settingsSection.rawValue, scroll: scroll.kept)
    }

    /// Goes back to where this machine was left; nil when it is new.
    func restore(_ place: ShellPlace?) {
        guard let place else { return }
        route = place.route
        if layout == .stacked, let shown = place.sidebarShown { sidebarShown = shown }
        foldedRepositories = place.foldedRepositories
        archductorsFolded = place.archductorsFolded
        historyFilter = HistoryFilter(rawValue: place.historyFilter) ?? .all
        settingsSection = SettingsSection(rawValue: place.settingsSection) ?? .machines
        scroll.kept = place.scroll
    }

    /// Whether the row for this workspace is the one on show.
    func shows(workspaceID: Int64) -> Bool {
        switch route {
        case .workspace(let id): id == workspaceID
        case .dashboard, .attention, .history, .settings, .archductor: false
        }
    }

    func toggleSidebar() {
        // Beside the pane it resizes the pane; over it, it slides or fades.
        withAnimation(layout == .split ? Motion.travel : Motion.page) { sidebarShown.toggle() }
    }

    func toggleFold(repositoryID: Int64) {
        withAnimation(Motion.travel) {
            if foldedRepositories.contains(repositoryID) {
                foldedRepositories.remove(repositoryID)
            } else {
                foldedRepositories.insert(repositoryID)
            }
        }
    }
}
