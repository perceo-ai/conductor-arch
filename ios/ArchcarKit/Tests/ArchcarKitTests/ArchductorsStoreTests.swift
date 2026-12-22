import Foundation
import Testing

@testable import ArchcarKit

private func request(_ line: String) -> (id: String, payload: [String: Any])? {
    guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
          let id = object["id"] as? String,
          let payload = object["payload"] as? [String: Any] else { return nil }
    return (id, payload)
}

private func archductorJSON(id: Int, name: String, paused: Bool = false, targets: String = "[]") -> String {
    #"{"id":\#(id),"thread_id":\#(id + 100),"name":"\#(name)","provider":"claude","workspace":"@archductors","targets":\#(targets),"watch_paused":\#(paused),"created_at":"1","updated_at":"1"}"#
}

/// A small in-memory daemon: list, create, rename, targets, pause, delete.
private final class FakeArchductors: @unchecked Sendable {
    private let lock = NSLock()
    private var rows: [(id: Int, name: String, paused: Bool, targets: String)] = [
        (1, "Release Captain", false, "[]"),
    ]
    private var nextID = 2
    var listCount = 0

    func json(_ row: (id: Int, name: String, paused: Bool, targets: String)) -> String {
        archductorJSON(id: row.id, name: row.name, paused: row.paused, targets: row.targets)
    }

    func answer(_ line: String) -> String? {
        guard let (id, payload) = request(line), let type = payload["type"] as? String else { return nil }
        lock.lock()
        defer { lock.unlock() }
        func one(_ index: Int) -> String {
            #"{"id":"\#(id)","payload":{"type":"archductor","archductor":\#(json(rows[index]))}}"#
        }
        let target = (payload["id"] as? Int).flatMap { want in rows.firstIndex { $0.id == want } }
        switch type {
        case "list_archductors":
            listCount += 1
            let list = rows.map(json).joined(separator: ",")
            return #"{"id":"\#(id)","payload":{"type":"archductors","archductors":[\#(list)]}}"#
        case "create_archductor":
            let specs = (payload["targets"] as? [[String: Any]]) ?? []
            let targets = specs.map { spec -> String in
                if let workspace = spec["workspace"] as? String {
                    return #"{"kind":"workspace","workspace":"\#(workspace)"}"#
                }
                return #"{"kind":"chat","thread_id":\#(spec["thread_id"] as? Int ?? 0)}"#
            }
            rows.append((nextID, payload["name"] as? String ?? "", false, "[\(targets.joined(separator: ","))]"))
            nextID += 1
            return one(rows.count - 1)
        case "rename_archductor":
            guard let target else { return error(id, "no archductor") }
            rows[target].name = payload["name"] as? String ?? ""
            return one(target)
        case "set_archductor_watch_paused":
            guard let target else { return error(id, "no archductor") }
            rows[target].paused = payload["paused"] as? Bool ?? false
            return one(target)
        case "set_archductor_targets":
            guard let target else { return error(id, "no archductor") }
            let count = (payload["targets"] as? [Any])?.count ?? 0
            rows[target].targets = count == 0 ? "[]" : #"[{"kind":"workspace","workspace":"berlin"}]"#
            return one(target)
        case "delete_archductor":
            guard let target else { return error(id, "no archductor") }
            let reply = one(target)
            rows.remove(at: target)
            return reply
        default:
            return nil
        }
    }

    private func error(_ id: String, _ message: String) -> String {
        #"{"id":"\#(id)","payload":{"type":"error","message":"\#(message)"}}"#
    }
}

@MainActor
private func connected(_ fake: FakeArchductors) async throws -> (MockDaemon, DaemonSession) {
    let daemon = try await MockDaemon()
    await daemon.respond(to: { fake.answer($0) })
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    return (daemon, session)
}

@MainActor
@Test func archductorsStoreLoadsTheList() async throws {
    let fake = FakeArchductors()
    let (daemon, session) = try await connected(fake)
    let store = ArchductorsStore(session: session)
    #expect(!store.hasLoaded)

    await store.refresh()

    #expect(store.hasLoaded)
    #expect(store.isSupported)
    #expect(store.lastError == nil)
    #expect(store.archductors.map(\.name) == ["Release Captain"])
    #expect(store.archductor(id: 1)?.threadID == 101)

    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func archductorsStoreMutationsFoldTheAnswerIn() async throws {
    let fake = FakeArchductors()
    let (daemon, session) = try await connected(fake)
    let store = ArchductorsStore(session: session)
    await store.refresh()

    let created = try #require(await store.create(
        name: "  Night Watch ", provider: "codex",
        targets: [.workspace("berlin"), .chat(threadID: 13)], message: "   "))
    #expect(created.name == "Night Watch")
    #expect(created.targets.count == 2)
    #expect(store.archductors.map(\.name) == ["Release Captain", "Night Watch"])
    // Blank instructions are not sent.
    let createLine = try #require(await daemon.receivedLines.first { $0.contains("create_archductor") })
    #expect(!createLine.contains("\"message\""))
    #expect(createLine.contains("\"provider\":\"codex\""))

    #expect(await store.rename(created.id, to: "Night Shift"))
    #expect(store.archductor(id: created.id)?.name == "Night Shift")

    #expect(await store.setPaused(created.id, true))
    #expect(store.archductor(id: created.id)?.watchPaused == true)

    #expect(await store.setTargets(created.id, []))
    #expect(store.archductor(id: created.id)?.targets.isEmpty == true)

    #expect(await store.delete(created.id))
    #expect(store.archductor(id: created.id) == nil)
    #expect(store.archductors.map(\.name) == ["Release Captain"])
    #expect(store.lastError == nil)

    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func archductorsStoreRefusesABlankNameWithoutAskingTheDaemon() async throws {
    let fake = FakeArchductors()
    let (daemon, session) = try await connected(fake)
    let store = ArchductorsStore(session: session)

    #expect(await store.create(name: "   ", provider: nil, targets: [], message: nil) == nil)
    #expect(store.lastError == "Give the Archductor a name.")
    #expect(await daemon.receivedLines.contains { $0.contains("create_archductor") } == false)

    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func archductorsStoreReportsADaemonError() async throws {
    let fake = FakeArchductors()
    let (daemon, session) = try await connected(fake)
    let store = ArchductorsStore(session: session)
    await store.refresh()

    #expect(await store.rename(999, to: "Ghost") == false)
    let error = try #require(store.lastError)
    #expect(error.hasPrefix("Could not rename it."))
    #expect(error.contains("no archductor"))
    // The list is left as it was.
    #expect(store.archductors.map(\.name) == ["Release Captain"])

    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func archductorsStoreTreatsAnOldDaemonAsEmptyNotBroken() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond(to: { line in
        guard let (id, payload) = request(line), payload["type"] as? String == "list_archductors" else { return nil }
        // What serde says about a request type it has never heard of.
        return #"{"id":"\#(id)","payload":{"type":"error","message":"unknown variant `list_archductors`, expected one of `subscribe`"}}"#
    })
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ArchductorsStore(session: session)

    await store.refresh()

    #expect(store.archductors.isEmpty)
    #expect(store.lastError == nil)
    #expect(store.isSupported == false)
    #expect(store.hasLoaded)

    await session.disconnect()
    await daemon.stop()
}

/// Polls until `condition` holds or about five seconds pass: the full suite
/// runs in parallel, so a fixed sleep is a race against machine load.
@MainActor
private func eventually(_ condition: () -> Bool) async {
    let deadline = ContinuousClock.now + .seconds(5)
    while !condition(), ContinuousClock.now < deadline {
        try? await Task.sleep(for: .milliseconds(20))
    }
}

@MainActor
@Test func archductorsStoreReloadsOnArchductorsChanged() async throws {
    let fake = FakeArchductors()
    let (daemon, session) = try await connected(fake)
    let store = ArchductorsStore(session: session)
    let observing = Task { await store.observe() }
    await eventually { store.hasLoaded }
    #expect(store.archductors.count == 1)
    await daemon.waitForSubscribes(1)

    // Something else (the desktop, the CLI) created one.
    _ = fake.answer(#"{"id":"x","payload":{"type":"create_archductor","name":"Elsewhere"}}"#)
    // Unrelated churn does not cost a list.
    await daemon.push(#"{"id":"e2","payload":{"type":"inventory_changed","scope":"workspace","workspace":"w"}}"#)
    await daemon.push(#"{"id":"e1","payload":{"type":"archductors_changed"}}"#)
    await eventually { store.archductors.count == 2 }

    #expect(store.archductors.map(\.name) == ["Release Captain", "Elsewhere"])
    #expect(store.refreshCount == 2)

    observing.cancel()
    await session.disconnect()
    await daemon.stop()
}
