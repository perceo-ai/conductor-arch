import Foundation

/// Why a chat's agent stopped. Mirrors `TurnStopCause`.
public enum ChatStopCause: String, Decodable, Sendable, Hashable {
    /// A plan window is used up. It opens again by itself.
    case usageLimit = "usage_limit"
    /// Credits or a spending limit ran out. Waiting does not help.
    case spendCap = "spend_cap"
    /// The provider no longer accepts this sign-in.
    case signIn = "sign_in"
    case rateLimit = "rate_limit"
    /// The agent or the daemon ended in the middle of the turn.
    case interrupted
    case unclear

    /// A cause a newer daemon knows and this app does not reads as unclear.
    public init(from decoder: Decoder) throws {
        let raw = try decoder.singleValueContainer().decode(String.self)
        self = ChatStopCause(rawValue: raw) ?? .unclear
    }

    /// The desktop's words for a chat that stopped this way.
    public var label: String {
        switch self {
        case .usageLimit: "Usage limit reached"
        case .spendCap: "Out of credits"
        case .signIn: "Signed out"
        case .rateLimit: "Too many requests"
        case .interrupted: "Cut off"
        case .unclear: "Stopped"
        }
    }
}

/// A chat that stopped before its agent had finished. Mirrors `ChatStop`; the
/// times are epoch seconds.
public struct ChatStop: Decodable, Sendable, Identifiable, Hashable {
    public let id: Int64
    public let threadID: Int64
    public let cause: ChatStopCause
    /// Which limit, such as `five_hour`.
    public let window: String?
    public let resetsAt: Int64?
    /// When the chat went on; nil while it is stopped.
    public let clearedAt: Int64?
    /// When what waits in the queue goes out by itself, if it does.
    public let sendsAt: Int64?
    /// The person accepted the offer to continue, and it has not happened yet.
    public let continuing: Bool
    /// Whether to offer continuing now.
    public let canContinue: Bool
    /// When the chat would continue if the person said so now; nil when it
    /// would at once.
    public let continuesAt: Int64?
    /// Cut off soon after it was resumed. Resuming all chats leaves it out.
    public let cutOffAgain: Bool

    private enum CodingKeys: String, CodingKey {
        case id, cause, window, continuing
        case threadID = "thread_id"
        case resetsAt = "resets_at"
        case clearedAt = "cleared_at"
        case sendsAt = "sends_at"
        case canContinue = "can_continue"
        case continuesAt = "continues_at"
        case cutOffAgain = "cut_off_again"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int64.self, forKey: .id)
        threadID = try c.decode(Int64.self, forKey: .threadID)
        cause = try c.decode(ChatStopCause.self, forKey: .cause)
        window = try c.decodeIfPresent(String.self, forKey: .window)
        resetsAt = try c.decodeIfPresent(Int64.self, forKey: .resetsAt)
        clearedAt = try c.decodeIfPresent(Int64.self, forKey: .clearedAt)
        sendsAt = try c.decodeIfPresent(Int64.self, forKey: .sendsAt)
        continuing = try c.decodeIfPresent(Bool.self, forKey: .continuing) ?? false
        canContinue = try c.decodeIfPresent(Bool.self, forKey: .canContinue) ?? false
        continuesAt = try c.decodeIfPresent(Int64.self, forKey: .continuesAt)
        cutOffAgain = try c.decodeIfPresent(Bool.self, forKey: .cutOffAgain) ?? false
    }

    /// Whether only a person will make the chat go on.
    public var waitsForPerson: Bool { clearedAt == nil && !continuing }
}

public struct ListChatStopsRequest: ArchcarRequestBody {
    public static let typeName = "list_chat_stops"
    public init() {}
}

/// Accepts the offer to continue a stopped chat, or takes that back.
public struct ContinueChatRequest: ArchcarRequestBody {
    public static let typeName = "continue_chat"
    public let threadID: Int64
    /// The stop the offer was read from: the daemon leaves a chat alone that
    /// has stopped anew since.
    public let stopID: Int64
    public let cancel: Bool

    public init(threadID: Int64, stopID: Int64, cancel: Bool = false) {
        self.threadID = threadID
        self.stopID = stopID
        self.cancel = cancel
    }

    private enum CodingKeys: String, CodingKey {
        case cancel
        case threadID = "thread_id"
        case stopID = "stop_id"
    }
}

/// Continues every chat whose turn was cut off.
public struct ResumeInterruptedChatsRequest: ArchcarRequestBody {
    public static let typeName = "resume_interrupted_chats"
    public init() {}
}

/// Whether chats that a usage limit stops continue after the reset unasked.
public struct GetAlwaysContinueRequest: ArchcarRequestBody {
    public static let typeName = "get_always_continue"
    public init() {}
}

public struct SetAlwaysContinueRequest: ArchcarRequestBody {
    public static let typeName = "set_always_continue"
    public let enabled: Bool
    public init(enabled: Bool) { self.enabled = enabled }
}
