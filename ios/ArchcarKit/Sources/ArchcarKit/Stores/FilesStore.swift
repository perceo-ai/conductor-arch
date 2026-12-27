import Foundation

/// The workspace's files, browsed and edited from the phone.
@MainActor
@Observable
public final class FilesStore {
    public private(set) var paths: [String] = []
    /// Whether the list has been read, now or in an earlier launch.
    public private(set) var isLoaded = false
    public private(set) var isLoading = false
    /// The files looked at last, as they were read.
    private var contents = Recents<String, String>(limit: 10)
    /// The workspace's id, under which its answers are kept for next time.
    private let workspaceID: Int64?
    public private(set) var lastError: String?

    private let session: DaemonSession
    /// The workspace's name, which is how the daemon is asked about it.
    /// Follows a rename; see `rename(to:)`.
    public private(set) var workspace: String

    /// The daemon renamed the workspace, say after its first message. The
    /// store carries on under the new name, so nothing on screen is lost.
    public func rename(to name: String) { workspace = name }

    public init(session: DaemonSession, workspace: String, workspaceID: Int64? = nil) {
        self.session = session
        self.workspace = workspace
        self.workspaceID = workspaceID
    }

    /// Shows the list kept from last time until a current one arrives.
    public func prime() async {
        guard !isLoaded, let workspaceID,
              case .workspaceFiles(_, let files)? = await session.cached(.files(workspace: workspaceID)),
              !isLoaded else { return }
        paths = files.sorted()
        isLoaded = true
    }

    /// A file as last read, if it has been.
    public func content(of path: String) -> String? { contents[path] }

    /// Paths under a directory prefix, split into subdirectories and files.
    ///
    /// The daemon returns one flat list, so the tree is derived here rather
    /// than asking per level — a phone on a slow link should pay for one round
    /// trip, not one per tap.
    public func entries(under prefix: String) -> (directories: [String], files: [String]) {
        let scoped = prefix.isEmpty ? paths : paths.filter { $0.hasPrefix(prefix + "/") }
        var directories = Set<String>()
        var files: [String] = []
        for path in scoped {
            let remainder = prefix.isEmpty ? path : String(path.dropFirst(prefix.count + 1))
            if let slash = remainder.firstIndex(of: "/") {
                directories.insert(String(remainder[..<slash]))
            } else {
                files.append(remainder)
            }
        }
        return (directories.sorted(), files.sorted())
    }

    public func refresh() async {
        isLoading = true
        defer { isLoading = false }
        do {
            let response = try await session.request(
                ListWorkspaceFilesRequest(workspace: workspace),
                keep: workspaceID.map { .files(workspace: $0) })
            guard case .workspaceFiles(_, let files) = response else { return }
            let sorted = files.sorted()
            if paths != sorted { paths = sorted }
            isLoaded = true
            lastError = nil
        } catch {
            lastError = UserFacingMessage.describing(error)
        }
    }

    /// Reads a file again, showing it as kept from an earlier launch meanwhile
    /// if this one has not read it yet.
    @discardableResult
    public func read(_ path: String) async -> String? {
        contents.use(path)
        let keep = workspaceID.map { CacheKey.file(workspace: $0, path: path) }
        if contents[path] == nil, let keep,
           case .workspaceFileContent(_, _, let content)? = await session.cached(keep) {
            contents.set(content, for: path)
        }
        do {
            let response = try await session.request(
                ReadWorkspaceFileRequest(workspace: workspace, path: path), keep: keep)
            guard case .workspaceFileContent(_, _, let content) = response else { return nil }
            if contents[path] != content { contents.set(content, for: path) }
            lastError = nil
            return content
        } catch {
            lastError = UserFacingMessage.describing(error)
            return nil
        }
    }

    @discardableResult
    public func write(_ path: String, content: String) async -> Bool {
        do {
            let response = try await session.request(
                WriteWorkspaceFileRequest(workspace: workspace, path: path, content: content))
            guard case .workspaceFileWritten = response else { return false }
            contents.set(content, for: path)
            lastError = nil
            return true
        } catch {
            lastError = UserFacingMessage.describing(error)
            return false
        }
    }
}
