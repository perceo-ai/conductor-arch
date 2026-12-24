import ArchcarKit
import Foundation
import Network

/// Which daemon the app is talking to, and the stores hanging off it.
///
/// One active daemon at a time, matching the desktop: the active client owns
/// the workspaces and sessions you see, and switching replaces them wholesale.
@MainActor
@Observable
final class AppModel {
    let directory: DaemonDirectory
    private(set) var saved: [SavedDaemon] = []
    private(set) var activeDaemon: SavedDaemon?
    private(set) var session: DaemonSession?
    private(set) var workspaces: WorkspacesStore?
    /// Manager chats that belong to no workspace. One per session, shared by
    /// the Chats tab and every open Archductor screen.
    private(set) var archductors: ArchductorsStore?
    private(set) var connectionError: String?
    private(set) var isConnecting = false
    /// Holds a tapped notification until the active daemon's list can answer
    /// it, then publishes the chat to open.
    let notificationTaps = NotificationTapRouter()
    /// What each workspace's pane keeps across being rebuilt: drafts, and a
    /// transfer under way.
    let paneStates = WorkspacePaneStates()
    /// A chat a tapped notification asked to open, once it is resolved. The
    /// views act on it and then call `clearChatOpenRequest()`.
    var chatOpenRequest: ChatThreadLookup.Resolution? { notificationTaps.request }

    private var observation: Task<Void, Never>?
    private var archductorObservation: Task<Void, Never>?
    private var notificationObservation: Task<Void, Never>?
    private let localNotifications = LocalNotificationService()
    /// Watches for the network path changing — Wi-Fi to cellular, a VPN coming
    /// up — which is the moment a dropped session is most likely to come back.
    @ObservationIgnored private let pathMonitor = NWPathMonitor()
    @ObservationIgnored private var isMonitoringPath = false
    @ObservationIgnored private var pathObservation: Task<Void, Never>?

    init(directory: DaemonDirectory = DaemonDirectory()) {
        self.directory = directory
        localNotifications.hasLiveDaemonSession = { [weak self] in self?.session != nil }
        localNotifications.onNotificationTapped = { [weak self] tap in
            self?.handleNotificationTap(tap)
        }
        notificationTaps.inventory = { [weak self] in self?.workspaces }
        notificationTaps.activeDaemonID = { [weak self] in self?.activeDaemon?.id }
        notificationTaps.activeDaemonSelfID = { [weak self] in await self?.session?.remoteDaemonSelfID }
    }

    func load() async {
        // UI tests need a fresh install every run; without this the first test
        // to pair a daemon changes what every later test starts from.
        if CommandLine.arguments.contains("--uitest-reset") {
            for daemon in await directory.all() { try? await directory.remove(id: daemon.id) }
        }
        saved = await directory.all()
        startMonitoringPath()
        if let active = await directory.active() {
            await activate(active)
        }
    }

    /// Asks the session to retry at once whenever the network path changes.
    ///
    /// The monitor also reports the current path as soon as it starts; that
    /// is harmless, because `reconnectNow` does nothing while connected. An
    /// unsatisfied path is skipped: an attempt with no route fails at once,
    /// and would only reset the backoff the retry loop is running.
    private func startMonitoringPath() {
        guard !isMonitoringPath else { return }
        isMonitoringPath = true
        // The handler runs on the monitor's own queue, so it only forwards
        // into a stream; the main actor reads it from there.
        let (paths, continuation) = AsyncStream<Bool>.makeStream(bufferingPolicy: .bufferingNewest(1))
        pathMonitor.pathUpdateHandler = { @Sendable path in
            continuation.yield(path.status == .satisfied)
        }
        pathMonitor.start(queue: DispatchQueue(label: "ai.perceo.archductor.path-monitor"))
        pathObservation = Task { [weak self] in
            for await satisfied in paths where satisfied {
                await self?.session?.reconnectNow()
            }
        }
    }

    func activate(_ daemon: SavedDaemon) async {
        // The tray holds the old daemon's notifications; their thread ids
        // would point at unrelated chats on this one.
        if let previous = activeDaemon, previous.id != daemon.id {
            localNotifications.removeAll()
        }
        await disconnect()
        await directory.setActive(daemon.id)
        activeDaemon = daemon
        isConnecting = true
        defer { isConnecting = false }

        // `try?` already flattens the store's optional, so one binding is all
        // that is needed to mean "no token saved for this daemon".
        guard let token = try? await directory.token(for: daemon.id), !token.isEmpty else {
            connectionError = "No saved token for \(daemon.label). Pair this daemon again."
            return
        }
        let session = DaemonSession(address: daemon.address, token: token)
        do {
            try await session.connect()
        } catch DaemonSessionError.authenticationFailed {
            connectionError = "\(daemon.label) rejected the saved token. Pair again to get a fresh one."
            return
        } catch ArchcarTransportError.connectionFailed(let reason) {
            // The transport already worked out which of "not running", "not on
            // the VPN", and "asleep" this is; repeating a generic question here
            // would throw that away.
            connectionError = reason
            return
        } catch {
            connectionError =
                "Could not reach \(daemon.address.host):\(daemon.address.port) — \(UserFacingMessage.describing(error))"
            return
        }
        connectionError = nil
        self.session = session
        let store = WorkspacesStore(session: session)
        workspaces = store
        // Every successful refresh from here on — this first load, a
        // foreground refetch, the refetch after a reconnect — retries a held tap.
        notificationTaps.attach(to: store)
        await store.refresh()
        observation = Task { await store.observe() }
        let archductorStore = ArchductorsStore(session: session)
        archductors = archductorStore
        // Loads on connect and on every `archductors_changed`.
        archductorObservation = Task { await archductorStore.observe() }
        notificationObservation = Task { await observeNotifications(session: session, daemonID: daemon.id) }
        await localNotifications.requestAuthorizationAndRegister()
    }

    func handleNotificationTap(_ tap: NotificationTap) {
        Task { await notificationTaps.tapped(tap) }
    }

    func clearChatOpenRequest() {
        notificationTaps.clearRequest()
    }

    func refreshSavedList() async {
        saved = await directory.all()
    }

    /// Daemons on the active daemon's tailnet that this phone could pair with.
    /// Asked of the daemon because the phone cannot run `tailscale` itself.
    func tailscaleSuggestions() async throws -> [TailscalePeer] {
        guard let session else { return [] }
        return try await TailscaleDiscovery.suggestions(via: session, excluding: saved)
    }

    /// Move a workspace off the active daemon onto another paired one. The
    /// phone runs the whole transfer; the daemons never talk to each other.
    @discardableResult
    func transfer(workspace: String, to daemon: SavedDaemon, force: Bool = false) async throws -> String {
        guard let session, let from = activeDaemon else {
            throw WorkspaceTransfer.Failure.refused("Connect to a daemon first.")
        }
        guard let token = try await directory.token(for: daemon.id), !token.isEmpty else {
            throw WorkspaceTransfer.Failure.refused("No saved token for \(daemon.label). Pair it again.")
        }
        let target = DaemonSession(address: daemon.address, token: token)
        let name = try await WorkspaceTransfer.run(
            workspace: workspace,
            from: WorkspaceTransfer.Endpoint(label: from.label, session: session),
            to: WorkspaceTransfer.Endpoint(label: daemon.label, session: target),
            force: force)
        await workspaces?.refresh()
        return name
    }

    func disconnect() async {
        observation?.cancel()
        observation = nil
        archductorObservation?.cancel()
        archductorObservation = nil
        notificationObservation?.cancel()
        notificationObservation = nil
        await session?.disconnect()
        session = nil
        workspaces = nil
        archductors = nil
    }

    /// The socket does not survive suspension, so coming back to the front
    /// reconnects and refetches rather than trying to replay what was missed.
    ///
    /// An existing session is reconnected in place, not replaced: every open
    /// chat, review and terminal store holds this same `DaemonSession`, and
    /// each resubscribes and refetches once it reconnects. Building a new one
    /// would leave those screens bound to a session nobody reconnects.
    func handleForeground() async {
        guard let active = activeDaemon else { return }
        guard let session else {
            await activate(active)
            return
        }
        if await session.connectionState == .connected {
            async let inventory: Void? = workspaces?.refresh()
            async let managers: Void? = archductors?.refresh()
            _ = await (inventory, managers)
        } else {
            await session.reconnectNow()
        }
    }

    private func observeNotifications(session: DaemonSession, daemonID: String) async {
        while !Task.isCancelled {
            guard let subscription = await session.connectedEvents() else { return }
            for await event in subscription.events {
                // Name the workspace, chat and agent rather than "Thread 42"
                // when the list already knows the thread; otherwise the copy
                // falls back to the number on its own.
                let context = workspaces?
                    .notificationContext(forThread: EventNotificationDescriptor.threadID(of: event))
                    ?? NotificationContext()
                guard let descriptor = EventNotificationDescriptor.from(event, context: context)
                else { continue }
                await localNotifications.deliver(descriptor, daemonID: daemonID)
            }
        }
    }

    func registerRemoteDeviceToken(_ token: String) async {
        guard let session else {
            ArchcarLog.notifications.notice("remote notification token arrived with no active daemon session")
            return
        }
        do {
            _ = try await session.request(
                RegisterNotificationDeviceRequest(
                    token: token,
                    appBundle: "ai.perceo.archductor.ios"))
            ArchcarLog.notifications.notice("registered remote notification device with daemon")
        } catch {
            ArchcarLog.notifications.error(
                "failed to register remote notification device: \(String(describing: error), privacy: .public)")
        }
    }
}
