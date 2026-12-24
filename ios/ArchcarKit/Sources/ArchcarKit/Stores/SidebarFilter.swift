import Foundation

/// The sidebar's Filter box: one query over Archductors and workspaces.
public enum SidebarFilter {
    /// Whether `query` is found in any of `fields`, ignoring case and the
    /// space around it. An empty query matches everything.
    public static func matches(_ query: String, in fields: [String]) -> Bool {
        let needle = query.trimmingCharacters(in: .whitespaces)
        guard !needle.isEmpty else { return true }
        return fields.contains { $0.localizedCaseInsensitiveContains(needle) }
    }

    /// A workspace is found by the name it is shown under, its stored name or
    /// its branch.
    public static func matches(_ query: String, workspace: WorkspaceSummary) -> Bool {
        matches(query, in: [DisplayName.workspace(workspace.name), workspace.name, workspace.branch])
    }

    /// The groups with only matching workspaces, dropping a repository left
    /// with none, unless the repository's own name is what matched.
    public static func apply(
        _ query: String, to groups: [WorkspacesStore.RepositoryGroup]
    ) -> [WorkspacesStore.RepositoryGroup] {
        let needle = query.trimmingCharacters(in: .whitespaces)
        guard !needle.isEmpty else { return groups }
        return groups.compactMap { group in
            if matches(needle, in: [group.repository.name]) { return group }
            let found = group.workspaces.filter { matches(needle, workspace: $0) }
            return found.isEmpty
                ? nil : WorkspacesStore.RepositoryGroup(repository: group.repository, workspaces: found)
        }
    }
}
