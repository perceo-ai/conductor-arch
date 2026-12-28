import Foundation

/// The daemon's Archductors — manager chats that belong to no workspace —
/// kept live off the event stream.
///
/// Fetched separately from the inventory because their hidden `@…` workspace
/// is never in it. Like `WorkspacesStore`, an event says only that something
/// changed, so the list is refetched rather than patched; a mutation's own
/// answer is folded in at once so the screen that made it does not wait for
/// the round trip.
@MainActor
@Observable
public final class ArchductorsStore {
    public private(set) var archductors: [Archductor] = []
    /// Why the last request failed; cleared by the next one that succeeds.
    public private(set) var lastError: String?
    /// False against a daemon that predates Archductors. The list is then
    /// empty and no error is shown: there is nothing wrong, only nothing there.
    public private(set) var isSupported = true
    /// True once a list has come back, so a screen can tell "none yet" from
    /// "not loaded".
    public private(set) var hasLoaded = false
    /// A create/rename/delete/targets/pause is in flight.
    public private(set) var isMutating = false
    /// How many lists this store has asked the daemon for.
    public private(set) var refreshCount = 0

    /// Bumped per refresh, so a slow list that lands after a newer one (or
    /// after a mutation's answer) does not roll the screen back.
    @ObservationIgnored private var generation = 0
    /// The load `loadCurrent()` has under way.
    @ObservationIgnored private var currentLoad: Task<Bool, Never>?

    private let session: DaemonSession

    public init(session: DaemonSession) {
        self.session = session
    }

    public func archductor(id: Int64) -> Archductor? {
        archductors.first { $0.id == id }
    }

    /// Whether a daemon error means it does not know the request at all.
    nonisolated static func isUnsupported(_ error: any Error) -> Bool {
        if case DaemonSessionError.daemon(let message) = error {
            return message.contains("unknown variant")
        }
        return false
    }

    /// Shows the list kept from last time until a current one arrives.
    public func prime() async {
        guard case .archductors(let kept)? = await session.cached(.archductors), !hasLoaded else { return }
        archductors = kept
        hasLoaded = true
    }

    public func refresh() async {
        _ = await load()
    }

    /// Loads the list, asking again if something newer overtakes the answer.
    /// False only when the daemon could not say, so a caller can tell "not one
    /// of these" from "not known". Callers at the same time share one request:
    /// each asking for itself would overtake the others without end.
    func loadCurrent() async -> Bool {
        if let currentLoad { return await currentLoad.value }
        let task = Task {
            defer { currentLoad = nil }
            while true {
                if let loaded = await load() { return loaded }
            }
        }
        currentLoad = task
        return await task.value
    }

    /// Whether the list loaded, or nil when something newer overtook it.
    private func load() async -> Bool? {
        refreshCount += 1
        generation += 1
        let mine = generation
        do {
            let response = try await session.request(ListArchductorsRequest(), keep: .archductors)
            guard mine == generation else { return nil }
            guard case .archductors(let list) = response else {
                ArchcarLog.store.error(
                    "archductor list got an unexpected response=\(String(describing: response), privacy: .private)")
                lastError = UserFacingMessage.unexpectedResponse
                return false
            }
            archductors = list
            isSupported = true
            hasLoaded = true
            lastError = nil
            return true
        } catch where Self.isUnsupported(error) {
            guard mine == generation else { return nil }
            archductors = []
            isSupported = false
            hasLoaded = true
            lastError = nil
            return true
        } catch {
            guard mine == generation else { return nil }
            lastError = UserFacingMessage.describing(error)
            return false
        }
    }

    /// Runs for the lifetime of the session: one load per connection, plus one
    /// per `archductors_changed`. A reconnect reloads, since whatever changed
    /// in between was missed.
    public func observe() async {
        while !Task.isCancelled {
            guard let subscription = await session.connectedEvents() else { return }
            await refresh()
            for await event in subscription.events {
                if case .archductorsChanged = event { await refresh() }
            }
        }
    }

    // --- Mutations ---------------------------------------------------------

    /// Creates an Archductor and returns it, or nil with `lastError` set.
    /// Blank instructions are not sent: the daemon would post them as an
    /// empty first message.
    public func create(
        name: String, provider: String?, targets: [ArchductorTargetSpec], message: String?
    ) async -> Archductor? {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            lastError = "Give the Archductor a name."
            return nil
        }
        let instructions = message?.trimmingCharacters(in: .whitespacesAndNewlines)
        return await mutate(
            CreateArchductorRequest(
                name: trimmed, provider: provider,
                targets: targets.isEmpty ? nil : targets,
                message: (instructions?.isEmpty ?? true) ? nil : instructions),
            failure: "Could not create \(trimmed).")
    }

    @discardableResult
    public func rename(_ id: Int64, to name: String) async -> Bool {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }
        if archductor(id: id)?.name == trimmed { return true }
        return await mutate(RenameArchductorRequest(id: id, name: trimmed), failure: "Could not rename it.") != nil
    }

    /// Closes the Archductor's chat and drops its watch list. What it watched
    /// is untouched.
    @discardableResult
    public func delete(_ id: Int64) async -> Bool {
        let deleted = await mutate(
            DeleteArchductorRequest(id: id), failure: "Could not delete it.", removing: true)
        return deleted != nil
    }

    @discardableResult
    public func setTargets(_ id: Int64, _ targets: [ArchductorTargetSpec]) async -> Bool {
        await mutate(
            SetArchductorTargetsRequest(id: id, targets: targets),
            failure: "Could not change what it watches.") != nil
    }

    @discardableResult
    public func setPaused(_ id: Int64, _ paused: Bool) async -> Bool {
        await mutate(
            SetArchductorWatchPausedRequest(id: id, paused: paused),
            failure: paused ? "Could not pause updates." : "Could not resume updates.") != nil
    }

    /// Answers a decision, comments on it or leaves it aside.
    @discardableResult
    public func reply(to decisionID: Int64, _ reply: DecisionReply) async -> Bool {
        await mutate(
            ReplyToDecisionRequest(decisionID: decisionID, reply: reply),
            failure: "Could not send your reply.") != nil
    }

    /// Sends one request whose answer is a single Archductor, and folds that
    /// answer into the list (or drops it, for a delete).
    private func mutate<Body: ArchcarRequestBody>(
        _ body: Body, failure: String, removing: Bool = false
    ) async -> Archductor? {
        isMutating = true
        defer { isMutating = false }
        do {
            let response = try await session.request(body)
            guard case .archductor(let archductor) = response else {
                ArchcarLog.store.error(
                    "archductor mutation got an unexpected response=\(String(describing: response), privacy: .private)")
                lastError = "\(failure) \(UserFacingMessage.unexpectedResponse)"
                return nil
            }
            // Whatever list was in flight predates this answer.
            generation += 1
            if removing {
                archductors.removeAll { $0.id == archductor.id }
            } else if let index = archductors.firstIndex(where: { $0.id == archductor.id }) {
                archductors[index] = archductor
            } else {
                archductors.append(archductor)
            }
            lastError = nil
            return archductor
        } catch where Self.isUnsupported(error) {
            isSupported = false
            lastError = "This daemon does not support Archductors. Update it to use them."
            return nil
        } catch {
            lastError = "\(failure) \(UserFacingMessage.describing(error))"
            return nil
        }
    }

    /// Clears a shown error, e.g. when the sheet that caused it is dismissed.
    public func clearError() {
        lastError = nil
    }
}
