// Checks what VoiceOver hears from examples/spoken.rs: swift scripts/spoken.swift spoken
import ApplicationServices
import Foundation

let process = Process()
process.executableURL = URL(fileURLWithPath: CommandLine.arguments[1])
try process.run()
let app = AXUIElementCreateApplication(process.processIdentifier)

func value(_ thing: AXUIElement, _ name: String) -> AnyObject? {
    var value: AnyObject?
    return AXUIElementCopyAttributeValue(thing, name as CFString, &value) == .success ? value : nil
}

func inside(_ thing: AXUIElement) -> [AXUIElement] {
    let children = value(thing, kAXChildrenAttribute) as? [AXUIElement] ?? []
    return children.flatMap { [$0] + inside($0) }
}

func things() -> [AXUIElement] {
    let windows = value(app, kAXWindowsAttribute) as? [AXUIElement] ?? []
    return windows.flatMap(inside)
}

func role(_ thing: AXUIElement) -> String { value(thing, kAXRoleAttribute) as? String ?? "" }

func name(_ thing: AXUIElement) -> String {
    for attribute in [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute] {
        if let name = value(thing, attribute) as? String, !name.isEmpty { return name }
    }
    return ""
}

func show() {
    for thing in things() {
        print(role(thing), name(thing), value(thing, kAXValueAttribute) ?? "", value(thing, kAXEnabledAttribute) ?? "")
    }
}

func fail(_ what: String) -> Never {
    show()
    print("FAILED: \(what), trusted \(AXIsProcessTrusted())")
    process.terminate()
    exit(1)
}

func wait<Found>(_ what: String, _ check: () -> Found?) -> Found {
    for _ in 0..<80 {
        if let found = check() { return found }
        usleep(250_000)
    }
    fail(what)
}

func has(_ wanted: String, _ kind: String? = nil) -> AXUIElement {
    wait(wanted) { things().first { name($0) == wanted && (kind == nil || role($0) == kind) } }
}

func press(_ thing: AXUIElement) {
    let result = AXUIElementPerformAction(thing, kAXPressAction as CFString)
    if result != .success { fail("\(name(thing)) cannot be pressed: \(result.rawValue)") }
}

func isOn(_ thing: AXUIElement) -> Bool { (value(thing, kAXValueAttribute) as? NSNumber)?.boolValue == true }

_ = has("Controls")
show()
if value(has("Remove one"), kAXEnabledAttribute) as? Bool != false { fail("Remove one is on") }
press(has("Add one", kAXButtonRole))
_ = has("Pressed 1 times")
press(has("Wi-Fi", kAXCheckBoxRole))
_ = wait("Wi-Fi is on") { isOn(has("Wi-Fi", kAXCheckBoxRole)) ? true : nil }
_ = has("Volume", kAXSliderRole)
press(has("Row 30"))
_ = wait("Row 30 is chosen") { isOn(has("Row 30")) ? true : nil }
press(has("Ask"))
_ = has("Start over?")
if things().contains(where: { name($0) == "Add one" }) { fail("the dialog does not cover the rest") }
press(has("Cancel"))
_ = has("Add one")
print("ok")
process.terminate()
