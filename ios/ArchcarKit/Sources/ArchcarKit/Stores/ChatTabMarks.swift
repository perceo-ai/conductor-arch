import Foundation

/// What a chat's tab says about it beyond its name.
public enum ChatTabMark: String, Sendable, Equatable {
    case none
    /// The agent is producing output.
    case working
    /// The agent asked something and waits for the answer.
    case needsInput
    /// A turn ended that nobody has looked at yet.
    case finished

    /// The desktop's words for it, or nil when there is nothing to say.
    public var label: String? {
        switch self {
        case .none: nil
        case .working: "Working"
        case .needsInput: "Needs your answer"
        case .finished: "Finished"
        }
    }

    /// What the tab draws beside its title. Working is drawn, not only
    /// spoken: someone watching several chats has to see which agent is busy.
    public var indicator: ChatTabIndicator {
        switch self {
        case .none: .none
        case .working: .spinner
        case .needsInput: .dot(.warning)
        case .finished: .dot(.quiet)
        }
    }
}

/// The mark drawn in a chat's tab.
public enum ChatTabIndicator: Sendable, Equatable {
    public enum Tone: Sendable, Equatable {
        /// A question waiting, in the warning colour.
        case warning
        /// Unseen work, faint.
        case quiet
    }

    case none
    case spinner
    case dot(Tone)
}

/// What is known about each chat of a workspace while its tabs are on
/// screen. The rule and its edge cases are the desktop's
/// (`crates/rune-desktop/src/domain/chat/tab.rs`, `domain/chat/busy.rs`).
///
/// "Finished" is not something the daemon says. It is noticed here, when a
/// chat that was seen working is next seen idle.
public struct ChatTabMarks: Sendable, Equatable {
    private var busy: Set<Int64> = []
    private var needsInput: Set<Int64> = []
    private var unseen: Set<Int64> = []
    /// Chats read at least once. The first reading is only a baseline: a
    /// chat found idle did not just finish.
    private var read: Set<Int64> = []

    public init() {}

    /// Whether this chat has had a reading yet.
    public func hasReading(for thread: Int64) -> Bool { read.contains(thread) }

    /// Records whether the chat's agent is working. `showing` is whether the
    /// chat is the one on screen, which is never left marked as unseen.
    public mutating func note(thread: Int64, busy isBusy: Bool, showing: Bool) {
        let wasBusy = busy.contains(thread)
        let hadReading = read.contains(thread)
        read.insert(thread)
        if isBusy {
            busy.insert(thread)
            // Working again: whatever finished before is no longer the news.
            unseen.remove(thread)
        } else {
            busy.remove(thread)
            if hadReading && wasBusy && !showing { unseen.insert(thread) }
        }
    }

    public mutating func setNeedsInput(_ needs: Bool, thread: Int64) {
        if needs { needsInput.insert(thread) } else { needsInput.remove(thread) }
    }

    /// The chat came on screen: the person has seen what finished.
    public mutating func show(thread: Int64) {
        unseen.remove(thread)
    }

    /// The chat is gone, closed or archived.
    public mutating func forget(thread: Int64) {
        busy.remove(thread)
        needsInput.remove(thread)
        unseen.remove(thread)
        read.remove(thread)
    }

    /// The one mark the tab carries. A question outranks everything: the
    /// agent is stopped until someone answers. The chat on show is marked
    /// only while it works, since the person is already looking at the rest.
    public func mark(for thread: Int64, showing: Bool) -> ChatTabMark {
        if needsInput.contains(thread) { return showing ? .none : .needsInput }
        if busy.contains(thread) { return .working }
        if unseen.contains(thread) && !showing { return .finished }
        return .none
    }
}
