import XCTest

/// How the tests reach things in the shell: the sidebar is always on screen,
/// so there is no tab to switch to first.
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
    /// a phone on its side; the tap scrolls to it.
    func openWorkspace(_ name: String, file: StaticString = #filePath, line: UInt = #line) {
        let row = workspaceRow(name)
        XCTAssertTrue(row.waitForExistence(timeout: 20), file: file, line: line)
        row.tap()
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
