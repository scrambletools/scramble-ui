import XCTest

final class Picker: XCTestCase {
    let given = ProcessInfo.processInfo.environment
    let middle = CGVector(dx: 0.5, dy: 0.5)

    func shot(_ name: String) {
        let file = "\(given["SHOTS"]!)/\(given["KIND"]!)-\(name).png"
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: file))
    }

    func seen(_ app: XCUIApplication) -> String {
        let cells = app.cells.allElementsBoundByIndex.prefix(9).map { "\($0.label) \($0.frame)" }
        let bars = app.navigationBars.allElementsBoundByIndex.map(\.identifier)
        return "cells \(cells) bars \(bars) keyboards \(app.keyboards.count)"
    }

    func named(_ app: XCUIApplication, _ name: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch
    }

    func open(_ app: XCUIApplication, _ name: String) {
        func folder() -> XCUIElement {
            app.cells.matching(NSPredicate(format: "label BEGINSWITH 'Sample'")).firstMatch
        }
        Thread.sleep(forTimeInterval: 4)
        print("plain \(name) at first: \(seen(app))")
        for label in ["Browse", "On My iPhone"] where !folder().exists {
            let place = named(app, label)
            print("plain \(name) goes to \(label): \(place.exists)")
            if place.exists { place.tap() }
            Thread.sleep(forTimeInterval: 3)
        }
        for (way, tap) in [
            ("picture", { folder().coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25)).tap() }),
            ("name", { folder().coordinate(withNormalizedOffset: self.middle).tap() }),
            ("element", { folder().tap() }),
            ("twice", { folder().coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25)).doubleTap() }),
        ] as [(String, () -> Void)] where folder().exists {
            tap()
            for wait in [0.3, 1, 3] {
                Thread.sleep(forTimeInterval: wait)
                print("plain \(name) \(way) after \(wait): \(seen(app))")
            }
            shot("\(name)-\(way)")
        }
        print("plain \(name) \(folder().exists ? "FAILED" : "opens")")
    }

    func testPlain() {
        for button in ["Items", "Data", "Text"] {
            let app = XCUIApplication(bundleIdentifier: "tools.scramble.plain")
            app.launch()
            app.buttons[button].firstMatch.tap()
            open(app, button)
            app.terminate()
        }
    }

    func testFilesApp() {
        let app = XCUIApplication(bundleIdentifier: "com.apple.DocumentsApp")
        app.launch()
        open(app, "files")
        app.terminate()
    }

    func testSample() {
        let app = XCUIApplication(bundleIdentifier: "tools.scramble.sample")
        app.launch()
        Thread.sleep(forTimeInterval: 4)
        app.buttons["Save"].firstMatch.coordinate(withNormalizedOffset: middle).tap()
        Thread.sleep(forTimeInterval: 2)
        app.buttons["Pick files"].firstMatch.coordinate(withNormalizedOffset: middle).tap()
        open(app, "sample")
        app.terminate()
    }
}
