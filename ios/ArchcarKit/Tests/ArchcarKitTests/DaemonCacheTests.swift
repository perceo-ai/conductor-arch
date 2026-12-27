import Foundation
import Testing

@testable import ArchcarKit

/// A directory of its own per test, removed when the test lets go of it.
private final class Scratch {
    let caches: DaemonCaches
    let root: URL
    init(limits: DaemonCache.Limits = .init()) {
        root = FileManager.default.temporaryDirectory
            .appending(path: "daemon-cache-\(UUID().uuidString)")
        caches = DaemonCaches(root: root, limits: limits)
    }
    deinit { try? FileManager.default.removeItem(at: root) }

    var files: [URL] {
        let all = FileManager.default.enumerator(at: root, includingPropertiesForKeys: [.isRegularFileKey])
        return (all?.allObjects as? [URL] ?? []).filter { !$0.hasDirectoryPath }
    }
}

@Test func whatIsKeptIsThereForTheNextLaunch() {
    let scratch = Scratch()
    let first = scratch.caches.open("a")
    first.store(Data("one".utf8), for: .inventory)
    // Readable at once, before it has reached the disk.
    #expect(first.data(for: .inventory) == Data("one".utf8))
    first.flush()
    #expect(scratch.caches.open("a").data(for: .inventory) == Data("one".utf8))
}

@Test func twoDaemonsNeverSeeEachOthersData() {
    let scratch = Scratch()
    let a = scratch.caches.open("a"), b = scratch.caches.open("b")
    a.store(Data("a's".utf8), for: .projection(thread: 7))
    a.flush()
    #expect(b.data(for: .projection(thread: 7)) == nil)

    b.store(Data("b's".utf8), for: .projection(thread: 7))
    b.flush()
    #expect(a.data(for: .projection(thread: 7)) == Data("a's".utf8))
}

@Test func removingADaemonLeavesNothingOfItAndRefusesLateWrites() {
    let scratch = Scratch()
    let a = scratch.caches.open("a"), b = scratch.caches.open("b")
    a.store(Data("a's".utf8), for: .inventory)
    b.store(Data("b's".utf8), for: .inventory)
    a.flush()
    b.flush()
    a.store(Data("still pending".utf8), for: .places)

    a.destroy()
    // A reply that was on its way when the connection was removed.
    a.store(Data("late".utf8), for: .attention)
    a.flush()

    #expect(a.data(for: .inventory) == nil)
    #expect(scratch.caches.open("a").data(for: .inventory) == nil)
    #expect(scratch.files.count == 1)
    #expect(b.data(for: .inventory) == Data("b's".utf8))
}

@Test func aDirectoryWhoseDaemonIsGoneIsRemovedAtLaunch() {
    let scratch = Scratch()
    for id in ["kept", "gone"] {
        let cache = scratch.caches.open(id)
        cache.store(Data(id.utf8), for: .inventory)
        cache.flush()
    }
    scratch.caches.removeAll(except: ["kept"])
    #expect(scratch.caches.open("gone").data(for: .inventory) == nil)
    #expect(scratch.caches.open("kept").data(for: .inventory) != nil)
}

@Test func aCacheStaysWithinItsLimitsAndDropsTheOldestFirst() throws {
    let scratch = Scratch(limits: .init(entryBytes: 100, totalBytes: 250))
    let cache = scratch.caches.open("a")
    // Where the person was is the last thing to go, however old it is.
    cache.store(Data(count: 60), for: .places)
    cache.flush()
    for thread in 1...4 as ClosedRange<Int64> {
        cache.store(Data(count: 90), for: .projection(thread: thread))
        cache.flush()
        Thread.sleep(forTimeInterval: 0.02)
    }
    #expect(cache.data(for: .places) != nil)
    #expect(cache.data(for: .projection(thread: 1)) == nil)
    #expect(cache.data(for: .projection(thread: 4)) != nil)
    let bytes = try scratch.files.reduce(0) { try $0 + ($1.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0) }
    #expect(bytes <= 250)
}

@Test func anEntryThatOutgrowsTheLimitDoesNotLeaveAnOldOneBehind() {
    let scratch = Scratch(limits: .init(entryBytes: 100, totalBytes: 250))
    let cache = scratch.caches.open("a")
    cache.store(Data(count: 90), for: .projection(thread: 1))
    cache.flush()
    cache.store(Data(count: 101), for: .projection(thread: 1))
    cache.flush()
    #expect(cache.data(for: .projection(thread: 1)) == nil)
}

@Test func filesAreEncryptedWhileLockedLeftOutOfBackupsAndNamelessOnDisk() throws {
    #expect(DaemonCache.writingOptions.contains(.completeFileProtection))
    let scratch = Scratch()
    let cache = scratch.caches.open("a")
    cache.store(Data("x".utf8), for: .diff(workspace: 1, scope: "all", path: "src/secret_plan.rs"))
    cache.flush()
    #expect(try scratch.root.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup == true)
    #expect(scratch.files.count == 1)
    #expect(scratch.files.allSatisfy { !$0.path.contains("secret_plan") })
}

@Test func anotherDaemonAtTheSameAddressDoesNotInheritTheCache() {
    let scratch = Scratch()
    let cache = scratch.caches.open("a")
    #expect(cache.belongs(to: "daemon-1"))
    cache.store(Data("one".utf8), for: .inventory)
    #expect(cache.belongs(to: "daemon-1"))
    // One that predates self-ids says nothing either way.
    #expect(cache.belongs(to: nil))
    #expect(cache.data(for: .inventory) != nil)
    #expect(!cache.belongs(to: "daemon-2"))
    #expect(cache.data(for: .inventory) == nil)
    #expect(cache.belongs(to: "daemon-2"))
}
