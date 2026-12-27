import XCTest

/// Leaving a screen and coming back shows it as it was left, against a live
/// daemon. Skipped unless pointed at one, the same contract as
/// `LiveDaemonUITests`.
///
/// `ARCHDUCTOR_UITEST_WORKSPACE` needs a long chat and enough changed files to
/// scroll; `ARCHDUCTOR_UITEST_OTHER_WORKSPACE` is any other workspace.
final class StatePersistenceUITests: XCTestCase {
    private var app: XCUIApplication!
    private var workspace = ""
    private var other = ""

    override func tearDown() {
        XCUIDevice.shared.orientation = .landscapeLeft
        super.tearDown()
    }

    /// Starts from a freshly paired app, so no test inherits what another
    /// one left on the phone.
    private func pairAndOpenWorkspace() throws {
        let environment = ProcessInfo.processInfo.environment
        guard let address = environment["ARCHDUCTOR_UITEST_ADDRESS"],
              let token = environment["ARCHDUCTOR_UITEST_TOKEN"],
              let workspace = environment["ARCHDUCTOR_UITEST_WORKSPACE"],
              let other = environment["ARCHDUCTOR_UITEST_OTHER_WORKSPACE"]
        else { throw XCTSkip("No live daemon configured for this run.") }
        self.workspace = workspace
        self.other = other

        XCUIDevice.shared.orientation = .portrait
        app = XCUIApplication()
        app.launchArguments = ["--uitest-reset"]
        app.launch()
        app.startAddingMachine()
        app.enter(address, into: app.textFields["Address (host or host:port)"])
        app.enter(token, into: app.textFields["Token"])
        app.buttons["dismiss-keyboard"].tap()
        app.buttons["Save"].tap()
        showSidebar()
        app.openWorkspace(workspace)
        XCTAssertTrue(app.buttons["Expand side panel"].waitForExistence(timeout: 10))
        app.launchArguments = []
    }

    private func showSidebar() {
        let toggle = app.buttons["Show sidebar"]
        if toggle.waitForExistence(timeout: 5) { toggle.tap() }
    }

    private func reopen(_ name: String) {
        app.buttons["Show sidebar"].tap()
        app.workspaceRow(name).tap()
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// The first `prefix` text well inside the screen, and where it is.
    private func landmark(_ prefix: String, below top: CGFloat = 260) -> (label: String, y: CGFloat)? {
        let texts = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", prefix))
        for text in texts.allElementsBoundByIndex where text.exists {
            let frame = text.frame
            if frame.minY > top, frame.maxY < 640 { return (text.label, frame.minY) }
        }
        return nil
    }

    private func assertStillThere(
        _ mark: (label: String, y: CGFloat), within seconds: TimeInterval = 2, file: StaticString = #filePath, line: UInt = #line
    ) {
        let text = app.staticTexts[mark.label].firstMatch
        XCTAssertTrue(text.waitForExistence(timeout: seconds), "\(mark.label) is gone", file: file, line: line)
        guard text.exists else { return }
        XCTAssertEqual(text.frame.minY, mark.y, accuracy: 12, "\(mark.label) moved", file: file, line: line)
    }

    private static let chatLine = "Here is what I found in step"
    private static let changedFile = "src/area_"

    /// Scrolls the transcript back a few screens and returns what is there.
    private func readBackInTheChat() throws -> (label: String, y: CGFloat) {
        app.openChat(titled: "Claude Code Chat 1")
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", Self.chatLine))
            .firstMatch.waitForExistence(timeout: 15))
        for _ in 0..<4 { app.swipeDown(velocity: .fast) }
        Thread.sleep(forTimeInterval: 1.5)
        for _ in 0..<4 {
            if let mark = landmark(Self.chatLine) { return mark }
            app.swipeDown(velocity: .slow)
            Thread.sleep(forTimeInterval: 1)
        }
        return try XCTUnwrap(landmark(Self.chatLine))
    }

    private func scrollDownInChanges() throws {
        app.buttons["Expand side panel"].tap()
        app.buttons["Changes"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["main.rs"].waitForExistence(timeout: 15))
        app.swipeUp()
        Thread.sleep(forTimeInterval: 1.5)
    }

    /// The row a changed file is on, by its whole label.
    private func changesLandmark() throws -> (label: String, y: CGFloat) {
        let rows = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", Self.changedFile))
        for row in rows.allElementsBoundByIndex where row.frame.minY > 300 && row.frame.maxY < 640 {
            return (row.label, row.frame.minY)
        }
        throw XCTSkip("no changed file in view")
    }

    private func assertChangesStill(
        at mark: (label: String, y: CGFloat), file: StaticString = #filePath, line: UInt = #line
    ) {
        let row = app.buttons[mark.label].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 2), "Changes is not where it was left", file: file, line: line)
        guard row.exists else { return }
        XCTAssertEqual(row.frame.minY, mark.y, accuracy: 12, "Changes scrolled", file: file, line: line)
    }

    func testTheSidebarAndBackKeepsChangesWhereItWas() throws {
        try pairAndOpenWorkspace()
        try scrollDownInChanges()
        let mark = try changesLandmark()
        attach("changes-before")
        reopen(workspace)
        assertChangesStill(at: mark)
        attach("changes-after")
    }

    func testRotatingKeepsTheSection() throws {
        try pairAndOpenWorkspace()
        app.buttons["Expand side panel"].tap()
        app.buttons["Checks"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Changed files"].waitForExistence(timeout: 15))
        XCUIDevice.shared.orientation = .landscapeLeft
        XCTAssertTrue(app.staticTexts["Changed files"].waitForExistence(timeout: 3), "rotating left the section")
        XCUIDevice.shared.orientation = .portrait
        XCTAssertTrue(app.staticTexts["Changed files"].waitForExistence(timeout: 3), "rotating back left the section")
    }

    func testAnotherWorkspaceAndBackKeepsTheChatAndItsDraft() throws {
        try pairAndOpenWorkspace()
        let mark = try readBackInTheChat()
        attach("chat-before")
        reopen(other)
        XCTAssertTrue(app.buttons["Expand side panel"].waitForExistence(timeout: 10))
        let composer = app.textFields["chat-composer"]
        XCTAssertTrue(composer.waitForExistence(timeout: 10))
        app.enter("half a thought", into: composer)
        reopen(workspace)
        assertStillThere(mark)
        attach("chat-after")
        reopen(other)
        XCTAssertEqual(app.textFields["chat-composer"].value as? String, "half a thought")
    }

    /// Only a workspace opened, its newest chat at the end and the keyboard
    /// up: at some heights of the pane this hung the app for good.
    func testTypingAtTheEndOfAChatDoesNotHang() throws {
        try pairAndOpenWorkspace()
        app.openChat(titled: "Claude Code Chat 1")
        let composer = app.textFields["chat-composer"]
        composer.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        composer.typeText("still here")
        XCTAssertEqual(composer.value as? String, "still here")
    }

    /// Changes, then another section, then Changes again.
    func testAnotherSectionAndBackKeepsChangesWhereItWas() throws {
        try pairAndOpenWorkspace()
        try scrollDownInChanges()
        let mark = try changesLandmark()
        app.buttons["Checks"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Changed files"].waitForExistence(timeout: 15))
        app.buttons["Changes"].firstMatch.tap()
        assertChangesStill(at: mark)
    }

    func testTheBackgroundAndBackKeepsTheChat() throws {
        try pairAndOpenWorkspace()
        let mark = try readBackInTheChat()
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 3)
        app.activate()
        assertStillThere(mark)
    }

    func testKillingTheAppKeepsTheChatAndItsDraft() throws {
        try pairAndOpenWorkspace()
        app.openChat(titled: "Claude Code Chat 1")
        app.enter("half a thought", into: app.textFields["chat-composer"])
        let mark = try readBackInTheChat()
        relaunch()
        XCTAssertTrue(app.textFields["chat-composer"].waitForExistence(timeout: 3), "the workspace was not reopened")
        assertStillThere(mark)
        XCTAssertEqual(app.textFields["chat-composer"].value as? String, "half a thought")
        attach("chat-relaunched")
    }

    /// A chat opens with its newest messages. Asking for the ones before them
    /// moves nothing, and they are still there after the app was closed.
    func testEarlierMessagesArriveAboveWhatIsBeingRead() throws {
        try pairAndOpenWorkspace()
        app.openChat(titled: "Claude Code Chat 1")
        let earlier = app.buttons["chat-show-earlier"]
        for _ in 0..<40 where !(earlier.exists && earlier.isHittable) { app.swipeDown(velocity: .fast) }
        XCTAssertTrue(earlier.isHittable, "no way to the earlier messages")
        Thread.sleep(forTimeInterval: 1.5)
        attach("earlier-before")
        let mark = try XCTUnwrap(landmark(Self.chatLine, below: 190))
        earlier.tap()
        XCTAssertTrue(earlier.waitForNonExistence(timeout: 10), "nothing was added above")
        assertStillThere(mark)
        attach("earlier-after")
        for _ in 0..<3 { app.swipeDown(velocity: .fast) }
        Thread.sleep(forTimeInterval: 1.5)
        let further = try XCTUnwrap(landmark(Self.chatLine))
        XCTAssertNotEqual(further.label, mark.label)
        relaunch()
        assertStillThere(further, within: 3)
    }

    func testKillingTheAppKeepsTheOpenDiff() throws {
        try pairAndOpenWorkspace()
        app.buttons["Expand side panel"].tap()
        app.buttons["Changes"].firstMatch.tap()
        app.buttons.containing(NSPredicate(format: "label CONTAINS 'main.rs'")).firstMatch.tap()
        XCTAssertTrue(app.navigationBars["main.rs"].waitForExistence(timeout: 5))
        relaunch()
        XCTAssertTrue(app.navigationBars["main.rs"].waitForExistence(timeout: 3), "the diff was not reopened")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.staticTexts["main.rs"].waitForExistence(timeout: 2))
    }

    /// As a person ends it: out to the home screen, then swiped away.
    private func relaunch() {
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 2)
        app.terminate()
        app.launch()
    }

    /// Forgetting a machine takes what the phone kept of it too.
    func testForgettingTheMachineClosesItsWorkspaces() throws {
        try pairAndOpenWorkspace()
        app.buttons["Show sidebar"].tap()
        app.buttons["Settings"].firstMatch.tap()
        app.buttons.containing(NSPredicate(format: "label CONTAINS '127.0.0.1'")).firstMatch.press(forDuration: 1.2)
        app.buttons["Forget"].tap()
        // With no machine left the sidebar may open by itself.
        showSidebar()
        XCTAssertTrue(app.workspaceRow(workspace).waitForNonExistence(timeout: 5), "its workspaces are still listed")
    }
}
