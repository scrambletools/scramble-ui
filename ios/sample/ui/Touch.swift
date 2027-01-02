import XCTest

final class Touch: XCTestCase {
    let given = ProcessInfo.processInfo.environment
    let sample = XCUIApplication(bundleIdentifier: "tools.scramble.sample")
    let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    var heard = 0

    var isPhone: Bool { given["KIND"] == "iPhone" }

    override func setUp() {
        continueAfterFailure = true
        XCUIDevice.shared.orientation = .portrait
        end()
        start()
        hears("^insets top [1-9]")
    }

    override func tearDown() {
        shot(name.filter { $0.isLetter })
        XCTAssertNotEqual(sample.state, .notRunning, "the sample ended")
    }

    /// A simulator now and then takes too long to start an app.
    func start() {
        let slow = XCTExpectedFailure.Options()
        slow.isStrict = false
        slow.issueMatcher = { $0.compactDescription.contains("Timed out attempting to launch") }
        XCTExpectFailure("the simulator was slow", options: slow) { sample.launch() }
        if sample.state != .runningForeground {
            sample.launch()
        }
    }

    func end() {
        sample.terminate()
        _ = sample.wait(for: .notRunning, timeout: 10)
        try? FileManager.default.removeItem(atPath: given["SAID"]!)
        heard = 0
    }

    func said() -> [String] {
        let file = given["SAID"]!
        let said = (try? String(contentsOfFile: file, encoding: .utf8)) ?? ""
        return said.split(separator: "\n").map(String.init)
    }

    /// Waits for a line since the last one it found.
    @discardableResult
    func hears(_ what: String, _ wait: Double = 20, line: UInt = #line) -> String {
        let until = Date().addingTimeInterval(wait)
        repeat {
            let lines = said()
            if let found = lines.dropFirst(heard).firstIndex(where: { $0.range(of: what, options: .regularExpression) != nil }) {
                heard = found + 1
                return lines[found]
            }
            Thread.sleep(forTimeInterval: 0.3)
        } while Date() < until
        shot("line-\(line)")
        XCTFail("the sample did not say \(what), but \(said().suffix(12))", line: line)
        return ""
    }

    func shot(_ name: String) {
        let file = "\(given["SHOTS"]!)/\(given["KIND"]!)-\(name).png"
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: file))
    }

    func rest(_ time: Double) { Thread.sleep(forTimeInterval: time) }

    /// By the names a screen reader tells.
    func press(_ button: String, line: UInt = #line) {
        let button = sample.buttons[button].firstMatch
        if !button.waitForExistence(timeout: 10) {
            shot("line-\(line)")
            XCTFail("a screen reader finds no \(button): \(sample.debugDescription)", line: line)
            return
        }
        button.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    }

    func field(_ label: String) -> XCUICoordinate {
        let name = sample.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 10), "a screen reader finds no field: \(sample.debugDescription)")
        return name.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: 25, dy: 0))
    }

    func choose(_ item: String, in label: String = "Type here", line: UInt = #line) {
        field(label).press(forDuration: 1)
        let choice = sample.descendants(matching: .any).matching(NSPredicate(format: "label == %@", item)).firstMatch
        if !choice.waitForExistence(timeout: 5) {
            shot("line-\(line)")
            XCTFail("the menu has no \(item): \(sample.debugDescription)", line: line)
            return
        }
        choice.tap()
    }

    func testTyping() {
        field("Type here").tap()
        hears("^insets top [0-9.]+ bottom [2-9][0-9]{2}")
        rest(1)
        shot("keyboard")
        let search = sample.keyboards.buttons.matching(NSPredicate(format: "label ==[c] 'search'")).firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5), "Enter does not say Search")
        sample.typeText("Hello")
        hears("^typed \"Hello\"")
        choose("Cut")
        hears("^typed \"\"")
        choose("Paste")
        hears("^typed \"Hello\"")
        choose("Copy")
        sample.typeText("a")
        hears("^typed \"a\"")
    }

    func key(_ label: String, line: UInt = #line) {
        let same = NSPredicate(format: "label ==[c] %@ OR identifier ==[c] %@", label, label)
        let keyboard = sample.keyboards.descendants(matching: .any).matching(same).firstMatch
        // The key for the next keyboard is below the others, outside what iOS calls the keyboard.
        let key = keyboard.exists ? keyboard : sample.descendants(matching: .any).matching(same).firstMatch
        if !key.waitForExistence(timeout: 5) {
            shot("line-\(line)")
            let keys = sample.keyboards.firstMatch.debugDescription.replacingOccurrences(of: "\n", with: " ")
            XCTFail("no key \(label): \(keys)", line: line)
            return
        }
        key.tap()
    }

    func testComposing() {
        field("Type here").tap()
        hears("^insets top [0-9.]+ bottom [2-9][0-9]{2}")
        rest(1)
        if isPhone {
            key("a")
            key("b")
            sample.typeText(" ")
        } else {
            sample.typeText("Ab ")
        }
        // iOS has the first letter of a sentence large, as it knows what is before it.
        hears("^typed \"Ab \"")
        if isPhone {
            key("Next keyboard")
            rest(2)
        }
        key("k")
        hears("^composing \".\" Some")
        key("a")
        hears("^composing \"か\" Some\\(3\\.\\.3\\)")
        rest(1)
        shot("composing")
        XCTAssertFalse(said().contains("typed \"Ab k\""), "a letter was typed before it was done")
        key("delete")
        hears("^composing \"\" None")
        key("k")
        key("i")
        hears("^composing \"き\"")
        sample.typeText("\n")
        hears("^typed \"Ab き\"")
        sample.typeText("b")
        hears("^typed \"Ab きb\"")
    }

    func testOwnField() {
        sample.open(URL(string: "sample:own")!)
        hears("^own true")
        field("Edit here").tap()
        hears("^insets top [0-9.]+ bottom [2-9][0-9]{2}")
        rest(1)
        let search = sample.keyboards.buttons.matching(NSPredicate(format: "label ==[c] 'search'")).firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5), "Enter does not say Search")
        sample.typeText("Hello")
        hears("^edited \"Hello\"")
        choose("Cut", in: "Edit here")
        hears("^edited \"\"")
        choose("Paste", in: "Edit here")
        hears("^edited \"Hello\"")
        choose("Copy", in: "Edit here")
        sample.typeText("a")
        hears("^edited \"a\"")
    }

    func testLines() {
        // The editor takes the field's place and has no name.
        let place = field("Type here").screenPoint
        sample.open(URL(string: "sample:lines")!)
        hears("^lines true")
        sample.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: place.x, dy: place.y)).tap()
        hears("^insets top [0-9.]+ bottom [2-9][0-9]{2}")
        rest(1)
        shot("lines")
        sample.typeText("One")
        let enter = sample.keyboards.buttons.matching(NSPredicate(format: "label ==[c] 'return'")).firstMatch
        XCTAssertTrue(enter.waitForExistence(timeout: 5), "Enter does not say return")
        enter.tap()
        sample.typeText("two")
        hears("^wrote \"One\\\\ntwo\"")
    }

    func testKeys() {
        sample.typeKey("n", modifierFlags: .command)
        hears("^key Character\\(\"n\"\\) Character\\(\"n\"\\) None Modifiers\\(CTRL\\)")
        sample.typeKey("z", modifierFlags: [.command, .shift])
        hears("^key Character\\(\"z\"\\) .* None Modifiers\\((SHIFT \\| CTRL|CTRL \\| SHIFT)\\)")
        sample.typeKey(.downArrow, modifierFlags: [])
        hears("^key Named\\(ArrowDown\\) .*Modifiers\\(0x0\\)")
        sample.typeKey("j", modifierFlags: [])
        hears("^key Character\\(\"j\"\\) Character\\(\"j\"\\) Some\\(\"j\"\\)")
        field("Type here").tap()
        rest(2)
        sample.typeText("Hello you")
        hears("^typed \"Hello you\"")
        sample.typeKey(.leftArrow, modifierFlags: [.option, .shift])
        sample.typeKey("x", modifierFlags: .command)
        hears("^typed \"Hello \"")
        sample.typeKey("v", modifierFlags: .command)
        hears("^typed \"Hello you\"")
        // typeKey sends no Delete.
        sample.typeText("\u{8}")
        hears("^typed \"Hello yo\"")
        sample.typeKey(.leftArrow, modifierFlags: .command)
        sample.typeKey("o", modifierFlags: .shift)
        hears("^typed \"OHello yo\"")
        sample.typeKey("a", modifierFlags: .command)
        sample.typeText("\u{8}")
        hears("^typed \"\"")
    }

    func testPointer() {
        guard XCUIDevice.shared.supportsPointerInteraction else { return }
        let button = sample.buttons["Stay awake"].firstMatch
        XCTAssertTrue(button.waitForExistence(timeout: 10), "a screen reader finds no button")
        let (start, middle) = (said().count, CGVector(dx: 0.5, dy: 0.5))
        // Simulators lose some or all of these.
        for other in ["Sideways", "Stay awake", "Sideways", "Stay awake"] where !said().dropFirst(start).contains(where: { $0.hasPrefix("pointer ") }) {
            sample.buttons[other].firstMatch.hover()
            rest(1)
        }
        button.coordinate(withNormalizedOffset: middle).click()
        let before = heard
        hears("^mouse ButtonPressed\\(Left\\)")
        heard = before
        hears("^awake true")
        button.coordinate(withNormalizedOffset: middle).rightClick()
        hears("^mouse ButtonPressed\\(Right\\)")
        hears("^mouse ButtonReleased\\(Right\\)")
        button.coordinate(withNormalizedOffset: middle).scroll(byDeltaX: 0, deltaY: -60)
        hears("^mouse WheelScrolled .*Pixels .*y: -?[1-9]")
        XCTAssertFalse(said().dropFirst(start).contains("finger"), "the pointer is a finger")
        press("Stay awake")
        hears("^finger")
    }

    func testTurning() {
        XCUIDevice.shared.orientation = .landscapeLeft
        hears("^event Turned")
        hears(isPhone ? "^insets top 0 bottom [0-9.]+ left [1-9][0-9.]* right [1-9]" : "^window [0-9]{4}")
        rest(1)
        shot("turned")
        XCUIDevice.shared.orientation = .portrait
        hears("^event Turned\\(0\\)")
    }

    func testFullScreen() {
        press("Full screen")
        rest(1)
        shot("full")
        press("Full screen")
        rest(1)
        // An iPad turns only as it is held.
        guard isPhone else { return }
        press("Sideways")
        hears("^event Turned\\([13]\\)")
        rest(1)
        shot("sideways")
        press("Sideways")
    }

    func testColors() {
        heard = 0
        hears("^dark false")
    }

    func testSmallParts() {
        press("Keep a secret")
        hears("^secrets good")
        press("Stay awake")
        hears("^awake true")
        press("Stay awake")
        hears("^awake false")
        press("Save")
        hears("^saved Some\\(\"sample")
        press("Open a link")
        let before = heard
        hears("^link Ok")
        heard = before
        hears("^event Leaving")
        sample.activate()
    }

    func testAsking() {
        press("Ask for the camera")
        rest(3)
        // A new simulator can lose its first touch.
        if !said().contains(where: { $0.hasPrefix("had camera") }) {
            print("the first touch did nothing")
            press("Ask for the camera")
        }
        hears("^had camera NotAsked")
        let allow = system.alerts.buttons.element(boundBy: 1)
        XCTAssertTrue(allow.waitForExistence(timeout: 10), "iOS does not ask")
        allow.tap()
        hears("^camera true Allowed")
    }

    func testOpened() {
        sample.open(URL(string: "sample:awake")!)
        hears("^awake true")
        end()
        sample.open(URL(string: "sample:awake")!)
        hears("^started")
        hears("^awake true")
    }

    func testPhotos() {
        press("Pick a photo")
        let photo = sample.images["PXGGridLayout-Info"].firstMatch
        XCTAssertTrue(photo.waitForExistence(timeout: 30), "the photo library shows nothing")
        rest(1)
        photo.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        hears("^picked 1")
        hears("^opened Some.* of [1-9][0-9]* bytes")
    }

    private func cell(_ name: String) -> XCUIElement {
        sample.cells.matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch
    }

    private func enabled(_ button: XCUIElement) -> Bool {
        let there = NSPredicate(format: "exists == true AND enabled == true")
        let wait = XCTNSPredicateExpectation(predicate: there, object: button)
        return XCTWaiter.wait(for: [wait], timeout: 10) == .completed
    }

    private func openSaved(_ name: String) -> Bool {
        press("Pick either")
        shot("either")
        press("Files")
        let file = cell(name)
        for _ in 0..<3 where !file.waitForExistence(timeout: 15) && cell("Sample").exists {
            cell("Sample").tap()
        }
        XCTAssertTrue(file.waitForExistence(timeout: 15), "the files show no \(name): \(sample.debugDescription)")
        rest(2)
        file.tap()
        let open = sample.buttons["Open"].firstMatch
        if !enabled(open) {
            file.tap()
        }
        XCTAssertTrue(enabled(open), "no Open: \(sample.debugDescription)")
        shot("files")
        open.tap()
        return open.waitForNonExistence(timeout: 10)
    }

    /// A new simulator hands no app the first files that are picked.
    func testFiles() {
        for number in 1...6 {
            let name = number == 1 ? "sample" : "sample \(number)"
            press("Save")
            hears("^saved Some\\(\"\(name).txt\"\\)")
            if openSaved(name) {
                hears("^picked 1")
                hears("^kept true")
                hears("^opened Some\\(\"\(name).txt\"\\) of 10 bytes")
                reopens(name)
                return
            }
            end()
            start()
        }
        XCTFail("the picker hands over no file")
    }

    private func reopens(_ name: String) {
        let folder = URL(fileURLWithPath: given["SAID"]!).deletingLastPathComponent()
        let (before, after) = (folder.appendingPathComponent("\(name).txt"), folder.appendingPathComponent("moved.txt"))
        end()
        XCTAssertNoThrow(try FileManager.default.moveItem(at: before, to: after))
        sample.open(URL(string: "sample:reopen")!)
        hears("^reopened \"moved.txt\" of 10 bytes, folder true")
    }

    func testNothingPicked() {
        press("Pick files")
        let cancel = sample.buttons["Cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 10), "the files have no Cancel")
        cancel.tap()
        hears("^picked 0")
    }
}
