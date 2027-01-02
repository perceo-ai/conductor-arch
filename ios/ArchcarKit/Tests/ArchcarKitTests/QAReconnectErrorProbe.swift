import Foundation
import Testing

@testable import ArchcarKit

// QA evidence probe for PR #626 (kanban task t_0010e72e). Written by the
// reviewer, not the author. It references no symbol the PR's SOURCE diff
// introduces, so the same file compiles and runs unchanged on the base commit
// and on the head, which is what makes the base/head comparison meaningful.
// NOT FOR MERGE.

private func qaFailureMessage(_ state: ConnectionState) -> String? {
    guard case .failed(let shown) = state else { return nil }
    return shown
}

private func qaReplyID(_ line: String) -> String? {
    guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any] else {
        return nil
    }
    return object["id"] as? String
}

/// Acceptance criterion 2: a reconnect that genuinely fails must still surface
/// its error. The diff gates `connectionState = .failed(...)` behind a
/// generation check, so the question this answers is whether a CURRENT attempt
/// can still write it, or whether the gate swallows a real failure.
@Test func qaProbeGenuineReconnectFailureStillSurfacesItsError() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond { _ in nil }
    // A wait far longer than the probe allows, so only the forced attempt runs
    // and the backed-off loop cannot race it.
    let session = DaemonSession(
        address: await daemon.address, token: "t",
        backoff: Backoff(base: .seconds(30), cap: .seconds(30)))
    try await session.connect()
    let events = await session.events
    let drained = Task { for await _ in events {} }

    // The daemon is gone for good, so every later connect genuinely fails.
    await daemon.stop()
    #expect(await finishes(drained))

    await session.reconnectNow()

    let surfaced = await eventually {
        let state = await session.connectionState
        return qaFailureMessage(state) != nil
    }
    let state = await session.connectionState
    let shown = qaFailureMessage(state)
    print("QAPROBE-AC2 surfaced=\(surfaced) state=\(state)")
    print("QAPROBE-AC2 message=\(shown ?? "<NONE — the clear path swallowed it>")")
    #expect(surfaced)
    #expect(shown?.isEmpty == false)
    // A raw enum dump would mean the state is set but useless to a reader;
    // `UserFacingMessage.describing` exists to prevent that.
    #expect(shown?.contains("Swift.") != true)
    #expect(shown?.contains("ArchcarKit.") != true)

    // And it must STAY surfaced: nothing may lift it without a real connect.
    try await Task.sleep(for: .milliseconds(400))
    let later = await session.connectionState
    print("QAPROBE-AC2 after-400ms state=\(later)")
    #expect(qaFailureMessage(later) != nil)

    await session.disconnect()
}

/// Acceptance criterion 1, at the recovery level rather than the state level:
/// once an obsolete handshake is released after a newer reconnect has been
/// confirmed, the session must still be a WORKING session — events flow, and a
/// later drop is still recovered from on its own.
@Test func qaProbeSessionStillRecoversAfterAnObsoleteHandshakeIsReleased() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond { _ in nil }
    await daemon.stampHandshake(daemonSelfID: "initial")
    let session = DaemonSession(
        address: await daemon.address, token: "t",
        backoff: Backoff(base: .milliseconds(20), cap: .milliseconds(20)))
    try await session.connect()

    await daemon.stampHandshake(daemonSelfID: "obsolete")
    await daemon.holdNext { line in MockDaemon.requestType(line) == "list_repositories" }
    await daemon.endEventConnection()
    #expect(await eventually { await daemon.heldCount == 1 })

    await daemon.stampHandshake(daemonSelfID: "newer")
    await session.reconnectNow()
    await daemon.waitForSubscribes(2)
    #expect(await eventually { await session.connectionState == .connected })

    // Release the obsolete attempt's handshake, answered as a success.
    await daemon.respond { line in
        guard let id = qaReplyID(line), MockDaemon.requestType(line) == "list_repositories" else { return nil }
        return #"{"id":"\#(id)","payload":{"type":"repositories","repositories":[],"daemon_self_id":"obsolete"}}"#
    }
    await daemon.release()
    try await Task.sleep(for: .milliseconds(400))
    let afterRelease = await session.connectionState
    let selfID = await session.remoteDaemonSelfID
    print("QAPROBE-AC1 after-release state=\(afterRelease) selfID=\(selfID ?? "<nil>")")

    // 1. Still reads as connected, and still names the NEWER daemon.
    #expect(afterRelease == .connected)
    #expect(selfID == "newer")

    // 2. Events still reach a subscriber taken after the release.
    let events = await session.events
    let received = Task { () -> Bool in
        for await _ in events { return true }
        return false
    }
    await daemon.push(#"{"id":"e1","payload":{"type":"inventory_changed","scope":"workspace","workspace":"w"}}"#)
    let delivered = await finishes(received)
    print("QAPROBE-AC1 event-delivered=\(delivered)")
    #expect(delivered)

    // 3. A later drop is still recovered from on its own, so the obsolete
    //    attempt left no connection behind that nobody owns.
    await daemon.endEventConnection()
    let recovered = await eventually(within: .seconds(5)) {
        let count = await daemon.subscribeCount
        let state = await session.connectionState
        return count >= 4 && state == .connected
    }
    let finalCount = await daemon.subscribeCount
    let finalState = await session.connectionState
    print("QAPROBE-AC1 recovered-after-later-drop=\(recovered) subscribes=\(finalCount) state=\(finalState)")
    #expect(recovered)

    await session.disconnect()
    await daemon.stop()
}
