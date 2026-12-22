
// ---------------------------------------------------------------------------
// qa probe for PR #324 — NOT FOR MERGE.
//
// Written to compile against BOTH the base tree (305a0d54) and the head tree
// (2a879437): it references only `groups`, `orphanedWorkspaces`, `workspaces`,
// `chatThreads`, `restore(_:)` and `refresh()`, all of which exist on base.
// It therefore runs unchanged on both trees, and pass/fail is decided purely by
// the fix. No symbol introduced by the diff (`activeWorkspaces`,
// `activeChatThreads`) is named anywhere below.
// ---------------------------------------------------------------------------

private final class QAProbeState: @unchecked Sendable {
    private let lock = NSLock()
    private var value = "archived"
    var oldSpikeStatus: String {
        get { lock.lock(); defer { lock.unlock() }; return value }
        set { lock.lock(); defer { lock.unlock() }; value = newValue }
    }
}

private func qaProbeInventory(oldSpikeStatus: String) -> String {
    """
    {"type":"inventory_snapshot","repositories":[{"id":1,"name":"demo","root_path":"/r",\
    "default_branch":"main","remote_name":"origin","active_workspaces":1,"total_workspaces":3}],\
    "workspaces":[{"id":7,"name":"fix-auth","repository_name":"demo","path":"/p","branch":"b",\
    "base_ref":"main","status":"active","open_todos":0,"active_sessions":0,"run_running":false,\
    "changed_files":0,"diff_additions":0,"diff_deletions":0,"updated_at":"2"},\
    {"id":9,"name":"old-spike","repository_name":"demo","path":"/p","branch":"b","base_ref":"main",\
    "status":"\(oldSpikeStatus)","open_todos":0,"active_sessions":0,"run_running":false,\
    "changed_files":0,"diff_additions":0,"diff_deletions":0,"updated_at":"3"},\
    {"id":10,"name":"old-orphan","repository_name":"gone","path":"/p","branch":"b",\
    "base_ref":"main","status":"archived","open_todos":0,"active_sessions":0,"run_running":false,\
    "changed_files":0,"diff_additions":0,"diff_deletions":0,"updated_at":"1"}],\
    "chat_threads":{"fix-auth":[{"id":1,"provider":"claude","title":"live","status":"idle",\
    "updated_at":"2"}],"old-spike":[{"id":2,"provider":"claude","title":"stale","status":"idle",\
    "updated_at":"3"}]}}
    """
}

@MainActor
private func qaProbeStore(_ daemon: MockDaemon, _ state: QAProbeState) async throws
    -> (DaemonSession, WorkspacesStore)
{
    await daemon.respond(to: { line in
        guard let id = replyID(line), let type = requestType(line) else { return nil }
        switch type {
        case "get_inventory_snapshot":
            let body = qaProbeInventory(oldSpikeStatus: state.oldSpikeStatus)
            return #"{"id":"\#(id)","payload":\#(body)}"#
        case "restore_workspace":
            // The daemon un-archives it, so every later snapshot reports it active.
            state.oldSpikeStatus = "active"
            return #"{"id":"\#(id)","payload":{"type":"workspace_updated","name":"old-spike"}}"#
        default:
            return nil
        }
    })
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = WorkspacesStore(session: session)
    await store.refresh()
    return (session, store)
}

/// qa probe, criterion 1 (workspace list half).
///
/// An archived workspace must not appear in the grouped workspace list, and an
/// archived workspace whose repository is gone must not reappear via the
/// "Repository missing" bucket. The full `workspaces` array must still carry
/// all three, because a tapped notification resolves against it.
@MainActor
@Test func qaProbe324WorkspaceListHidesArchived() async throws {
    let daemon = try await MockDaemon()
    let (session, workspaces) = try await qaProbeStore(daemon, QAProbeState())

    #expect(workspaces.groups.first?.workspaces.map(\.name) == ["fix-auth"])
    #expect(workspaces.orphanedWorkspaces.isEmpty)
    // The unfiltered snapshot is retained: 3 in, 3 kept.
    #expect(workspaces.workspaces.count == 3)
    // The archived workspace really does hold a live chat in this fixture, so
    // the chat-list half has something to leak.
    #expect(workspaces.chatThreads["old-spike"]?.count == 1)

    await session.disconnect()
    await daemon.stop()
}

/// qa probe, criterion 3 (archive is reversible, no relaunch).
///
/// One store instance throughout: hidden while archived, visible again after
/// `restore`, with no re-instantiation and no second `WorkspacesStore`. A cache
/// that kept it hidden after restore would fail the final expectation.
@MainActor
@Test func qaProbe324RestoreUnhidesWithoutRelaunch() async throws {
    let daemon = try await MockDaemon()
    let state = QAProbeState()
    let (session, workspaces) = try await qaProbeStore(daemon, state)

    // Hidden while archived.
    #expect(workspaces.groups.first?.workspaces.map(\.name) == ["fix-auth"])
    let refreshesBefore = workspaces.refreshCount

    // Restore it through the same store, the way the daemon/CLI would.
    let target = try #require(workspaces.workspaces.first { $0.name == "old-spike" })
    let ok = await workspaces.restore(target)
    #expect(ok)

    let sent = await daemon.receivedLines.compactMap(requestType)
    #expect(sent.contains("restore_workspace"))
    // The store refetched rather than patching, on its own, with no relaunch.
    #expect(workspaces.refreshCount > refreshesBefore)

    // Visible again on the SAME store instance.
    #expect(workspaces.groups.first?.workspaces.map(\.name).sorted() == ["fix-auth", "old-spike"])

    await session.disconnect()
    await daemon.stop()
}
