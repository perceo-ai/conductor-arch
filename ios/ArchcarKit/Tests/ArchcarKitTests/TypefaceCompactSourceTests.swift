import Foundation
import Testing

@testable import ArchcarKit

private var repoRoot: URL {
    URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()  // ArchcarKitTests
        .deletingLastPathComponent()  // Tests
        .deletingLastPathComponent()  // ArchcarKit
        .deletingLastPathComponent()  // ios
        .deletingLastPathComponent()  // repository root
}

/// The body of a function, from its signature's opening brace to the brace
/// that closes it.
private func functionBody(after signature: String, in source: String) -> String? {
    guard let start = source.range(of: signature) else { return nil }
    var depth = 1
    var body = ""
    for character in source[start.upperBound...] {
        if character == "{" { depth += 1 }
        if character == "}" {
            depth -= 1
            if depth == 0 { break }
        }
        body.append(character)
    }
    return depth == 0 ? body : nil
}

/// PR #514's defect lived in `Typeface.compact(_:)`, in the Archductor app
/// target. No test target can import it: ArchcarKitTests is a separate
/// package, and `ArchductorUITests` needs a simulator the iOS lane does not
/// run. So this pins the one line that regressed by reading the source, the
/// way `AgentModelsTests` reads the desktop's model table.
@Test func typefaceCompactScalesItsOwnPoints() throws {
    let source = try String(
        contentsOf: repoRoot.appendingPathComponent(
            "ios/Archductor/Views/Theme/DesignSystem.swift"), encoding: .utf8)

    let compactBody = try #require(
        functionBody(after: "static func compact(_ style: TextStyleToken) -> Font {", in: source))
    let fontBody = try #require(
        functionBody(after: "static func font(_ style: TextStyleToken) -> Font {", in: source))

    // The extraction itself, so nothing below can pass or fail vacuously.
    #expect(compactBody.contains("fontFromScaledPoints"))

    // `compact` scales the desktop's own size from `style.compactPoints`,
    // exactly once, and nothing else.
    #expect(compactBody.contains("compactScaledPoints"))
    #expect(!compactBody.contains("uiSize"))

    // Every style draws compact now: `font` routes through the single
    // shared `compact(_:)` path instead of scaling anything itself, so
    // compact text is never scaled twice.
    #expect(fontBody.contains("compact(style)"))
    #expect(!fontBody.contains("fontFromScaledPoints"))
    #expect(!fontBody.contains("uiSize"))
}
