import Testing

@testable import ArchcarKit

// The desktop's rule (`domain/chat/tab.rs`) and its busy-to-idle edge.

@Test func aQuestionOutranksWorkingAndIsNotPointedOutOnTheChatOnShow() {
    var marks = ChatTabMarks()
    marks.note(thread: 1, busy: true, showing: false)
    marks.setNeedsInput(true, thread: 1)
    #expect(marks.mark(for: 1, showing: false) == .needsInput)
    #expect(marks.mark(for: 1, showing: true) == .none)
    marks.setNeedsInput(false, thread: 1)
    #expect(marks.mark(for: 1, showing: false) == .working)
}

@Test func theChatOnShowIsMarkedOnlyWhileItWorks() {
    var marks = ChatTabMarks()
    marks.note(thread: 1, busy: true, showing: true)
    #expect(marks.mark(for: 1, showing: true) == .working)
    marks.note(thread: 1, busy: false, showing: true)
    #expect(marks.mark(for: 1, showing: true) == .none)
    // Nor is it left as unseen for when the person looks away.
    #expect(marks.mark(for: 1, showing: false) == .none)
}

@Test func finishedIsABusyToIdleEdgeNobodyHasLookedAt() {
    var marks = ChatTabMarks()
    // The first reading is a baseline: found idle is not "just finished".
    marks.note(thread: 1, busy: false, showing: false)
    #expect(marks.mark(for: 1, showing: false) == .none)

    marks.note(thread: 1, busy: true, showing: false)
    #expect(marks.mark(for: 1, showing: false) == .working)
    marks.note(thread: 1, busy: false, showing: false)
    #expect(marks.mark(for: 1, showing: false) == .finished)

    marks.show(thread: 1)
    #expect(marks.mark(for: 1, showing: false) == .none)
}

@Test func workingAgainHidesWhatFinishedBefore() {
    var marks = ChatTabMarks()
    marks.note(thread: 1, busy: true, showing: false)
    marks.note(thread: 1, busy: false, showing: false)
    marks.note(thread: 1, busy: true, showing: false)
    #expect(marks.mark(for: 1, showing: false) == .working)
    marks.note(thread: 1, busy: false, showing: false)
    #expect(marks.mark(for: 1, showing: false) == .finished)
}

@Test func aForgottenChatCarriesNothing() {
    var marks = ChatTabMarks()
    marks.note(thread: 1, busy: true, showing: false)
    marks.setNeedsInput(true, thread: 1)
    marks.forget(thread: 1)
    #expect(marks.mark(for: 1, showing: false) == .none)
    #expect(!marks.hasReading(for: 1))
}

@Test func marksAreSpokenInTheDesktopsWords() {
    #expect(ChatTabMark.none.label == nil)
    #expect(ChatTabMark.working.label == "Working")
    #expect(ChatTabMark.needsInput.label == "Needs your answer")
    #expect(ChatTabMark.finished.label == "Finished")
}
