import Testing

@testable import ArchcarKit

/// How wide a block of code is drawn, so its long lines scroll instead of
/// wrapping at whichever width the first few happened to have.
struct CodeColumnsTests {
    @Test func theLongestLineDecides() {
        #expect(CodeColumns.widest(in: ["ab", "abcdef", "abc"]) == 6)
        #expect(CodeColumns.widest(in: [String]()) == 0)
    }

    @Test func aTabReachesTheNextStop() {
        #expect(CodeColumns.count("\tx") == 9)
        #expect(CodeColumns.count("ab\tx") == 9)
    }

    @Test func charactersOutsideASCIIAreTwoColumns() {
        #expect(CodeColumns.count("日本") == 4)
    }

    /// A minified file is one enormous line; past the cap it wraps.
    @Test func aMinifiedLineIsCapped() {
        #expect(CodeColumns.widest(in: [String(repeating: "x", count: 90_000)]) == CodeColumns.limit)
    }
}
