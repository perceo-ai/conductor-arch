import XCTest

/// How the tests reach things in the shell. These helpers assume the split
/// (landscape) layout, where the sidebar sits beside the pane: `openWorkspace`
/// and friends tap sidebar rows directly and do not handle the stacked
/// (portrait) layout, where the sidebar can be hidden behind "Show sidebar".
extension XCUIApplication {
    /// Opens Settings and its form for adding a machine.
    func startAddingMachine() {
        let settings = buttons["Settings"].firstMatch
        XCTAssertTrue(settings.waitForExistence(timeout: 20))
        settings.tap()
        let add = buttons["Add machine…"].firstMatch
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        add.tap()
    }

    /// A workspace's row in the sidebar, by its stored name.
    func workspaceRow(_ name: String) -> XCUIElement {
        buttons["workspace-\(name)"].firstMatch
    }

    /// Opens a workspace from the sidebar. The row may be below the fold of
    /// a phone on its side. Just below, the tap scrolls to it; further down
    /// the sidebar has not built it yet, so the sidebar is dragged up until
    /// it has.
    func openWorkspace(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
        let row = workspaceRow(name)
        var drags = 0
        while !row.waitForExistence(timeout: drags == 0 ? 20 : 2), drags < 6 {
            coordinate(withNormalizedOffset: CGVector(dx: 0.15, dy: 0.8))
                .press(forDuration: 0.05, thenDragTo: coordinate(withNormalizedOffset: CGVector(dx: 0.15, dy: 0.35)))
            drags += 1
        }
        XCTAssertTrue(row.exists, file: file, line: line)
        row.tap()
    }

    /// Shows one of the workspace's side panels, swapping the chat away for
    /// it first if the chat is what is on show.
    func openSidePanel(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
        let expand = buttons["Expand side panel"]
        if expand.waitForExistence(timeout: 5) { expand.tap() }
        let tab = buttons[name].firstMatch
        XCTAssertTrue(tab.waitForExistence(timeout: 10), file: file, line: line)
        tab.tap()
    }

    /// Back to the chats from a side panel.
    func showChats() {
        let collapse = buttons["Collapse side panel"]
        if collapse.exists { collapse.tap() }
    }

    /// Brings one of the open workspace's chats to the front by its tab.
    func openChat(titled title: String, file: StaticString = #filePath, line: UInt = #line) {
        let tab = buttons[title].firstMatch
        XCTAssertTrue(tab.waitForExistence(timeout: 15), "no tab for \(title)", file: file, line: line)
        tab.tap()
    }

    /// Types into a field once it really has the keyboard. In landscape the
    /// keyboard for one field can cover the next, so a tap on that one lands
    /// on a key; the keyboard is put away and the tap made again.
    func enter(_ text: String, into field: XCUIElement) {
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        for _ in 0..<3 {
            field.tap()
            Thread.sleep(forTimeInterval: 0.6)
            if (field.value(forKey: "hasKeyboardFocus") as? Bool) == true { break }
            let dismiss = buttons["dismiss-keyboard"]
            if dismiss.exists { dismiss.tap() }
        }
        field.typeText(text)
    }
}
