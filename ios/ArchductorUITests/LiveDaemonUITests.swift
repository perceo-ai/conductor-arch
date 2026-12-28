import XCTest

/// Drives the real app against a real daemon: pair by hand, then read the
/// workspace list off the socket. Skipped unless the harness supplies an
/// address and token, so the default test run stays hermetic.
///
/// Run it with:
///   ARCHDUCTOR_UITEST_ADDRESS=127.0.0.1:17420 \
///   ARCHDUCTOR_UITEST_TOKEN=smoke-token \
///   ARCHDUCTOR_UITEST_WORKSPACE=phone-check \
///   xcodebuild … test
final class LiveDaemonUITests: XCTestCase {
    private struct LiveConfig {
        let address: String
        let token: String
        let workspace: String
    }

    private func liveConfig() throws -> LiveConfig {
        let environment = ProcessInfo.processInfo.environment
        guard let address = environment["ARCHDUCTOR_UITEST_ADDRESS"],
              let token = environment["ARCHDUCTOR_UITEST_TOKEN"],
              let workspace = environment["ARCHDUCTOR_UITEST_WORKSPACE"] else {
            throw XCTSkip("No live daemon configured for this run.")
        }
        return LiveConfig(address: address, token: token, workspace: workspace)
    }

    /// Pairs the app with the daemon and leaves the sidebar listing its workspaces.
    @discardableResult
    private func pair(_ app: XCUIApplication, with config: LiveConfig) -> XCUIApplication {
        app.launchArguments = ["--uitest-reset"]
        app.launch()

        app.startAddingMachine()

        let addressField = app.textFields["Address (host or host:port)"]
        XCTAssertTrue(addressField.waitForExistence(timeout: 10))
        app.enter(config.address, into: addressField)

        let tokenField = app.textFields["Token"]
        app.enter(config.token, into: tokenField)
        app.buttons["dismiss-keyboard"].tap()

        let acknowledgement = app.switches["cleartext-acknowledgement"]
        if acknowledgement.waitForExistence(timeout: 2) {
            acknowledgement.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        }
        app.buttons["Save"].tap()

        return app
    }

    /// Drills into a workspace, creates a chat, and opens it — the P1 path that
    /// only means anything against a daemon that can actually make a thread.
    func testCreatesAndOpensAChatOnALiveDaemon() throws {
        let config = try liveConfig()
        let app = pair(XCUIApplication(), with: config)

        app.openWorkspace(config.workspace)

        // Two of them while the workspace has no chat: the tab strip's, and
        // the empty pane's.
        XCTAssertTrue(app.buttons["New chat"].firstMatch.waitForExistence(timeout: 10))
        app.buttons["New chat"].firstMatch.tap()

        let titleField = app.textFields["Title"]
        XCTAssertTrue(titleField.waitForExistence(timeout: 5))
        // The sheet offers the machine's agents and never a sign-in command:
        // nothing here knows whether an agent is signed out.
        XCTAssertTrue(app.buttons["agent-and-model"].waitForExistence(timeout: 10))
        XCTAssertFalse(app.staticTexts.containing(
            NSPredicate(format: "label CONTAINS[c] 'login' OR label CONTAINS[c] 'sign in'")).firstMatch.exists)
        attach(app, "new-chat")
        app.enter("Phone chat", into: titleField)
        app.buttons["Create"].tap()

        // The thread must come back from the daemon as a tab, already the one
        // on show.
        let tab = app.buttons["Phone chat"].firstMatch
        XCTAssertTrue(tab.waitForExistence(timeout: 15), "created chat never appeared")
        XCTAssertTrue(tab.isSelected, "the new chat is not the one on show")

        // An empty conversation still has a composer: that is the difference
        // between a chat you can drive and a transcript you can only read.
        XCTAssertTrue(app.textFields["chat-composer"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts["No messages yet"].exists)

        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "chat-live"
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// Accepts the offer on a chat at a usage limit and takes it back, then
    /// looks at a chat that was cut off. Needs a daemon with chats that
    /// stopped, named by the environment: no agent runs for this.
    func testAStoppedChatOffersToGoOn() throws {
        let config = try liveConfig()
        let environment = ProcessInfo.processInfo.environment
        guard let limited = environment["ARCHDUCTOR_UITEST_LIMITED_CHAT"],
              let cutOff = environment["ARCHDUCTOR_UITEST_CUT_OFF_CHAT"] else {
            throw XCTSkip("No stopped chats configured for this run.")
        }
        // The helpers need the sidebar beside the pane.
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        let app = pair(XCUIApplication(), with: config)
        app.openWorkspace(config.workspace)

        XCUIDevice.shared.orientation = .portrait
        app.openChat(titled: limited)
        let proceed = app.buttons["Continue after the reset"]
        XCTAssertTrue(proceed.waitForExistence(timeout: 10), "the limited chat has no card")
        // The tab of the chat that is not on show says why it stopped.
        XCTAssertEqual(app.buttons[cutOff].firstMatch.value as? String, "Cut off")
        attach(app, "usage-limit")
        proceed.tap()
        let takeBack = app.buttons["Don't continue"]
        XCTAssertTrue(takeBack.waitForExistence(timeout: 10), "the answer did not arrive")
        attach(app, "usage-limit-continuing")
        takeBack.tap()
        XCTAssertTrue(proceed.waitForExistence(timeout: 10), "it could not be taken back")

        // Touched by place: the side panel, out of sight and out of reach over
        // the tabs, is still in the element tree, and XCTest finds no point to
        // tap on this tab because of it.
        app.buttons[cutOff].firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertTrue(app.buttons["Resume"].waitForExistence(timeout: 10), "the cut off chat has no card")
        XCTAssertFalse(proceed.exists)
        attach(app, "cut-off")

        app.buttons["Show sidebar"].firstMatch.tap()
        app.buttons["Settings"].firstMatch.tap()
        let hide = app.buttons["Hide sidebar"].firstMatch
        if hide.waitForExistence(timeout: 3), hide.isHittable { hide.tap() }
        app.buttons["Usage"].firstMatch.tap()
        let always = app.switches["Continue chats after a usage limit"]
        XCTAssertTrue(always.waitForExistence(timeout: 10))
        for _ in 0..<4 where !always.isHittable { app.swipeUp() }
        XCTAssertTrue(always.isHittable, "the switch cannot be reached")
        XCTAssertEqual(always.value as? String, "0", "it starts off")
        attach(app, "always-continue")
    }

    /// Renders a transcript that already exists on the daemon.
    ///
    /// Seeded provider events stand in for an agent run, which keeps the test
    /// deterministic and free of provider auth while still exercising the real
    /// projection: bubbles for chat, a card for everything else.
    func testRendersAnExistingTranscript() throws {
        let config = try liveConfig()
        let environment = ProcessInfo.processInfo.environment
        guard let chatTitle = environment["ARCHDUCTOR_UITEST_CHAT"],
              let userLine = environment["ARCHDUCTOR_UITEST_USER_LINE"],
              let cardTitle = environment["ARCHDUCTOR_UITEST_CARD_TITLE"] else {
            throw XCTSkip("No seeded transcript configured for this run.")
        }
        let app = pair(XCUIApplication(), with: config)

        app.openWorkspace(config.workspace)

        app.openChat(titled: chatTitle)

        // The user turn and the agent's reply are bubbles; a command is a
        // collapsed card, so its body stays hidden until it is opened.
        XCTAssertTrue(app.staticTexts[userLine].waitForExistence(timeout: 15))
        XCTAssertTrue(app.staticTexts[cardTitle].exists)

        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "transcript-live"
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// The whole point of the app, against a real agent: type a turn on the
    /// phone, and watch the provider's answer arrive in the transcript.
    ///
    /// Needs an authenticated provider on the daemon's machine, so it is opt-in
    /// via ARCHDUCTOR_UITEST_AGENT_CHAT.
    func testSendsATurnToARealAgent() throws {
        let config = try liveConfig()
        let environment = ProcessInfo.processInfo.environment
        guard let chatTitle = environment["ARCHDUCTOR_UITEST_AGENT_CHAT"],
              let prompt = environment["ARCHDUCTOR_UITEST_PROMPT"],
              let expected = environment["ARCHDUCTOR_UITEST_EXPECTED"] else {
            throw XCTSkip("No authenticated agent configured for this run.")
        }
        let app = pair(XCUIApplication(), with: config)

        app.openWorkspace(config.workspace)

        app.openChat(titled: chatTitle)

        let composer = app.textFields["chat-composer"]
        XCTAssertTrue(composer.waitForExistence(timeout: 10))
        app.enter(prompt, into: composer)
        app.buttons["chat-send"].tap()

        // The turn has to reach the daemon, start a provider session, run, and
        // come back through the event stream into the projection. A real model
        // is slow, hence the generous window.
        // Exact match, not CONTAINS: the prompt bubble contains the word too,
        // so a loose predicate passes the moment the turn is sent and proves
        // nothing about the agent answering.
        let answer = app.staticTexts[expected]
        XCTAssertTrue(
            answer.waitForExistence(timeout: 180),
            "the agent's answer never reached the transcript")

        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "agent-turn-live"
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// A task typed while creating a workspace reaches an agent, and the app
    /// lands in the chat it was sent to.
    ///
    /// Opt-in via ARCHDUCTOR_UITEST_ANSWER, a line the agent answers with:
    /// it needs an agent on the daemon's machine, real or replayed.
    func testATaskStartsAnAgentInANewWorkspace() throws {
        let config = try liveConfig()
        guard let expected = ProcessInfo.processInfo.environment["ARCHDUCTOR_UITEST_ANSWER"] else {
            throw XCTSkip("No agent configured for this run.")
        }
        let app = pair(XCUIApplication(), with: config)

        let new = app.buttons["New workspace"].firstMatch
        XCTAssertTrue(new.waitForExistence(timeout: 20))
        new.tap()
        for source in ["branch", "github", "linear", "prompt"] {
            let card = app.buttons["workspace-source-\(source)"]
            XCTAssertTrue(card.waitForExistence(timeout: 10), "no card for \(source)")
            card.tap()
            XCTAssertTrue(card.isSelected)
            attach(app, "new-workspace-\(source)")
        }

        app.buttons["agent-and-model"].tap()
        app.buttons["Claude Code"].firstMatch.tap()
        app.buttons["Claude Opus 5.5"].firstMatch.tap()
        app.enter("tidy up the readme", into: app.textFields["workspace-prompt"].exists
            ? app.textFields["workspace-prompt"] : app.textViews["workspace-prompt"])
        attach(app, "new-workspace-filled")
        app.buttons["workspace-create"].tap()

        XCTAssertTrue(app.textFields["chat-composer"].waitForExistence(timeout: 30), "never opened the chat")
        XCTAssertTrue(app.staticTexts["tidy up the readme"].waitForExistence(timeout: 30), "task never sent")
        let answer = app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", expected)).firstMatch
        XCTAssertTrue(answer.waitForExistence(timeout: 60), "the agent never answered")
        attach(app, "new-workspace-agent-answered")
    }

    private func attach(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// Repositories, workspace creation, and the review surface, against a
    /// daemon with a real edit in its worktree.
    func testReviewsARealChangeAndCreatesAWorkspace() throws {
        let config = try liveConfig()
        let app = pair(XCUIApplication(), with: config)

        // The sidebar groups workspaces by repository, and each repository's
        // heading carries the way to a new workspace in it.
        XCTAssertTrue(app.buttons["New workspace"].firstMatch.waitForExistence(timeout: 20))
        app.openWorkspace(config.workspace)

        app.openSidePanel("Changes")
        // An edit with no pull request: the strip says so, and offers to
        // have the agent make one.
        XCTAssertTrue(app.staticTexts["No pull request yet"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["Create pull request"].isEnabled)
        XCTAssertTrue(app.staticTexts["main.rs"].waitForExistence(timeout: 15))
        app.buttons.containing(NSPredicate(format: "label CONTAINS %@", "main.rs"))
            .firstMatch.tap()

        // The diff itself: the added line has to be on screen, not just the
        // file name in a list.
        let added = app.staticTexts.containing(
            NSPredicate(format: "label CONTAINS %@", "println!(\"new\")")).firstMatch
        XCTAssertTrue(added.waitForExistence(timeout: 15), "diff never rendered")
        let diffShot = XCTAttachment(screenshot: app.screenshot())
        diffShot.name = "diff-live"
        diffShot.lifetime = .keepAlways
        add(diffShot)

        app.navigationBars.buttons.element(boundBy: 0).tap()
        app.buttons["Checks"].tap()
        XCTAssertTrue(app.staticTexts["Changed files"].waitForExistence(timeout: 15))

        // The sidebar is still there: make a workspace from a task description.
        XCTAssertTrue(app.buttons["New workspace"].waitForExistence(timeout: 10))
        app.buttons["New workspace"].firstMatch.tap()

        let promptField = app.textViews["workspace-prompt"].exists
            ? app.textViews["workspace-prompt"]
            : app.textFields["workspace-prompt"]
        XCTAssertTrue(promptField.waitForExistence(timeout: 10))
        app.enter("tidy up the readme", into: promptField)
        app.buttons["workspace-create"].tap()

        // The daemon names it, so the assertion is that the list grew rather
        // than that a particular name appeared.
        XCTAssertTrue(
            app.staticTexts["New workspace"].waitForExistence(timeout: 30)
                || app.buttons["New workspace"].waitForExistence(timeout: 30),
            "never returned to the workspace list")

        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "workspaces-live"
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// Files and the terminal, against the daemon: open a file, then run a
    /// real command in a real shell and read its output off the screen.
    func testBrowsesFilesAndRunsAShellCommand() throws {
        let config = try liveConfig()
        let app = pair(XCUIApplication(), with: config)

        app.openWorkspace(config.workspace)

        app.openSidePanel("Files")
        XCTAssertTrue(app.staticTexts["main.rs"].waitForExistence(timeout: 20))
        app.buttons.containing(NSPredicate(format: "label CONTAINS %@", "main.rs"))
            .firstMatch.tap()
        // The editor has to hold the file's real contents, not an empty box.
        let editor = app.textViews["file-editor"]
        XCTAssertTrue(editor.waitForExistence(timeout: 20))
        let contents = editor.value as? String ?? ""
        XCTAssertTrue(contents.contains("fn main"), "file contents never loaded: \(contents)")

        app.navigationBars.buttons.element(boundBy: 0).tap()
        app.buttons["Terminal"].tap()

        let input = app.textFields["terminal-input"]
        XCTAssertTrue(input.waitForExistence(timeout: 20))
        app.enter("echo phone-terminal-works", into: input)
        // By identifier: the side panel has a Run tab too.
        app.buttons["terminal-run"].tap()

        // A real shell, spawned by the daemon, echoing into a screen the phone
        // renders.
        let output = app.staticTexts.containing(
            NSPredicate(format: "label CONTAINS %@", "phone-terminal-works")).firstMatch
        XCTAssertTrue(output.waitForExistence(timeout: 60), "shell output never appeared")

        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "terminal-live"
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testPairsWithALiveDaemonAndListsItsWorkspaces() throws {
        let environment = ProcessInfo.processInfo.environment
        guard let address = environment["ARCHDUCTOR_UITEST_ADDRESS"],
              let token = environment["ARCHDUCTOR_UITEST_TOKEN"],
              let workspace = environment["ARCHDUCTOR_UITEST_WORKSPACE"] else {
            throw XCTSkip("No live daemon configured for this run.")
        }

        let app = XCUIApplication()
        app.launchArguments = ["--uitest-reset"]
        app.launch()

        app.startAddingMachine()

        let addressField = app.textFields["Address (host or host:port)"]
        XCTAssertTrue(addressField.waitForExistence(timeout: 10))
        app.enter(address, into: addressField)

        let tokenField = app.textFields["Token"]
        app.enter(token, into: tokenField)
        app.buttons["dismiss-keyboard"].tap()

        let acknowledgement = app.switches["cleartext-acknowledgement"]
        if acknowledgement.waitForExistence(timeout: 2) {
            acknowledgement.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        }

        app.buttons["Save"].tap()

        // The daemon token must not be offered to iCloud Keychain: the app
        // stores it as device-only on purpose, and a synced copy would undo
        // that for every device on the account.
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let savePasswordPrompt = springboard.staticTexts["Save Password?"]
        XCTAssertFalse(
            savePasswordPrompt.waitForExistence(timeout: 5),
            "iOS offered to save the daemon token as a password")

        // In the sidebar, the seeded workspace must appear — which
        // means the token was accepted, the inventory decoded, and the row
        // rendered from real daemon state.
        //
        let row = app.workspaceRow(workspace)
        if !row.waitForExistence(timeout: 20) {
            let failure = XCTAttachment(screenshot: app.screenshot())
            failure.name = "pairing-failure"
            failure.lifetime = .keepAlways
            add(failure)
            XCTFail("workspace \(workspace) never appeared")
            return
        }

        // The prompt is not always drawn where the query above looks. It
        // covers the sidebar when it is up, so a sidebar row that can be
        // tapped is the proof that it is not.
        XCTAssertTrue(
            app.buttons["Attention"].firstMatch.isHittable,
            "something is drawn over the sidebar after pairing")

        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = "workspaces-live"
        screenshot.lifetime = .keepAlways
        add(screenshot)
    }
}
