import ArchcarKit
import SwiftUI

/// What the pane beside the sidebar is showing.
///
/// Workspaces and Archductors are held by id, so a rename (an agent renames a
/// workspace on its first message) keeps the pane where it is.
enum ShellRoute: Hashable {
    case dashboard
    case attention
    case history
    case settings
    case workspace(id: Int64)
    /// One chat of a workspace: where a tapped notification or an Attention
    /// row lands.
    case chat(workspaceID: Int64, threadID: Int64)
    case archductor(id: Int64)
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
            sidebarShown = false
        }
    }

    func open(workspace: WorkspaceSummary, threadID: Int64? = nil) {
        if let threadID {
            show(.chat(workspaceID: workspace.id, threadID: threadID))
        } else {
            show(.workspace(id: workspace.id))
        }
    }

    /// Whether the row for this workspace is the one on show.
    func shows(workspaceID: Int64) -> Bool {
        switch route {
        case .workspace(let id): id == workspaceID
        case .chat(let id, _): id == workspaceID
        case .dashboard, .attention, .history, .settings, .archductor: false
        }
    }

    func toggleFold(repositoryID: Int64) {
        if foldedRepositories.contains(repositoryID) {
            foldedRepositories.remove(repositoryID)
        } else {
            foldedRepositories.insert(repositoryID)
        }
    }
}
