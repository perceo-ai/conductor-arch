import Foundation
import Testing

@testable import ArchcarKit

/// 2025-12-22 10:40 UTC.
private let now: Int64 = 1_766_400_000
private let hour: Int64 = 3_600

private func stop(_ fields: String, id: Int64 = 1, thread: Int64 = 7, cause: String = "usage_limit") throws -> ChatStop {
    let extra = fields.isEmpty ? "" : ",\(fields)"
    let json = """
        {"id":\(id),"thread_id":\(thread),"workspace":"w","chat_title":"Fix auth","provider":"claude",\
        "cause":"\(cause)","stopped_at":\(now),"shapes":[]\(extra)}
        """
    return try JSONDecoder().decode(ChatStop.self, from: Data(json.utf8))
}

private func utc(offset: Int = 0) throws -> Calendar {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = try #require(TimeZone(secondsFromGMT: offset))
    calendar.locale = Locale(identifier: "en_US")
    return calendar
}

private func card(_ stops: [ChatStop], queued: Int = 0, offset: Int = 0) throws -> ChatStopCard? {
    ChatStopCard(
        thread: 7, among: stops, queued: queued, now: Date(timeIntervalSince1970: TimeInterval(now)),
        calendar: try utc(offset: offset))
}

/// Without the narrow space that newer systems put before AM and PM.
private func plain(_ lines: [String]) -> [String] {
    lines.map { $0.replacingOccurrences(of: "\u{202F}", with: " ") }
}

@Test func aLimitSaysWhichWhenAndWhatWaits() throws {
    let held = try stop(
        #""window":"five_hour","resets_at":\#(now + hour),"sends_at":\#(now + hour + 60),"holds_queue":true,"can_continue":true,"continues_at":\#(now + hour + 60)"#)
    let shown = try #require(try card([held], queued: 2))
    #expect(shown.title == "5-hour usage limit reached")
    #expect(plain(shown.lines) == [
        "Resets today at 11:40 AM.",
        "2 queued messages are waiting. They are sent about a minute after the reset."
    ])
    #expect(shown.offers.map(\.label) == ["Continue after the reset"])
    #expect(shown.offers.map(\.action) == [.proceed])
}

@Test func aResetIsToldInTheReadersOwnTime() throws {
    func resets(_ at: Int64, offset: Int = 0) throws -> String? {
        let shown = try card([try stop(#""resets_at":\#(at)"#)], offset: offset)
        return plain(shown?.lines ?? []).first
    }
    // Past midnight there, though not in UTC.
    #expect(try resets(now + 5 * hour, offset: 9 * 3_600) == "Resets tomorrow at 12:40 AM.")
    #expect(try resets(now + 72 * hour) == "Resets on December 25 at 10:40 AM.")
    #expect(try resets(now - hour) == "It reset today at 9:40 AM.")
    #expect(try resets(now - 11 * hour) == "It reset yesterday at 11:40 PM.")
    #expect(try card([try stop("")])?.lines.first == "When it resets is not known.")
}

@Test func anAcceptedOfferCanBeTakenBack() throws {
    let accepted = try stop(
        #""resets_at":\#(now + hour),"sends_at":\#(now + hour + 60),"continuing":true"#)
    let shown = try #require(try card([accepted], queued: 1))
    #expect(shown.lines.last
        == "The agent continues about a minute after the reset. Then your queued message is sent.")
    #expect(shown.offers.map(\.action) == [.takeBack])
    #expect(shown.offers.map(\.label) == ["Don't continue"])
}

@Test func aLongerLimitOfTheAccountIsToldInFull() throws {
    let held = try stop(#""resets_at":\#(now + hour),"sends_at":\#(now + 3 * hour)"#)
    let shown = try #require(try card([held], queued: 1))
    #expect(plain(shown.lines).last
        == "1 queued message is waiting. It is sent today at 1:40 PM, because another limit of this account is used up.")
}

@Test func afterTheResetTheOfferIsToContinueNow() throws {
    let shown = try #require(try card([try stop(#""resets_at":\#(now - hour),"can_continue":true"#)]))
    #expect(shown.offers.map(\.label) == ["Continue now"])
    #expect(shown.lines.last == "The agent did not finish its last turn.")
}

@Test func aDaemonThatDoesNotSayWhenItContinuesStillWaitsForTheReset() throws {
    func label(_ fields: String) throws -> String? {
        try card([try stop(#""can_continue":true\#(fields)"#)])?.offers.first?.label
    }
    #expect(try label(#","resets_at":\#(now + hour)"#) == "Continue after the reset")
    #expect(try label(#","resets_at":\#(now)"#) == "Continue now")
    #expect(try label("") == "Continue now")
    // What the daemon says goes before the reset, and stops counting once past.
    #expect(try label(#","resets_at":\#(now - 5),"continues_at":\#(now + 55)"#) == "Continue after the reset")
    #expect(try label(#","resets_at":\#(now - hour),"continues_at":\#(now - 55)"#) == "Continue now")
}

@Test func aChatCutOffOffersToResumeItAndTheOthers() throws {
    let cut = { (id: Int64, thread: Int64, more: String) in
        try stop(#""can_continue":true\#(more)"#, id: id, thread: thread, cause: "interrupted")
    }
    let alone = try #require(try card([try cut(1, 7, "")]))
    #expect(alone.offers.map(\.label) == ["Resume"])

    // One cut off again is left out of the count, as is one that went on.
    let others = [
        try cut(2, 8, ""), try cut(3, 9, #","cut_off_again":true"#), try cut(4, 10, #","cleared_at":5"#)
    ]
    let both = try #require(try card([try cut(1, 7, "")] + others))
    #expect(both.offers.map(\.label) == ["Resume", "Resume all 2"])
    #expect(both.offers.map(\.action) == [.proceed, .resumeAll])

    let again = try #require(try card([try cut(1, 7, #","cut_off_again":true"#)] + others))
    #expect(again.lines == ["It was cut off again soon after it was resumed."])
    #expect(again.offers.map(\.label) == ["Resume"])
}

@Test func otherChatsAndOtherCausesHaveNoCard() throws {
    #expect(try card([try stop("", thread: 8)]) == nil)
    #expect(try card([try stop(#""cleared_at":5"#)]) == nil)
    #expect(try card([try stop("", cause: "sign_in")]) == nil)
}

@Test func aCauseThisAppDoesNotKnowIsUnclear() throws {
    #expect(try stop("", cause: "something_new").cause == .unclear)
}

@Test func aStoppedChatIsMarkedWithWhy() throws {
    var marks = ChatTabMarks()
    marks.setStops([try stop("")])
    #expect(marks.mark(for: 7, showing: false) == .stopped(.usageLimit))
    #expect(marks.mark(for: 7, showing: false).label == "Usage limit reached")
    #expect(marks.mark(for: 7, showing: true) == .none)
    marks.note(thread: 7, busy: true, showing: false)
    #expect(marks.mark(for: 7, showing: false) == .working)
    marks.note(thread: 7, busy: false, showing: false)
    // Why it stopped is the news, not that its turn ended.
    #expect(marks.mark(for: 7, showing: false) == .stopped(.usageLimit))

    marks.setStops([try stop(#""continuing":true"#)])
    #expect(marks.mark(for: 7, showing: false) == .finished)
}

@Test func theAcceptedOfferIsNotAMessageOfThePersons() throws {
    func queued(_ text: String) throws -> QueuedChatInput {
        try JSONDecoder().decode(
            QueuedChatInput.self,
            from: Data("""
            {"id":1,"thread_id":7,"input":"\(text)","kind":"user","session_kind":"codex",\
            "created_at":"1","updated_at":"1"}
            """.utf8))
    }
    #expect(try queued("Your last turn was stopped before it finished. Continue where you left off.").isContinue)
    #expect(try !queued("Continue").isContinue)
}

// --- The store -----------------------------------------------------------------

private func payload(_ line: String) -> [String: Any]? {
    let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
    return object?["payload"] as? [String: Any]
}

/// A daemon with chat 7 at a limit, until it is told to continue it.
private final class LimitedDaemon: @unchecked Sendable {
    private let lock = NSLock()
    private var continuing = false
    let refuses: Bool
    let knowsStops: Bool

    init(refuses: Bool = false, knowsStops: Bool = true) {
        self.refuses = refuses
        self.knowsStops = knowsStops
    }

    func reply(to line: String) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
              let id = object["id"] as? String, let payload = object["payload"] as? [String: Any],
              let type = payload["type"] as? String else { return nil }
        let body: String
        switch type {
        case "list_repositories":
            body = #""type":"repositories","repositories":[]"#
        case "list_chat_threads":
            body = #""type":"chat_threads","workspace":"w","threads":[{"id":7,"provider":"claude","title":"Seven","status":"open","updated_at":"20"}]"#
        case "get_chat_projection": body = #""type":"chat_projection","thread_id":7,"items":[]"#
        case "list_queued_chat_inputs": body = #""type":"queued_chat_inputs","thread_id":7,"inputs":[]"#
        case "get_chat_plan": body = #""type":"chat_plan","thread_id":7,"plan_mode":false"#
        case "list_provider_interactions": body = #""type":"provider_interactions","interactions":[]"#
        case "list_chat_stops":
            body = knowsStops ? stops : #""type":"error","message":"unknown request""#
        case "continue_chat", "resume_interrupted_chats":
            if refuses {
                body = #""type":"error","message":"the chat has stopped anew""#
            } else {
                lock.withLock { continuing = payload["cancel"] as? Bool != true }
                body = stops
            }
        default: return nil
        }
        return #"{"id":"\#(id)","payload":{\#(body)}}"#
    }

    private var stops: String {
        let on = lock.withLock { continuing }
        return #""type":"chat_stops","stops":[{"id":4,"thread_id":7,"cause":"usage_limit","stopped_at":1,"continuing":\#(on),"can_continue":\#(!on)}]"#
    }
}

@MainActor
private func open(_ limited: LimitedDaemon) async throws -> (MockDaemon, DaemonSession, ChatStore) {
    let daemon = try await MockDaemon()
    await daemon.respond(to: { limited.reply(to: $0) })
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ChatStore(session: session, workspace: "w")
    await store.refreshThreads()
    await store.select(threadID: 7)
    return (daemon, session, store)
}

@MainActor
@Test func continuingAndTakingItBackNamesTheStopOnTheCard() async throws {
    let (daemon, session, store) = try await open(LimitedDaemon())
    let offered = try #require(store.stopCard())
    #expect(offered.offers.map(\.action) == [.proceed])

    await store.answer(offered, with: .proceed)
    let accepted = try #require(store.stopCard())
    #expect(accepted.offers.map(\.action) == [.takeBack])

    await store.answer(accepted, with: .takeBack)
    #expect(store.stopCard()?.offers.map(\.action) == [.proceed])

    let sent = await daemon.receivedLines.compactMap(payload).filter { $0["type"] as? String == "continue_chat" }
    #expect(sent.map { $0["stop_id"] as? Int } == [4, 4])
    #expect(sent.map { $0["thread_id"] as? Int } == [7, 7])
    #expect(sent.map { $0["cancel"] as? Bool } == [false, true])
    #expect(!store.isAnsweringStop)

    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func aRefusedAnswerSaysWhyAndKeepsTheOffer() async throws {
    let (daemon, session, store) = try await open(LimitedDaemon(refuses: true))
    let offered = try #require(store.stopCard())
    await store.answer(offered, with: .proceed)
    #expect(store.composerError != nil)
    #expect(!store.isStale)
    #expect(store.stopCard()?.offers.map(\.action) == [.proceed])

    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func aDaemonTooOldToKnowStopsLeavesTheChatAsItIs() async throws {
    let (daemon, session, store) = try await open(LimitedDaemon(knowsStops: false))
    #expect(store.stopCard() == nil)
    #expect(!store.isStale)
    #expect(store.composerError == nil)

    await session.disconnect()
    await daemon.stop()
}
