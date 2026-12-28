import Foundation
import Testing

@testable import ArchcarKit

// A chat a running Archductor watches is quiet: the person hears about it from
// the Archductor. Any doubt means the notification is shown.

private func archductor(
    _ targets: [ArchductorTarget], paused: Bool = false, running: Bool? = true
) -> Archductor {
    Archductor(
        id: 1, threadID: 101, name: "Release Captain", provider: "claude",
        workspace: Archductor.homeWorkspace, targets: targets, watchPaused: paused,
        directory: nil, createdAt: "1", updatedAt: "1", running: running)
}

private let berlin = ArchductorTarget.workspace(name: "berlin")

private func quiet(_ archductors: [Archductor], thread: Int64 = 9, workspace: String? = "berlin") -> Bool {
    WatchedChats.lookedAfter(by: archductors, workspace: workspace, threadID: thread)
}

@Test func aWatchedChatIsLookedAfterThroughItsWorkspaceOrByItself() {
    #expect(quiet([archductor([berlin])]))
    #expect(quiet([archductor([.chat(workspace: "berlin", threadID: 9, title: nil)])]))
    #expect(!quiet([archductor([berlin])], workspace: "paris"))
    #expect(!quiet([archductor([berlin])], workspace: nil))
    #expect(!quiet([archductor([.chat(workspace: "berlin", threadID: 8, title: nil)])]))
    #expect(!quiet([archductor([.unknown(kind: "x")])]))
    #expect(!quiet([]))
}

@Test func onlyARunningArchductorThatIsNotPausedKeepsAChatQuiet() {
    #expect(!quiet([archductor([berlin], running: false)]))
    #expect(!quiet([archductor([berlin], running: nil)]))
    #expect(!quiet([archductor([berlin], paused: true)]))
    // One of two is enough.
    #expect(quiet([archductor([berlin], running: false), archductor([berlin])]))
}

@Test func anArchductorsOwnChatIsNeverQuiet() {
    #expect(!quiet([archductor([.chat(workspace: nil, threadID: 101, title: nil)])], thread: 101))
}

@Test func anArchductorSaysWhetherItIsRunning() throws {
    func decoded(_ extra: String) throws -> Bool? {
        try JSONDecoder().decode(Archductor.self, from: Data(row(extra).utf8)).running
    }
    #expect(try decoded(#","running":true"#) == true)
    #expect(try decoded(#","running":false"#) == false)
    // A daemon from before it was said.
    #expect(try decoded("") == nil)
}

private func row(_ extra: String) -> String {
    #"{"id":1,"thread_id":101,"name":"Release Captain","provider":"claude","workspace":"@archductors","targets":[{"kind":"chat","workspace":"berlin","thread_id":9}],"watch_paused":false,"created_at":"1","updated_at":"1"\#(extra)}"#
}

/// What the daemon answers next; nil makes it fail.
private final class Answers: @unchecked Sendable {
    private let lock = NSLock()
    private var current: Bool? = true
    var running: Bool? {
        get { lock.withLock { current } }
        set { lock.withLock { current = newValue } }
    }

    func reply(_ line: String) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
              let id = object["id"] as? String,
              let payload = object["payload"] as? [String: Any],
              payload["type"] as? String == "list_archductors" else { return nil }
        guard let running else {
            return #"{"id":"\#(id)","payload":{"type":"error","message":"database is locked"}}"#
        }
        return #"{"id":"\#(id)","payload":{"type":"archductors","archductors":[\#(row(",\"running\":\(running)"))]}}"#
    }
}

@MainActor
@Test func theDaemonIsAskedAgainBeforeANotificationIsHeldBack() async throws {
    let answers = Answers()
    let daemon = try await MockDaemon()
    await daemon.respond { answers.reply($0) }
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ArchductorsStore(session: session)
    func quiet(_ thread: Int64) async -> Bool {
        await WatchedChats.isLookedAfter(
            .turnCompleted(sessionID: 3, threadID: thread, status: "success", durationMS: nil),
            workspaces: nil, archductors: store)
    }

    // Not loaded yet: the list is fetched first.
    #expect(await quiet(9))
    #expect(store.refreshCount == 1)
    // Nobody watches this one, so nothing is asked.
    #expect(await !quiet(8))
    #expect(store.refreshCount == 1)

    // It stopped, and no event said so: the loaded list still has it running.
    answers.running = false
    #expect(store.archductors.first?.running == true)
    #expect(await !quiet(9))

    // Running again, but the daemon cannot say.
    answers.running = true
    #expect(await quiet(9))
    answers.running = nil
    #expect(await !quiet(9))

    await session.disconnect()
    await daemon.stop()
}
