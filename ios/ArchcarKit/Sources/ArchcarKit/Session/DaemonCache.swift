import CryptoKit
import Foundation

/// What the phone keeps of a daemon's answers, so a screen can show what was
/// there last time while the current answer is on its way.
///
/// Keyed by the daemon's own ids, never by a name: a workspace can be renamed,
/// and another can later take the name it had.
///
/// Left out on purpose: tokens, terminal screens, and settings files, which
/// can hold secrets.
public enum CacheKey: Hashable, Sendable {
    case inventory
    case archductors
    case attention
    case chatThreads(workspace: Int64)
    /// A chat's newest rows, and the older ones asked for after them.
    case projection(thread: Int64)
    case earlierProjection(thread: Int64)
    case changes(workspace: Int64, scope: String)
    case diff(workspace: Int64, scope: String, path: String)
    case checks(workspace: Int64)
    case runs(workspace: Int64)
    case todos(workspace: Int64)
    case files(workspace: Int64)
    case file(workspace: Int64, path: String)
    case summaries(workspace: Int64)
    case tasks(workspace: Int64)
    /// Where the person was: the page, tabs, scroll positions and drafts.
    case places
    /// Which daemon all of this came from.
    case origin

    /// Hashed, so a file's name on disk says nothing about its contents.
    var fileName: String { Self.digest(String(describing: self)) }

    static func digest(_ text: String) -> String {
        SHA256.hash(data: Data(text.utf8)).map { String(format: "%02x", $0) }.joined()
    }
}

/// One daemon's cache: a directory of its own, bounded, and encrypted by iOS
/// while the phone is locked.
///
/// Reads are immediate. A write waits a moment, so an agent streaming its
/// reply rewrites its transcript every few seconds rather than on every token.
public final class DaemonCache: @unchecked Sendable {
    public struct Limits: Sendable {
        /// An answer larger than this is not kept.
        public var entryBytes = 4 << 20
        /// All of one daemon's files together.
        public var totalBytes = 24 << 20
        public var writeDelay: TimeInterval = 2

        public init() {}
        init(entryBytes: Int, totalBytes: Int) {
            self.entryBytes = entryBytes
            self.totalBytes = totalBytes
        }
    }

    static let writingOptions: Data.WritingOptions = [.atomic, .completeFileProtection]

    private let directory: URL
    private let limits: Limits
    private let queue = DispatchQueue(label: "ai.perceo.archductor.daemon-cache", qos: .utility)
    /// Guards everything below it.
    private let lock = NSLock()
    private var pending: [CacheKey: Data] = [:]
    private var writeScheduled = false
    private var destroyed = false

    init(directory: URL, limits: Limits) {
        self.directory = directory
        self.limits = limits
    }

    public func data(for key: CacheKey) -> Data? {
        let (waiting, gone) = lock.withLock { (pending[key], destroyed) }
        guard !gone else { return nil }
        if let waiting { return waiting.count <= limits.entryBytes ? waiting : nil }
        return try? Data(contentsOf: url(for: key))
    }

    public func store(_ data: Data, for key: CacheKey) {
        let schedule = lock.withLock {
            guard !destroyed else { return false }
            pending[key] = data
            defer { writeScheduled = true }
            return !writeScheduled
        }
        guard schedule else { return }
        queue.asyncAfter(deadline: .now() + limits.writeDelay) { [self] in write() }
    }

    /// Writes what is waiting now, for when the app is about to be suspended.
    public func flush() { queue.sync { write() } }

    /// Deletes everything and takes nothing more: the connection is gone, and
    /// a reply still on its way must not bring its data back.
    public func destroy() {
        lock.withLock {
            destroyed = true
            pending.removeAll()
        }
        queue.sync { try? FileManager.default.removeItem(at: directory) }
    }

    /// Whether what is here came from the daemon that has just answered. If
    /// another one answers at the same address now, everything kept is about
    /// workspaces it does not have, and is deleted.
    public func belongs(to selfID: String?) -> Bool {
        guard let selfID else { return true }
        let origin = Data(selfID.utf8)
        let known = data(for: .origin)
        if known == origin { return true }
        if known != nil {
            lock.withLock { pending.removeAll() }
            queue.sync { try? FileManager.default.removeItem(at: directory) }
        }
        store(origin, for: .origin)
        return known == nil
    }

    private func url(for key: CacheKey) -> URL { directory.appending(path: key.fileName) }

    /// On `queue` only.
    private func write() {
        let batch = lock.withLock {
            writeScheduled = false
            return destroyed ? [:] : pending
        }
        guard !batch.isEmpty else { return }
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        for (key, data) in batch {
            if data.count > limits.entryBytes {
                try? FileManager.default.removeItem(at: url(for: key))
            } else {
                do {
                    try data.write(to: url(for: key), options: Self.writingOptions)
                } catch {
                    ArchcarLog.store.error("cache write failed error=\(String(describing: error), privacy: .public)")
                }
            }
        }
        trim()
        lock.withLock {
            // Only what was written: a newer answer may have arrived since.
            for (key, data) in batch where pending[key] == data { pending[key] = nil }
        }
    }

    private func trim() {
        let keys: Set<URLResourceKey> = [.fileSizeKey, .contentModificationDateKey]
        let files = (try? FileManager.default.contentsOfDirectory(
            at: directory, includingPropertiesForKeys: Array(keys))) ?? []
        // Dropped only when nothing else is left to drop: the rest can be
        // asked for again.
        let lasting = Set([CacheKey.places, .origin].map(\.fileName))
        var entries = files.map { file in
            let values = try? file.resourceValues(forKeys: keys)
            return (file: file, size: values?.fileSize ?? 0,
                    date: values?.contentModificationDate ?? .distantPast,
                    lasting: lasting.contains(file.lastPathComponent))
        }
        var total = entries.reduce(0) { $0 + $1.size }
        guard total > limits.totalBytes else { return }
        entries.sort { ($0.lasting ? 1 : 0, $0.date) < ($1.lasting ? 1 : 0, $1.date) }
        for entry in entries where total > limits.totalBytes {
            try? FileManager.default.removeItem(at: entry.file)
            total -= entry.size
        }
    }
}

/// Every paired daemon's cache, a directory each.
public struct DaemonCaches: Sendable {
    private let root: URL
    private let limits: DaemonCache.Limits

    /// In Application Support rather than Caches: iOS empties Caches when it
    /// wants the space, and a half-written message is in here.
    public init(root: URL? = nil, limits: DaemonCache.Limits = .init()) {
        self.root = root ?? URL.applicationSupportDirectory.appending(path: "daemons")
        self.limits = limits
    }

    public func open(_ daemonID: String) -> DaemonCache {
        var root = root
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? root.setResourceValues(values)
        return DaemonCache(directory: root.appending(path: CacheKey.digest(daemonID)), limits: limits)
    }

    /// Deletes what belongs to daemons no longer paired.
    public func removeAll(except daemonIDs: [String]) {
        let kept = Set(daemonIDs.map(CacheKey.digest))
        for directory in (try? FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: nil)) ?? []
        where !kept.contains(directory.lastPathComponent) {
            try? FileManager.default.removeItem(at: directory)
        }
    }
}
