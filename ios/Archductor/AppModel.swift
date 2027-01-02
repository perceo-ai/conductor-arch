import ArchcarKit
import Foundation
import Network
import UIKit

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
    /// What needs you, kept while other pages are on show.
    private(set) var attention: AttentionStore?
    /// What Settings has read from the machine in use.
    private(set) var machineSettings: MachineSettingsStore?
    private(set) var connectionError: String?
    private(set) var isConnecting = false
    /// Whether the event stream is up. The stores exist before that, showing
    /// what was kept from last time.
    private(set) var isConnected = false
    /// Just opened, or just back in front, and still connecting.
    private(set) var isSettling = false
    /// False until the paired machines have been read.
    private(set) var isLoaded = false
    /// Where the pane and the sidebar are.
    let shell = ShellState()
    /// Where they were on the active daemon last time, for the shell to go
    /// back to.
    private(set) var shellPlace: ShellPlace?
    private let caches: DaemonCaches
    private var cache: DaemonCache?
    /// Bumped by every `activate`, so one overtaken by another stops.
    private var activation = 0
    /// Holds a tapped notification until the active daemon's list can answer
    /// it, then publishes the chat to open.
    let notificationTaps = NotificationTapRouter()
    /// What each workspace's pane keeps across being rebuilt: drafts, and a
    /// transfer under way.
    let paneStates = WorkspacePaneStates()
    /// A chat a tapped notification asked to open, once it is resolved. The
    /// views act on it and then call `clearChatOpenRequest()`.
    var chatOpenRequest: ChatThreadLookup.Resolution? { notificationTaps.request }

    private var connectionObservation: Task<Void, Never>?
    private var settlingTimer: Task<Void, Never>?
    private var observation: Task<Void, Never>?
    private var archductorObservation: Task<Void, Never>?
    private var notificationObservation: Task<Void, Never>?
    private let localNotifications = LocalNotificationService()
    /// Watches for the network path changing — Wi-Fi to cellular, a VPN coming
    /// up — which is the moment a dropped session is most likely to come back.
    @ObservationIgnored private let pathMonitor = NWPathMonitor()
    @ObservationIgnored private var isMonitoringPath = false
    @ObservationIgnored private var pathObservation: Task<Void, Never>?

    init(directory: DaemonDirectory = DaemonDirectory(), caches: DaemonCaches = DaemonCaches()) {
        self.directory = directory
        self.caches = caches
        localNotifications.hasLiveDaemonSession = { [weak self] in self?.isConnected == true }
        localNotifications.onNotificationTapped = { [weak self] tap in
            self?.handleNotificationTap(tap)
        }
        notificationTaps.inventory = { [weak self] in self?.workspaces }
        notificationTaps.archductors = { [weak self] in self?.archductors }
        notificationTaps.activeDaemonID = { [weak self] in self?.activeDaemon?.id }
        notificationTaps.activeDaemonSelfID = { [weak self] in await self?.session?.remoteDaemonSelfID }
    }

    func load() async {
        // UI tests need a fresh install every run; without this the first test
        // to pair a daemon changes what every later test starts from.
        if CommandLine.arguments.contains("--uitest-reset") {
            for daemon in await directory.all() { await forget(daemon) }
        }
        saved = await directory.all()
        caches.removeAll(except: saved.map(\.id))
        isLoaded = saved.isEmpty
        defer { isLoaded = true }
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

    /// Switches to a daemon. What was kept from last time goes on screen at
    /// once, with the connection and the current answers behind it.
    func activate(_ daemon: SavedDaemon) async {
        activation += 1
        let mine = activation
        // The tray holds the old daemon's notifications; their thread ids
        // would point at unrelated chats on this one.
        let previous = activeDaemon
        if let previous, previous.id != daemon.id {
            localNotifications.removeAll()
        }
        keepPlaces()
        await disconnect()
        await directory.setActive(daemon.id)
        guard mine == activation else { return }
        if cache == nil || previous?.id != daemon.id { openCache(for: daemon, switching: previous != nil) }
        activeDaemon = daemon
        isLoaded = true
        connectionError = nil
        isConnecting = true
        defer { if mine == activation { isConnecting = false } }
        settle()

        // `try?` already flattens the store's optional, so one binding is all
        // that is needed to mean "no token saved for this daemon".
        guard let token = try? await directory.token(for: daemon.id), !token.isEmpty else {
            connectionError = "No saved token for \(daemon.label). Pair this daemon again."
            return
        }
        let session = DaemonSession(address: daemon.address, token: token, cache: cache)
        let store = WorkspacesStore(session: session)
        let archductorStore = ArchductorsStore(session: session)
        let attentionStore = AttentionStore(session: session)
        let hasKept = await store.prime()
        await archductorStore.prime()
        await attentionStore.prime()
        guard mine == activation else { return }

        func show() {
            self.session = session
            workspaces = store
            archductors = archductorStore
            attention = attentionStore
            machineSettings = MachineSettingsStore(session: session)
            // Every successful refresh from here on — the first load, a
            // foreground refetch, the refetch after a reconnect — retries a
            // held tap.
            notificationTaps.attach(to: store)
        }
        if hasKept { show() }

        let failure: String?
        do {
            try await session.connect()
            failure = nil
        } catch DaemonSessionError.authenticationFailed {
            guard mine == activation else { return }
            // Nothing kept stays on screen for a token that no longer works.
            await disconnect()
            connectionError = "\(daemon.label) rejected the saved token. Pair again to get a fresh one."
            return
        } catch ArchcarTransportError.connectionFailed(let reason) {
            // The transport already worked out which of "not running", "not on
            // the VPN", and "asleep" this is; repeating a generic question here
            // would throw that away.
            failure = reason
        } catch {
            failure =
                "Could not reach \(daemon.address.host):\(daemon.address.port) — \(UserFacingMessage.describing(error))"
        }
        guard mine == activation else {
            await session.disconnect()
            return
        }
        if let failure {
            guard hasKept else {
                connectionError = failure
                return
            }
            // What is on screen stays, marked as out of date, and the session
            // keeps trying.
            await session.retryInBackground()
        } else if !hasKept {
            show()
            await store.refresh()
            guard mine == activation else { return }
        }
        connectionObservation = Task { await observeConnections(session: session, daemon: daemon) }
        observation = Task { await store.observe() }
        // Loads on connect and on every `archductors_changed`.
        archductorObservation = Task { await archductorStore.observe() }
        notificationObservation = Task { await observeNotifications(session: session, daemonID: daemon.id) }
    }

    /// Follows the connection for as long as the session is in use.
    private func observeConnections(session: DaemonSession, daemon: SavedDaemon) async {
        while !Task.isCancelled {
            guard let subscription = await session.connectedEvents() else { return }
            if let cache, await !cache.belongs(to: session.remoteDaemonSelfID) {
                // Another daemon answers at this address now. What is on
                // screen is about workspaces it does not have.
                paneStates.forget(daemon: daemon.id)
                Task { await activate(daemon) }
                return
            }
            connectionError = nil
            isConnected = true
            isSettling = false
            await localNotifications.requestAuthorizationAndRegister()
            for await _ in subscription.events {}
            guard !Task.isCancelled else { return }
            isConnected = false
        }
    }

    private func settle() {
        isSettling = true
        settlingTimer?.cancel()
        settlingTimer = Task {
            try? await Task.sleep(for: .milliseconds(1500))
            guard !Task.isCancelled else { return }
            isSettling = false
        }
    }

    // --- What is kept across launches --------------------------------------

    private struct KeptPlaces: Codable {
        let shell: ShellPlace
        let panes: [WorkspacePaneStates.KeptPane]
    }

    private func openCache(for daemon: SavedDaemon, switching: Bool) {
        let cache = caches.open(daemon.id)
        self.cache = cache
        let kept = cache.data(for: .places).flatMap { try? JSONDecoder().decode(KeptPlaces.self, from: $0) }
        shellPlace = kept?.shell
        // Changing machine happens in the sidebar, so that stays open.
        if switching { shellPlace?.sidebarShown = nil }
        if let kept { paneStates.restore(kept.panes, daemon: daemon.id) }
    }

    /// Writes down where the person is and what they were typing.
    func keepPlaces() {
        guard let activeDaemon, let cache else { return }
        let places = KeptPlaces(shell: shell.place, panes: paneStates.kept(daemon: activeDaemon.id))
        guard let data = try? JSONEncoder().encode(places) else { return }
        cache.store(data, for: .places)
    }

    /// The app is leaving the front, and may be ended without another word.
    func handleLeavingFront() {
        keepPlaces()
        guard let cache else { return }
        let application = UIApplication.shared
        var task = UIBackgroundTaskIdentifier.invalid
        task = application.beginBackgroundTask { application.endBackgroundTask(task) }
        Task {
            await Task.detached { cache.flush() }.value
            application.endBackgroundTask(task)
        }
    }

    /// Removes a paired daemon and everything the phone kept of it.
    func forget(_ daemon: SavedDaemon) async {
        let wasActive = activeDaemon?.id == daemon.id
        if wasActive {
            activation += 1
            await disconnect()
            localNotifications.removeAll()
            activeDaemon = nil
            connectionError = nil
            isConnecting = false
        }
        (wasActive ? cache : caches.open(daemon.id))?.destroy()
        if wasActive { cache = nil }
        paneStates.forget(daemon: daemon.id)
        try? await directory.remove(id: daemon.id)
        saved = await directory.all()
        if wasActive, let next = await directory.active() { await activate(next) }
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
        connectionObservation?.cancel()
        connectionObservation = nil
        observation?.cancel()
        observation = nil
        archductorObservation?.cancel()
        archductorObservation = nil
        notificationObservation?.cancel()
        notificationObservation = nil
        let ending = session
        session = nil
        workspaces = nil
        archductors = nil
        attention = nil
        machineSettings = nil
        isConnected = false
        paneStates.dropStores()
        await ending?.disconnect()
    }

    /// The socket does not survive suspension, so coming back to the front
    /// reconnects and refetches rather than trying to replay what was missed.
    ///
    /// An existing session is reconnected in place, not replaced: every open
    /// chat, review and terminal store holds this same `DaemonSession`, and
    /// each resubscribes and refetches once it reconnects. Building a new one
    /// would leave those screens bound to a session nobody reconnects.
    func handleForeground() async {
        // One already connecting must not be started over.
        guard let active = activeDaemon, !isConnecting else { return }
        guard let session else {
            await activate(active)
            return
        }
        if await session.connectionState == .connected {
            async let inventory: Void? = workspaces?.refresh()
            async let managers: Void? = archductors?.refresh()
            _ = await (inventory, managers)
        } else {
            settle()
            await session.reconnectNow()
        }
    }

    private func observeNotifications(session: DaemonSession, daemonID: String) async {
        while !Task.isCancelled {
            guard let subscription = await session.connectedEvents() else { return }
            for await event in subscription.events {
                // Name the workspace and chat, or the Archductor, rather than
                // "Thread 42"; the copy falls back to the number on its own.
                let context = await NotificationContext.naming(
                    event, workspaces: workspaces, archductors: archductors)
                guard let descriptor = EventNotificationDescriptor.from(event, context: context)
                else { continue }
                // The person hears about this chat from its Archductor.
                if await WatchedChats.isLookedAfter(
                    event, workspaces: workspaces, archductors: archductors) { continue }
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
