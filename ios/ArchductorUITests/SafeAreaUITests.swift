import XCTest

/// Where each section sits against the screen's edges, its bars and the
/// keyboard, against a live daemon. Skipped unless pointed at one, the same
/// contract as `LiveDaemonUITests`.
///
/// The workspace needs a changed `main.rs` whose diff is a few lines long.
final class SafeAreaUITests: XCTestCase {
    private var app: XCUIApplication!

    override func tearDown() {
        // The other suites reach the sidebar without opening it first.
        XCUIDevice.shared.orientation = .landscapeLeft
        super.tearDown()
    }

    /// Opens the workspace in `orientation`, pairing first if this simulator
    /// has not met the daemon.
    private func openWorkspace(_ orientation: UIDeviceOrientation) throws {
        let environment = ProcessInfo.processInfo.environment
        guard let address = environment["ARCHDUCTOR_UITEST_ADDRESS"],
              let token = environment["ARCHDUCTOR_UITEST_TOKEN"],
              let workspace = environment["ARCHDUCTOR_UITEST_WORKSPACE"]
        else { throw XCTSkip("No live daemon configured for this run.") }

        XCUIDevice.shared.orientation = orientation
        app = XCUIApplication()
        app.launch()
        // Upright, the app reopens where it was left, over the sidebar.
        let sidebar = app.buttons["Show sidebar"]
        if sidebar.waitForExistence(timeout: 5) { sidebar.tap() }
        if !app.workspaceRow(workspace).waitForExistence(timeout: 8) {
            app.startAddingMachine()
            app.enter(address, into: app.textFields["Address (host or host:port)"])
            app.enter(token, into: app.textFields["Token"])
            app.buttons["dismiss-keyboard"].tap()
            app.buttons["Save"].tap()
            let toggle = app.buttons["Show sidebar"]
            if toggle.waitForExistence(timeout: 5) { toggle.tap() }
        }
        app.openWorkspace(workspace)
        XCTAssertTrue(app.buttons["Expand side panel"].waitForExistence(timeout: 10))
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func openPanel(_ name: String) {
        let expand = app.buttons["Expand side panel"]
        if expand.exists { expand.tap() }
        let tab = app.buttons[name].firstMatch
        XCTAssertTrue(tab.waitForExistence(timeout: 10))
        // The strip scrolls; its last tabs start off a portrait screen.
        let screen = app.windows.firstMatch.frame
        if tab.frame.maxX > screen.maxX { app.buttons["Checks"].firstMatch.swipeLeft() }
        tab.tap()
    }

    // MARK: Keyboard

    /// The chat stays alive behind the side panel, so its keyboard used to
    /// stay too, over the bottom half of a list with nothing to type into.
    func testKeyboardDoesNotFollowFromTheChatIntoChanges() throws {
        try openWorkspace(.portrait)
        app.textFields["chat-composer"].tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))

        app.buttons["Expand side panel"].tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 3), "the keyboard covers Changes")
        attach("changes-after-typing")
    }

    func testKeyboardDoesNotFollowFromASectionIntoTheChat() throws {
        try openWorkspace(.portrait)
        openPanel("Todos")
        app.textFields["Add a todo"].tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))

        app.buttons["Collapse side panel"].tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 3), "the keyboard covers the chat")
        attach("chat-after-todos")
    }

    // MARK: Edges

    func testPagesStartBelowTheSidebarToggleInPortrait() throws {
        try openWorkspace(.portrait)
        for (page, heading) in [
            ("Settings", app.staticTexts["This phone, and the machine in use"]),
            ("Attention", app.navigationBars["Attention"].staticTexts["Attention"]),
        ] {
            app.buttons["Show sidebar"].tap()
            app.buttons[page].firstMatch.tap()
            XCTAssertTrue(heading.waitForExistence(timeout: 5))
            let toggle = app.buttons["Show sidebar"].frame
            XCTAssertGreaterThanOrEqual(heading.frame.minY, toggle.maxY, "\(page) is under the sidebar toggle")
            attach("page-\(page.lowercased())")
            if page == "Settings" {
                XCTAssertGreaterThanOrEqual(
                    app.buttons["Machines"].firstMatch.frame.minY, heading.frame.maxY, "the tabs are over the heading")
            }
        }
    }

    func testAShortDiffStartsAtTheTopLeftInPortrait() throws {
        try openWorkspace(.portrait)
        try assertShortDiffIsAtTheTopLeft()
        attach("diff-portrait")
    }

    func testAShortDiffStartsAtTheTopLeftWithTheNotchOnEitherSide() throws {
        try openWorkspace(.landscapeLeft)
        try assertShortDiffIsAtTheTopLeft()
        attach("diff-landscape-left")
        XCUIDevice.shared.orientation = .landscapeRight
        try assertDiffIsAtTheTopLeft()
        attach("diff-landscape-right")
    }

    private func assertShortDiffIsAtTheTopLeft() throws {
        openPanel("Changes")
        let row = app.buttons.containing(NSPredicate(format: "label CONTAINS %@", "main.rs")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.tap()
        try assertDiffIsAtTheTopLeft()
    }

    private func assertDiffIsAtTheTopLeft() throws {
        let line = app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'diff --git'")).firstMatch
        XCTAssertTrue(line.waitForExistence(timeout: 10))
        Thread.sleep(forTimeInterval: 1)  // the push, or the rotation, to settle
        let bar = app.navigationBars.firstMatch.frame
        XCTAssertLessThan(line.frame.minY - bar.maxY, 24, "a gap above the diff")
        XCTAssertLessThan(line.frame.minX - bar.minX, 24, "a gap beside the diff")
        XCTAssertGreaterThanOrEqual(line.frame.minY, bar.maxY - 1, "the diff is under its bar")
    }

    func testTerminalOutputStartsAtTheTopLeft() throws {
        try openWorkspace(.portrait)
        openPanel("Terminal")
        let input = app.textFields["terminal-input"]
        XCTAssertTrue(input.waitForExistence(timeout: 10))
        let prompt = app.staticTexts.containing(NSPredicate(format: "label CONTAINS '@'")).firstMatch
        XCTAssertTrue(prompt.waitForExistence(timeout: 20))
        attach("terminal")
        XCTAssertLessThan(prompt.frame.minX, 24, "a gap beside the output")
        XCTAssertLessThan(prompt.frame.minY - app.buttons["Terminal"].firstMatch.frame.maxY, 40, "a gap above the output")
    }
}
