import XCTest

/// The app, end to end, against a running Rtveli with the demo team:
///
///     cargo run -p rtveli-server -- --demo --data <a fresh folder>
///     TEST_RUNNER_RTVELI_LINK="http://127.0.0.1:7420/#token=…" xcodebuild test -project ios/Rtveli.xcodeproj \
///         -scheme Rtveli -destination 'platform=iOS Simulator,name=iPhone 17'
///
/// It presses the real buttons: signs in with the link, asks Giorgi in #booking-app (streaming,
/// steps, a diff, a handoff), answers Sopo's permission question, and approves the Release
/// workflow in #ops. Skipped when
/// no link is given, so it never fails for want of a server. `TEST_RUNNER_RTVELI_SHOTS=<folder>`
/// keeps a screenshot of each stage there.
@MainActor
final class WalkthroughTests: XCTestCase {
    private let app = XCUIApplication()

    private func element(_ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    private func text(containing words: String) -> XCUIElement {
        app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
    }

    private func shot(_ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["RTVELI_SHOTS"] else { return }
        let file = URL(fileURLWithPath: folder).appendingPathComponent(name + ".png")
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: file)
    }

    private func say(_ words: String) {
        let box = element("composer-text")
        XCTAssertTrue(box.waitForExistence(timeout: 10), "the message box")
        box.tap()
        box.typeText(words)
        element("composer-send").tap()
    }

    /// Ask the server to do something the app has no button for yet (starting a workflow).
    private func command(_ link: String, _ body: String) async throws {
        let parts = link.components(separatedBy: "/#token=")
        var request = URLRequest(url: URL(string: parts[0] + "/api/command")!)
        request.httpMethod = "POST"
        request.httpBody = Data(body.utf8)
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("Bearer \(parts[1])", forHTTPHeaderField: "Authorization")
        let (_, response) = try await URLSession.shared.data(for: request)
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200, body)
    }

    func testTheDemoTeamFromSignInToApproval() async throws {
        guard let link = ProcessInfo.processInfo.environment["RTVELI_LINK"], link.contains("#token=") else {
            throw XCTSkip("Give a running Rtveli's link in TEST_RUNNER_RTVELI_LINK.")
        }
        continueAfterFailure = false
        // On an iPad, sideways: the list and the chat side by side.
        if UIDevice.current.userInterfaceIdiom == .pad { XCUIDevice.shared.orientation = .landscapeLeft }
        app.launch()

        // Signed in from an earlier run: start from the beginning.
        if !element("connect-link").waitForExistence(timeout: 5) {
            element("open-menu").tap()
            element("open-settings").tap()
            element("sign-out").tap()
            // The question's own button, not the one that asked it: both read "Sign out".
            app.buttons.matching(NSPredicate(format: "label == 'Sign out' AND identifier != 'sign-out'")).firstMatch.tap()
        }
        let field = element("connect-link")
        XCTAssertTrue(field.waitForExistence(timeout: 10), "the sign-in screen")
        shot("01-connect")

        field.tap()
        field.typeText(link)
        element("connect-sign-in").tap()

        // The list: the demo's channels and agents.
        let booking = element("chat-booking-app")
        if !booking.waitForExistence(timeout: 15) { shot("failed-sign-in") }
        XCTAssertTrue(booking.exists, "the chats, after signing in")
        shot("02-chats")
        // The newest chats come first; the agents' own chats are further down the list.
        XCTAssertTrue(element("chat-start-here").exists && element("chat-ops").exists && element("chat-analytics").exists)

        // Ask Giorgi: his reply streams in, with steps, a diff, and a handoff to Tamar. The demo's
        // history already has one handoff to Tamar, so count them.
        booking.tap()
        // Count only once the history is in: Tamar's seeded review is in it.
        XCTAssertTrue(text(containing: "One suggestion").waitForExistence(timeout: 15), "the chat's history")
        shot("03-chat-with-history")
        let handoffs = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'handed a task to Tamar'"))
        let before = handoffs.count
        say("@Giorgi fix the failing booking test, then get Tamar to review")
        let handedOn = NSPredicate { _, _ in handoffs.count > before }
        let handed = expectation(for: handedOn, evaluatedWith: nil)
        await fulfillment(of: [handed], timeout: 60)
        shot("04-handoff")
        XCTAssertTrue(element("stop").waitForNonExistence(timeout: 90), "the turns end")
        shot("05-turns-over")

        // A permission question, answered from the phone.
        say("@Sopo deploy")
        let ask = element("ask")
        XCTAssertTrue(ask.waitForExistence(timeout: 60), "Sopo asks before deploying")
        shot("06-permission")
        app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'ask-'")).firstMatch.tap()
        XCTAssertTrue(ask.waitForNonExistence(timeout: 30), "answered")
        XCTAssertTrue(element("stop").waitForNonExistence(timeout: 90))
        shot("07-allowed")

        // A workflow that waits for approval: Release, in #ops.
        if app.navigationBars.buttons.firstMatch.exists, !booking.exists { app.navigationBars.buttons.firstMatch.tap() }
        element("chat-ops").tap()
        try await command(link, #"{"command": "run_workflow", "workflow": 1}"#)
        let approve = element("approve")
        XCTAssertTrue(approve.waitForExistence(timeout: 90), "the Release workflow asks")
        shot("08-approval")
        approve.tap()
        XCTAssertTrue(approve.waitForNonExistence(timeout: 30), "approved")
        shot("09-approved")

        // Back in the list, the chat shows what was said last.
        if app.navigationBars.buttons.firstMatch.exists, !booking.exists { app.navigationBars.buttons.firstMatch.tap() }
        shot("10-chats-after")
    }
}
