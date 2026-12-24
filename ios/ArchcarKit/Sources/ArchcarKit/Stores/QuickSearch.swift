import Foundation

/// The Search list: pages, workspaces and Archductors in one flat list, each
/// with a short hint of what it is, as the desktop's palette has it.
/// Matching is local; nothing is asked of the daemon.
public enum QuickSearch {
    public enum Target: Hashable, Sendable {
        case page(Page)
        case workspace(id: Int64)
        case archductor(id: Int64)
    }

    public enum Page: String, Sendable, CaseIterable {
        case dashboard = "Dashboard"
        case attention = "Attention"
        case history = "History"
        case settings = "Settings"
    }

    public struct Entry: Identifiable, Hashable, Sendable {
        public let target: Target
        public let title: String
        /// What kind of thing it is: "Go" for a page, the repository for a
        /// workspace, "Archductor".
        public let hint: String
        public var id: Target { target }
    }

    public static let placeholder = "Search pages and workspaces"
    public static let empty = "No matches"

    /// Pages, then workspaces, then Archductors: the desktop's order. An
    /// empty query lists everything. Archived workspaces are History's.
    public static func entries(
        matching query: String, workspaces: [WorkspaceSummary], archductors: [Archductor]
    ) -> [Entry] {
        let pages = Page.allCases
            .filter { SidebarFilter.matches(query, in: [$0.rawValue]) }
            .map { Entry(target: .page($0), title: $0.rawValue, hint: "Go") }
        let found = workspaces
            .filter { $0.status != "archived" && $0.status != "deleting" }
            .filter {
                SidebarFilter.matches(query, workspace: $0)
                    || SidebarFilter.matches(query, in: [$0.repositoryName])
            }
            .map {
                Entry(
                    target: .workspace(id: $0.id), title: DisplayName.workspace($0.name),
                    hint: $0.repositoryName)
            }
        let managers = archductors
            .filter { SidebarFilter.matches(query, in: [$0.name]) }
            .map { Entry(target: .archductor(id: $0.id), title: $0.name, hint: "Archductor") }
        return pages + found + managers
    }
}
