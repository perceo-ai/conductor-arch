import Foundation
import Testing

@testable import ArchcarKit

// An Archductor's chat is never in the workspace list, so its notifications
// used to read "Thread 101" and a tap on one said the chat was gone.

private let captain = Archductor(
    id: 1, threadID: 101, name: "Release Captain", provider: "claude",
    workspace: Archductor.homeWorkspace, targets: [], watchPaused: false, directory: nil,
    createdAt: "1", updatedAt: "1")

private func workspace(_ name: String) throws -> WorkspaceSummary {
    try JSONDecoder().decode(WorkspaceSummary.self, from: Data("""
    {"id":1,"name":"\(name)","repository_name":"r","path":"/p/\(name)","branch":"b",
    "base_ref":"main","status":"active","open_todos":0,"blocked_tasks":0,
    "active_sessions":0,"awaiting_input":false,"run_running":false,"changed_files":0,
    "diff_additions":0,"diff_deletions":0,"updated_at":"1000"}
    """.utf8))
}

private func thread(_ id: Int64) throws -> ChatThread {
    try JSONDecoder().decode(ChatThread.self, from: Data("""
    {"id":\(id),"provider":"claude","title":"t","status":"idle","updated_at":"1000"}
    """.utf8))
}

@MainActor
private final class FakeWorkspaces: ChatInventory {
    var workspaces: [WorkspaceSummary] = []
    var chatThreads: [String: [ChatThread]] = [:]
    var lastError: String?
    var onRefreshed: (@MainActor () -> Void)?
    var online = true
    var refreshes = 0

    func refresh() async {
        refreshes += 1
        await Task.yield()
        lastError = online ? nil : "connection failed"
        if online { onRefreshed?() }
    }
}

@MainActor
private final class FakeManagers: ArchductorInventory {
    var archductors: [Archductor] = []
    var onDaemon: [Archductor] = []
    var online = true
    var reloads = 0

    func reload() async -> Bool {
        reloads += 1
        await Task.yield()
        if online { archductors = onDaemon }
        return online
    }
}

@MainActor
private func router(_ workspaces: FakeWorkspaces, _ managers: FakeManagers) -> NotificationTapRouter {
    let router = NotificationTapRouter()
    router.inventory = { workspaces }
    router.archductors = { managers }
    router.activeDaemonID = { "d" }
    router.attach(to: workspaces)
    return router
}

// --- The tap ---------------------------------------------------------------

@MainActor
@Test func tapOpensAListedArchductor() async {
    let managers = FakeManagers()
    managers.archductors = [captain]
    let router = router(FakeWorkspaces(), managers)

    await router.tapped(NotificationTap(threadID: 101, daemonID: "d"))

    #expect(router.request == .archductor(id: 1, threadID: 101))
    #expect(managers.reloads == 0)
}

@MainActor
@Test func tapThatOpensTheAppWaitsForTheArchductorList() async {
    // Closed app: the tap comes before there is any daemon to ask.
    let router = NotificationTapRouter()
    await router.tapped(NotificationTap(threadID: 101, daemonID: nil))
    #expect(router.request == nil)

    // Connected, with the workspace list in and the Archductors not yet.
    let workspaces = FakeWorkspaces()
    let managers = FakeManagers()
    managers.onDaemon = [captain]
    router.inventory = { workspaces }
    router.archductors = { managers }
    router.attach(to: workspaces)
    await workspaces.refresh()

    #expect(await eventually { @MainActor in router.request == .archductor(id: 1, threadID: 101) })
}

@MainActor
@Test func unreachableArchductorListKeepsTheTapWithoutSpinning() async throws {
    let workspaces = FakeWorkspaces()
    let managers = FakeManagers()
    managers.online = false
    managers.onDaemon = [captain]
    let router = router(workspaces, managers)

    await router.tapped(NotificationTap(threadID: 101, daemonID: "d"))
    try await Task.sleep(for: .milliseconds(50))
    #expect(router.request == nil)
    #expect(router.hasPendingTap)
    #expect(managers.reloads == 1)

    managers.online = true
    await workspaces.refresh()
    #expect(await eventually { @MainActor in router.request == .archductor(id: 1, threadID: 101) })
}

@MainActor
@Test func deletedArchductorIsNotFound() async {
    let router = router(FakeWorkspaces(), FakeManagers())
    await router.tapped(NotificationTap(threadID: 101, daemonID: "d"))
    #expect(router.request == .notFound(threadID: 101))
}

@MainActor
@Test func anotherDaemonsTapDoesNotOpenASameNumberedArchductor() async {
    let managers = FakeManagers()
    managers.archductors = [captain]
    let router = router(FakeWorkspaces(), managers)
    await router.tapped(NotificationTap(threadID: 101, daemonID: "other"))
    #expect(router.request == .notFound(threadID: 101))
}

@MainActor
@Test func workspaceChatStillOpensBesideArchductors() async throws {
    let workspaces = FakeWorkspaces()
    let checkout = try workspace("checkout")
    workspaces.workspaces = [checkout]
    workspaces.chatThreads = ["checkout": [try thread(42)]]
    let managers = FakeManagers()
    managers.archductors = [captain]
    let router = router(workspaces, managers)
    await router.tapped(NotificationTap(threadID: 42, daemonID: "d"))
    #expect(router.request == .found(workspace: checkout, threadID: 42))
}

// --- The name --------------------------------------------------------------

private func waiting() throws -> ArchcarEvent {
    .providerInteractionRequested(try JSONDecoder().decode(ProviderInteraction.self, from: Data("""
    {"id":"ask-1","provider_key":"claude","workspace":"@archductors","thread_id":101,"session_id":3,\
    "native_id":"n","kind":"permission","title":"Approve command?","detail":"cargo test",\
    "questions":[],"native_request":{},"request_fingerprint":"f","status":"pending","created_at":"1"}
    """.utf8)))
}

/// A daemon with one Archductor, or with none it will admit to.
@MainActor
private func daemon(answering: Bool) async throws -> (MockDaemon, DaemonSession) {
    let daemon = try await MockDaemon()
    await daemon.respond { line in
        guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
              let id = object["id"] as? String,
              let payload = object["payload"] as? [String: Any],
              payload["type"] as? String == "list_archductors" else { return nil }
        return answering
            ? #"{"id":"\#(id)","payload":{"type":"archductors","archductors":[{"id":1,"thread_id":101,"name":"Release Captain","provider":"claude","workspace":"@archductors","targets":[],"watch_paused":false,"created_at":"1","updated_at":"1"}]}}"#
            : #"{"id":"\#(id)","payload":{"type":"error","message":"unknown variant `list_archductors`"}}"#
    }
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    return (daemon, session)
}

@MainActor
@Test func finishedFailedAndWaitingNameTheArchductor() async throws {
    let (daemon, session) = try await daemon(answering: true)
    let workspaces = WorkspacesStore(session: session)
    // Not loaded: the first event asks for the list, the rest find it there.
    let managers = ArchductorsStore(session: session)
    let events: [(ArchcarEvent, String)] = [
        (.turnCompleted(sessionID: 3, threadID: 101, status: "success", durationMS: 1_500), "Done in 1.5s \u{b7} Claude"),
        (.turnCompleted(sessionID: 3, threadID: 101, status: "failed", durationMS: 2_000), "Failed after 2.0s \u{b7} Claude"),
        (.sessionError(sessionID: 3, threadID: 101, message: "agent exited"), "Failed: agent exited"),
        (try waiting(), "Needs you: Approve command? \u{2014} cargo test"),
    ]
    for (event, body) in events {
        let context = await NotificationContext.naming(event, workspaces: workspaces, archductors: managers)
        let shown = try #require(EventNotificationDescriptor.from(event, context: context))
        #expect(shown.title == "Archductor \u{b7} Release Captain")
        #expect(shown.body == body)
        #expect(shown.threadID == 101)
    }
    #expect(managers.refreshCount == 1)
    await session.disconnect()
    await daemon.stop()
}

/// Each caller used to overtake the other's request and ask again, so a tap
/// and a notification together sent dozens.
@MainActor
@Test func callersThatNeedTheListTogetherShareOneRequest() async throws {
    let (daemon, session) = try await daemon(answering: true)
    let managers = ArchductorsStore(session: session)
    let callers = (0..<4).map { _ in Task { await managers.reload() } }
    for caller in callers { #expect(await caller.value) }
    #expect(managers.refreshCount == 1)
    #expect(managers.archductors.map(\.threadID) == [101])

    // Only while it is in flight: a later need asks again.
    #expect(await managers.reload())
    #expect(managers.refreshCount == 2)

    // A reload of the list that overtakes the shared one costs it one more.
    let sharing = (0..<2).map { _ in Task { await managers.reload() } }
    let refreshing = Task { await managers.refresh() }
    for caller in sharing { #expect(await caller.value) }
    await refreshing.value
    #expect(managers.refreshCount <= 5)
    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func aDaemonWithoutArchductorsStillNotifies() async throws {
    let (daemon, session) = try await daemon(answering: false)
    let managers = ArchductorsStore(session: session)
    let event = ArchcarEvent.turnCompleted(sessionID: 3, threadID: 9, status: "success", durationMS: nil)
    let context = await NotificationContext.naming(event, workspaces: nil, archductors: managers)
    #expect(EventNotificationDescriptor.from(event, context: context)?.title == "Thread 9")
    await session.disconnect()
    await daemon.stop()
}

@Test func aWaitingArchductorIsNeverPlacedInItsHiddenWorkspace() throws {
    #expect(EventNotificationDescriptor.from(try waiting())?.title == "Archductor")
}
