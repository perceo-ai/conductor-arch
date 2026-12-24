import XCTest

final class LaunchTests: XCTestCase {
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
        // A fresh install has no machine, and that empty state is the first
        // screen a new user sees.
        XCTAssertTrue(app.staticTexts["No machine yet"].waitForExistence(timeout: 10))
        // The sidebar's toggle hides it and brings it back.
        app.buttons["Hide sidebar"].tap()
        XCTAssertTrue(app.buttons["Show sidebar"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Attention"].exists)
        app.buttons["Show sidebar"].tap()
        XCTAssertTrue(app.buttons["Attention"].waitForExistence(timeout: 5))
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
