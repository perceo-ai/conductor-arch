import Testing

@testable import ArchcarKit

@Test func splitsProseCodeAndLists() {
    let blocks = MarkdownBlock.parse("""
        Found **it**.
        Second line.

        ## The fix
        ```ts
        const a = 1;

          return a;
        ```
        - one
          wrapped
          - nested
        2. two
        """)
    #expect(blocks == [
        .paragraph("Found **it**.\nSecond line."),
        .heading(level: 2, text: "The fix"),
        .code(language: "ts", text: "const a = 1;\n\n  return a;"),
        .listItem(marker: "•", depth: 0, text: "one\nwrapped"),
        .listItem(marker: "•", depth: 1, text: "nested"),
        .listItem(marker: "2.", depth: 0, text: "two"),
    ])
}

@Test func unterminatedFenceKeepsItsCode() {
    #expect(MarkdownBlock.parse("```\nlet x = 1") == [.code(language: "", text: "let x = 1")])
}

@Test func markdownLookalikesStayProse() {
    // A pull request number, a flag, and a one-line code span.
    #expect(MarkdownBlock.parse("#311 is open") == [.paragraph("#311 is open")])
    #expect(MarkdownBlock.parse("--force is off") == [.paragraph("--force is off")])
    #expect(MarkdownBlock.parse("```ls```") == [.paragraph("```ls```")])
    #expect(MarkdownBlock.parse("2026. was fine") == [.paragraph("2026. was fine")])
}

@Test func quotesTablesRulesAndTasks() {
    let blocks = MarkdownBlock.parse("""
        > careful
        > here

        | a | b |
        | - | - |
        ---
        - [x] done
        - [ ] open
        """)
    #expect(blocks == [
        .quote("careful\nhere"),
        .table("| a | b |\n| - | - |"),
        .rule,
        .listItem(marker: "☑", depth: 0, text: "done"),
        .listItem(marker: "☐", depth: 0, text: "open"),
    ])
}

@Test func emptySourceHasNoBlocks() {
    #expect(MarkdownBlock.parse(" \n\n").isEmpty)
}
