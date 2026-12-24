import XCTest

/// Walks the app's screens against a live daemon and attaches a screenshot of
/// each one.
///
/// The look is the thing being checked, and nothing about a colour token is
/// visible in an assertion — so this exists to produce images a human (or the
/// next agent) can put next to the desktop. It only reads: it opens panels that
/// already exist and never creates, archives, or sends anything.
///
/// Skipped unless pointed at a daemon, the same contract as LiveDaemonUITests.
final class VisualTourUITests: XCTestCase {
    private var address = ""
    private var token = ""
    private var workspace = ""
    /// `dark` (the app's default) or `light`. Passed as a launch argument, which
    /// `UserDefaults` reads ahead of anything the app has saved.
    private var appearance = "dark"

    override func setUpWithError() throws {
        let environment = ProcessInfo.processInfo.environment
        guard let address = environment["ARCHDUCTOR_UITEST_ADDRESS"],
            let token = environment["ARCHDUCTOR_UITEST_TOKEN"],
            let workspace = environment["ARCHDUCTOR_UITEST_WORKSPACE"]
        else {
            throw XCTSkip("No live daemon configured for this run.")
        }
        self.address = address
        self.token = token
        self.workspace = workspace
        appearance = environment["ARCHDUCTOR_UITEST_APPEARANCE"] ?? "dark"
        continueAfterFailure = true
    }

    private func capture(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testTourEveryScreen() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--uitest-reset", "-archductor.appearance", appearance]
        app.launch()

        XCTAssertTrue(app.buttons["Settings"].waitForExistence(timeout: 20))
        capture(app, "01-no-machine")

        app.buttons["Settings"].firstMatch.tap()
        capture(app, "02-settings-no-machine")

        app.buttons["Add machine…"].firstMatch.tap()
        let addressField = app.textFields["Address (host or host:port)"]
        XCTAssertTrue(addressField.waitForExistence(timeout: 10))
        capture(app, "03-pair")
        app.enter(address, into: addressField)
        let tokenField = app.textFields["Token"]
        app.enter(token, into: tokenField)
        app.buttons["dismiss-keyboard"].tap()
        let acknowledgement = app.switches["cleartext-acknowledgement"]
        if acknowledgement.waitForExistence(timeout: 2) {
            acknowledgement.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        }
        app.buttons["Save"].tap()

        // Any workspace: the one the tour opens may be further down than the
        // sidebar has built yet.
        let anyWorkspace = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'workspace-'"))
        XCTAssertTrue(anyWorkspace.firstMatch.waitForExistence(timeout: 20))
        capture(app, "04-settings-with-machine")

        app.buttons["Attention"].firstMatch.tap()
        Thread.sleep(forTimeInterval: 1.5)
        capture(app, "05-attention")

        app.buttons["Dashboard"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Needs you"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["dashboard-\(workspace)"].exists, "the workspace has no card")
        capture(app, "05-dashboard")

        app.buttons["History"].firstMatch.tap()
        XCTAssertTrue(app.buttons["history-\(workspace)"].waitForExistence(timeout: 10))
        capture(app, "05-history")

        // Search finds a workspace by part of its name and opens it.
        app.buttons["Search"].firstMatch.tap()
        let search = app.textFields["search-field"]
        app.enter(String(workspace.prefix(4)), into: search)
        capture(app, "05-search")
        // The first result, not the first match on screen: the page behind
        // the sheet lists the same workspace.
        let found = app.buttons.matching(identifier: "search-result").firstMatch
        XCTAssertTrue(found.waitForExistence(timeout: 5), "search did not find the workspace")
        found.tap()
        XCTAssertTrue(
            app.buttons["Expand side panel"].waitForExistence(timeout: 10),
            "search did not open the workspace")
        app.buttons["Attention"].firstMatch.tap()

        app.buttons["Hide sidebar"].tap()
        capture(app, "06-sidebar-hidden")
        app.buttons["Show sidebar"].tap()

        app.openWorkspace(workspace)

        // The pane as it opens: the pane bar, the chats as tabs, the newest
        // chat beneath them.
        Thread.sleep(forTimeInterval: 3)
        capture(app, "07-workspace")

        // Each panel, and something only it shows once it has loaded.
        let panels = [
            ("Summary", "Open work"), ("Files", nil), ("Changes", nil), ("Checks", nil), ("Todos", nil),
            ("Setup", "Setup script"), ("Run", "Run script"),
        ]
        for (panel, heading) in panels {
            app.openSidePanel(panel)
            if let heading {
                XCTAssertTrue(
                    app.staticTexts[heading].waitForExistence(timeout: 10), "\(panel) did not show \(heading)")
            }
            // The panels fetch; a screenshot of a spinner says nothing.
            Thread.sleep(forTimeInterval: 2.5)
            capture(app, "08-panel-\(panel.lowercased())")
        }

        // Back to the chat, which is the screen the app is mostly looked at
        // through.
        app.showChats()
        // Typed but never sent, so the tour still changes nothing.
        let composer = app.descendants(matching: .any)["chat-composer"].firstMatch
        if composer.waitForExistence(timeout: 5) {
            app.enter("Add a test for refunds with a discount code", into: composer)
            XCTAssertTrue(
                app.buttons["chat-send"].isEnabled,
                "the chat stopped responding while the keyboard was up")
            Thread.sleep(forTimeInterval: 1.5)
            capture(app, "09-composer-keyboard")
        }

        // The Settings sections that are read from the machine.
        app.buttons["Settings"].firstMatch.tap()
        let sections = [
            ("General", "Appearance"), ("Agents", "Readiness"),
            ("Usage", "How much of each agent's plan this machine has used."),
            ("Repository behavior", "Shared"), ("Advanced", "Finish interrupted work"),
        ]
        for (section, landmark) in sections {
            let tab = app.buttons[section].firstMatch
            XCTAssertTrue(tab.waitForExistence(timeout: 10), "Settings has no \(section) section")
            tab.tap()
            let shown = app.staticTexts[landmark].firstMatch.waitForExistence(timeout: 10)
                || app.buttons[landmark].firstMatch.exists
            XCTAssertTrue(shown, "\(section) did not show \(landmark)")
            Thread.sleep(forTimeInterval: 2.5)
            capture(app, "10-settings-\(section.lowercased().replacingOccurrences(of: " ", with: "-"))")
        }
    }
}
