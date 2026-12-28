import Foundation

/// What the card above the composer says about a chat that a usage limit
/// stopped or whose turn was cut off, and what it offers. The words are the
/// desktop's (`crates/rune-desktop/src/strings/usage_limit.rs`, `cut_off.rs`).
public struct ChatStopCard: Sendable, Equatable {
    public enum Action: Sendable, Equatable {
        case proceed
        case takeBack
        case resumeAll
    }

    public struct Offer: Sendable, Equatable, Identifiable {
        public let action: Action
        public let label: String
        /// The one thing to do, as opposed to something beside it.
        public let isMain: Bool
        public var id: String { label }
    }

    public let stopID: Int64
    public let isLimit: Bool
    public let title: String
    public let lines: [String]
    public let offers: [Offer]

    /// The card for chat `thread` among all the stops the daemon knows, or
    /// nil when neither a limit nor a cut-off stops it. `queued` counts the
    /// messages the person has waiting.
    public init?(
        thread: Int64, among stops: [ChatStop], queued: Int, now: Date = .now, calendar: Calendar = .current
    ) {
        let open = stops.filter { $0.clearedAt == nil }
        guard let stop = open.first(where: { $0.threadID == thread }) else { return nil }
        stopID = stop.id
        switch stop.cause {
        case .usageLimit:
            isLimit = true
            title = "\(Self.limitName(stop.window)) reached"
            let clock = LimitClock(now: now, calendar: calendar)
            lines = [clock.resets(stop.resetsAt), clock.next(stop, queued: queued)]
            offers = Self.limitOffers(stop, now: now)
        case .interrupted:
            isLimit = false
            title = "The agent was cut off"
            lines = [
                stop.continuing
                    ? "It is about to continue."
                    : stop.cutOffAgain
                        ? "It was cut off again soon after it was resumed."
                        : "It ended before it had finished its turn."
            ]
            let others = open.count {
                $0.threadID != thread && $0.cause == .interrupted && $0.canContinue && !$0.cutOffAgain
            }
            offers = Self.cutOffOffers(stop, others: others)
        case .spendCap, .signIn, .rateLimit, .unclear:
            return nil
        }
    }

    /// A daemon that does not send `continuesAt` yet still waits for the reset.
    private static func limitOffers(_ stop: ChatStop, now: Date) -> [Offer] {
        if stop.canContinue {
            let opens = (stop.continuesAt ?? stop.resetsAt).map { Date(timeIntervalSince1970: TimeInterval($0)) }
            let label = opens.map { $0 > now } ?? false ? "Continue after the reset" : "Continue now"
            return [Offer(action: .proceed, label: label, isMain: true)]
        }
        guard stop.continuing else { return [] }
        return [Offer(action: .takeBack, label: "Don't continue", isMain: false)]
    }

    private static func cutOffOffers(_ stop: ChatStop, others: Int) -> [Offer] {
        guard stop.canContinue else { return [] }
        let resume = Offer(action: .proceed, label: "Resume", isMain: true)
        // Resuming all leaves this chat out when it was cut off again so soon.
        guard others > 0, !stop.cutOffAgain else { return [resume] }
        return [resume, Offer(action: .resumeAll, label: "Resume all \(others + 1)", isMain: false)]
    }

    private static func limitName(_ window: String?) -> String {
        switch window {
        case "five_hour": "5-hour usage limit"
        case "seven_day": "Weekly usage limit"
        case "seven_day_opus": "Weekly Opus usage limit"
        case "seven_day_sonnet": "Weekly Sonnet usage limit"
        default: "Usage limit"
        }
    }
}

/// Tells times the way a person would, from where they are.
private struct LimitClock {
    /// The pause the daemon makes after a reset, and a little more.
    static let soon: TimeInterval = 120
    let now: Date
    let calendar: Calendar

    func resets(_ at: Int64?) -> String {
        guard let at = at.map(Self.date) else { return "When it resets is not known." }
        return "\(at <= now ? "It reset" : "Resets") \(moment(at))."
    }

    func next(_ stop: ChatStop, queued: Int) -> String {
        let unfinished = "The agent did not finish its last turn."
        let waiting = queued == 1 ? "1 queued message is waiting" : "\(queued) queued messages are waiting"
        let they = queued == 1 ? "It is sent" : "They are sent"
        guard let sendsAt = stop.sendsAt else {
            return queued == 0 ? unfinished : "\(waiting). \(they) when you continue or send another."
        }
        let time = when(Self.date(sendsAt), resets: stop.resetsAt.map(Self.date))
        guard stop.continuing else { return queued == 0 ? unfinished : "\(waiting). \(they) \(time)." }
        switch queued {
        case 0: return "The agent continues \(time)."
        case 1: return "The agent continues \(time). Then your queued message is sent."
        default: return "The agent continues \(time). Then your \(queued) queued messages are sent."
        }
    }

    /// A limit that another chat ran into can last longer than the one on the
    /// card, so a later time is told in full.
    private func when(_ at: Date, resets: Date?) -> String {
        let reset = resets ?? at
        if at > max(reset, now).addingTimeInterval(Self.soon) {
            return "\(moment(at)), because another limit of this account is used up"
        }
        return reset <= now ? "shortly" : "about a minute after the reset"
    }

    /// `today at 3:40 PM`.
    private func moment(_ at: Date) -> String {
        let time = text(at, date: false)
        let days = calendar.dateComponents(
            [.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: at)).day
        switch days {
        case 0: return "today at \(time)"
        case 1: return "tomorrow at \(time)"
        case -1: return "yesterday at \(time)"
        default: return "on \(text(at, date: true)) at \(time)"
        }
    }

    private func text(_ at: Date, date: Bool) -> String {
        var style = date
            ? Date.FormatStyle.dateTime.month(.wide).day()
            : Date.FormatStyle(date: .omitted, time: .shortened)
        style.calendar = calendar
        style.timeZone = calendar.timeZone
        style.locale = calendar.locale ?? .current
        return at.formatted(style)
    }

    private static func date(_ seconds: Int64) -> Date { Date(timeIntervalSince1970: TimeInterval(seconds)) }
}
