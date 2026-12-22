import Foundation

/// What an Archductor watches, as the target picker edits it. A port of
/// `desktop/src/lib/archductorTargets.ts`; the picker renders from these
/// answers and the tests pin them down to the desktop's.
///
/// The rule the picker shows: a workspace target covers all of its chats,
/// including ones started later, so picking a workspace makes its chats
/// "implied" (covered, and not unpickable one by one). A workspace with only
/// some chats picked is "partial".
public struct ArchductorTargetSelection: Equatable, Sendable {
    public struct PickedChat: Equatable, Sendable, Hashable {
        public let threadID: Int64
        public let workspace: String
        public let title: String?

        public init(threadID: Int64, workspace: String, title: String? = nil) {
            self.threadID = threadID
            self.workspace = workspace
            self.title = title
        }
    }

    public enum WorkspaceBox: Equatable, Sendable { case on, part, off }
    public enum ChatBox: Equatable, Sendable { case on, implied, off }

    /// Whole-workspace targets, in the order they were picked.
    public private(set) var workspaces: [String]
    /// Single-chat targets. Never one whose workspace is also picked.
    public private(set) var chats: [PickedChat]

    public static let empty = ArchductorTargetSelection(workspaces: [], chats: [])

    public init(workspaces: [String], chats: [PickedChat]) {
        self.workspaces = workspaces
        self.chats = chats
    }

    /// The selection an Archductor's current targets describe. Unknown kinds,
    /// and chats the daemon could not place in a workspace, are skipped.
    public init(targets: [ArchductorTarget]) {
        var workspaces: [String] = []
        var chats: [PickedChat] = []
        for target in targets {
            switch target {
            case .workspace(let name):
                if !name.isEmpty, !workspaces.contains(name) { workspaces.append(name) }
            case .chat(let workspace, let threadID, let title):
                guard let workspace, !workspace.isEmpty else { continue }
                if chats.contains(where: { $0.threadID == threadID }) { continue }
                chats.append(PickedChat(threadID: threadID, workspace: workspace, title: title))
            case .unknown:
                continue
            }
        }
        // A chat inside a picked workspace is already covered.
        self.init(workspaces: workspaces, chats: chats.filter { !workspaces.contains($0.workspace) })
    }

    public var isEmpty: Bool { workspaces.isEmpty && chats.isEmpty }

    public func isWorkspacePicked(_ workspace: String) -> Bool {
        workspaces.contains(workspace)
    }

    /// Pick or unpick a whole workspace. Picking it drops that workspace's
    /// single chats — the workspace now covers them.
    public func togglingWorkspace(_ workspace: String) -> ArchductorTargetSelection {
        if isWorkspacePicked(workspace) {
            return ArchductorTargetSelection(
                workspaces: workspaces.filter { $0 != workspace }, chats: chats)
        }
        return ArchductorTargetSelection(
            workspaces: workspaces + [workspace],
            chats: chats.filter { $0.workspace != workspace })
    }

    /// Pick or unpick one chat. A chat inside a picked workspace is implied
    /// and does not toggle on its own: unpick the workspace first.
    public func togglingChat(_ chat: PickedChat) -> ArchductorTargetSelection {
        if isWorkspacePicked(chat.workspace) { return self }
        if chats.contains(where: { $0.threadID == chat.threadID }) {
            return ArchductorTargetSelection(
                workspaces: workspaces, chats: chats.filter { $0.threadID != chat.threadID })
        }
        return ArchductorTargetSelection(workspaces: workspaces, chats: chats + [chat])
    }

    public func workspaceBox(_ workspace: String) -> WorkspaceBox {
        if isWorkspacePicked(workspace) { return .on }
        return chats.contains { $0.workspace == workspace } ? .part : .off
    }

    public func chatBox(workspace: String, threadID: Int64) -> ChatBox {
        if isWorkspacePicked(workspace) { return .implied }
        return chats.contains { $0.threadID == threadID } ? .on : .off
    }

    /// The hint on a workspace row: "all chats · 3", or "1 of 3 chats" when
    /// partial.
    public func workspaceHint(_ workspace: String, chatCount: Int) -> String {
        if workspaceBox(workspace) == .part {
            let picked = chats.filter { $0.workspace == workspace }.count
            return "\(picked) of \(chatCount) \(chatCount == 1 ? "chat" : "chats")"
        }
        return "all chats · \(chatCount)"
    }

    /// Footer summary: "2 workspaces · 1 chat", or "Nothing selected".
    public var summary: String {
        if isEmpty { return "Nothing selected" }
        return "\(Self.plural(workspaces.count, "workspace", "workspaces")) · "
            + Self.plural(chats.count, "chat", "chats")
    }

    /// What `create_archductor` / `set_archductor_targets` take.
    public var specs: [ArchductorTargetSpec] {
        workspaces.map { ArchductorTargetSpec.workspace($0) }
            + chats.map { ArchductorTargetSpec.chat(threadID: $0.threadID) }
    }

    /// The same selection as display targets, for chips before anything is
    /// saved.
    public var displayTargets: [ArchductorTarget] {
        workspaces.map { ArchductorTarget.workspace(name: $0) }
            + chats.map { .chat(workspace: $0.workspace, threadID: $0.threadID, title: $0.title) }
    }

    private static func plural(_ count: Int, _ one: String, _ many: String) -> String {
        "\(count) \(count == 1 ? one : many)"
    }
}

extension ArchductorTarget {
    /// Short label for one target: a chat's title (or "#id"), a workspace's
    /// name. Mirrors the desktop's `targetLabel`.
    public var label: String {
        switch self {
        case .workspace(let name):
            return name
        case .chat(_, let threadID, let title):
            if let title, !title.isEmpty { return title }
            return "#\(threadID)"
        case .unknown(let kind):
            return kind
        }
    }
}

/// The target picker's rows: every open workspace, grouped by repository, with
/// its open chats beneath it. Mirrors the desktop's `pickerGroups` and
/// `filterPickerGroups`.
public enum ArchductorPicker {
    public struct Chat: Equatable, Sendable, Identifiable {
        public let threadID: Int64
        public let title: String
        public var id: Int64 { threadID }

        public init(threadID: Int64, title: String) {
            self.threadID = threadID
            self.title = title
        }
    }

    public struct Workspace: Equatable, Sendable, Identifiable {
        public let name: String
        public let chats: [Chat]
        public var id: String { name }

        public init(name: String, chats: [Chat]) {
            self.name = name
            self.chats = chats
        }
    }

    public struct Group: Equatable, Sendable, Identifiable {
        public let repository: String
        public let workspaces: [Workspace]
        public var id: String { repository }

        public init(repository: String, workspaces: [Workspace]) {
            self.repository = repository
            self.workspaces = workspaces
        }
    }

    /// Builds the picker from the inventory.
    ///
    /// Repositories come in `repositories` order; a workspace whose repository
    /// is not in that list still gets a group, after the known ones. Archived
    /// workspaces, hidden `@…` workspaces, archived chats and shell chats are
    /// left out: none of them is something to watch.
    public static func groups(
        repositories: [String], workspaces: [WorkspaceSummary],
        chatThreads: [String: [ChatThread]]
    ) -> [Group] {
        var order = repositories
        var known = Set(repositories)
        for workspace in workspaces where !known.contains(workspace.repositoryName) {
            known.insert(workspace.repositoryName)
            order.append(workspace.repositoryName)
        }
        return order.compactMap { repository in
            let rows = workspaces
                .filter {
                    $0.repositoryName == repository && $0.status != "archived"
                        && !Archductor.isHiddenWorkspace($0.name)
                }
                .map { workspace in
                    Workspace(
                        name: workspace.name,
                        chats: (chatThreads[workspace.name] ?? [])
                            .filter { !$0.isArchived && $0.provider != "shell" }
                            .map { Chat(threadID: $0.id, title: $0.title.isEmpty ? "Chat #\($0.id)" : $0.title) })
                }
            return rows.isEmpty ? nil : Group(repository: repository, workspaces: rows)
        }
    }

    /// Narrows the picker to a query. A workspace that matches (or sits in a
    /// matching repository) keeps all its chats; otherwise it stays only for
    /// the chats that match. Case-insensitive substring match.
    public static func filter(_ groups: [Group], query: String) -> [Group] {
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !needle.isEmpty else { return groups }
        return groups.compactMap { group in
            let repoMatches = group.repository.lowercased().contains(needle)
            let workspaces = group.workspaces.compactMap { workspace -> Workspace? in
                if repoMatches || workspace.name.lowercased().contains(needle) { return workspace }
                let chats = workspace.chats.filter { $0.title.lowercased().contains(needle) }
                return chats.isEmpty ? nil : Workspace(name: workspace.name, chats: chats)
            }
            return workspaces.isEmpty ? nil : Group(repository: group.repository, workspaces: workspaces)
        }
    }
}

extension WorkspacesStore {
    /// The Archductor target picker's rows, from this inventory.
    public var archductorPickerGroups: [ArchductorPicker.Group] {
        ArchductorPicker.groups(
            repositories: repositories.map(\.name).sorted(),
            workspaces: workspaces, chatThreads: chatThreads)
    }
}
