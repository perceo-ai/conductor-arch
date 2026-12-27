import XCTest

final class LaunchTests: XCTestCase {
    /// Two tests here rotate the simulator, and the rest of the UI suite
    /// (ShellDriver's sidebar taps in particular) assumes landscape.
    override func tearDown() {
        XCUIDevice.shared.orientation = .landscapeLeft
        super.tearDown()
    }

    /// XCUITest reads a snapshot of the hierarchy, so a SwiftUI state change
    /// made by a tap is not necessarily visible on the very next query.
    private func waitUntilEnabled(_ element: XCUIElement, timeout: TimeInterval = 5) -> Bool {
        let predicate = NSPredicate(format: "isEnabled == true")
        let expectation = XCTNSPredicateExpectation(predicate: predicate, object: element)
        return XCTWaiter().wait(for: [expectation], timeout: timeout) == .completed
    }

    private func launchApp() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--uitest-reset"]
        app.launch()
        return app
    }

    func testLaunchesToTheSidebarWithNoMachineAdded() {
        let app = launchApp()

        XCTAssertTrue(app.buttons["Attention"].waitForExistence(timeout: 20))
        XCTAssertTrue(app.buttons["Settings"].exists)
        XCTAssertTrue(app.buttons["machine-switcher"].exists)

        if app.staticTexts["No machine yet"].waitForExistence(timeout: 2) {
            // Wide layout: the empty pane sits beside the sidebar.
            app.buttons["Hide sidebar"].tap()
            XCTAssertTrue(app.buttons["Show sidebar"].waitForExistence(timeout: 5))
            XCTAssertFalse(app.buttons["Attention"].exists)
        } else {
            // Phone portrait: the sidebar is the first screen, then one page
            // takes the full width until the sidebar is shown again.
            app.buttons["Settings"].tap()
            XCTAssertTrue(app.staticTexts["Settings"].waitForExistence(timeout: 5))
            XCTAssertTrue(app.buttons["Show sidebar"].exists)
            XCTAssertFalse(app.buttons["Attention"].exists)
        }

        app.buttons["Show sidebar"].tap()
        XCTAssertTrue(app.buttons["Attention"].waitForExistence(timeout: 5))
    }

    func testPortraitStacksSidebarAndPane() {
        XCUIDevice.shared.orientation = .portrait
        let app = launchApp()

        XCTAssertTrue(app.buttons["Settings"].waitForExistence(timeout: 20))
        app.buttons["Settings"].tap()

        XCTAssertTrue(app.staticTexts["Settings"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Show sidebar"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Attention"].exists)

        app.buttons["Show sidebar"].tap()
        XCTAssertTrue(app.buttons["Attention"].waitForExistence(timeout: 5))
    }

    func testLandscapeKeepsSidebarBesidePane() {
        XCUIDevice.shared.orientation = .landscapeLeft
        let app = launchApp()

        XCTAssertTrue(app.buttons["Attention"].waitForExistence(timeout: 20))
        XCTAssertTrue(app.staticTexts["No machine yet"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["Hide sidebar"].exists)
    }

    func testPairingSheetRequiresAcknowledgementForARemoteAddress() {
        let app = launchApp()

        app.startAddingMachine()

        let address = app.textFields["Address (host or host:port)"]
        XCTAssertTrue(address.waitForExistence(timeout: 10))
        app.enter("10.0.0.4:7420", into: address)

        let token = app.textFields["Token"]
        app.enter("some-token", into: token)

        app.buttons["dismiss-keyboard"].tap()

        // Save stays disabled until the cleartext risk is acknowledged.
        XCTAssertFalse(app.buttons["Save"].isEnabled)
        let acknowledgement = app.switches["cleartext-acknowledgement"]
        XCTAssertTrue(acknowledgement.waitForExistence(timeout: 10))
        // A SwiftUI Toggle in a Form exposes the whole row as the Switch, so a
        // centre tap can land on the label instead of the control; aim at the
        // trailing edge where the switch actually is.
        if acknowledgement.isHittable {
            acknowledgement.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        } else {
            XCTFail("acknowledgement toggle is not hittable: frame=\(acknowledgement.frame)")
            return
        }
        XCTAssertTrue(
            waitUntilEnabled(app.buttons["Save"]),
            "Save stayed disabled after acknowledging (toggle=\(acknowledgement.value ?? "nil"))")
    }

    func testLoopbackAddressNeedsNoAcknowledgement() {
        let app = launchApp()

        app.startAddingMachine()

        let address = app.textFields["Address (host or host:port)"]
        XCTAssertTrue(address.waitForExistence(timeout: 10))
        app.enter("127.0.0.1:7420", into: address)
        app.enter("t", into: app.textFields["Token"])
        app.buttons["dismiss-keyboard"].tap()

        // Loopback never leaves the device, so the warning would be noise.
        XCTAssertFalse(app.switches["cleartext-acknowledgement"].exists)
        XCTAssertTrue(waitUntilEnabled(app.buttons["Save"]))
    }
}
