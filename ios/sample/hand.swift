import CoreGraphics
import Foundation

var at = CGEvent(source: nil)!.location
func post(_ type: CGEventType, _ to: CGPoint, _ button: CGMouseButton = .left) {
    let event = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: to, mouseButton: button)!
    event.setIntegerValueField(.mouseEventDeltaX, value: Int64(to.x - at.x))
    event.setIntegerValueField(.mouseEventDeltaY, value: Int64(to.y - at.y))
    event.post(tap: .cghidEventTap)
    at = to
    usleep(30_000)
}
let words = CommandLine.arguments.dropFirst().map { $0 }
let to = CGPoint(x: Double(words[1])!, y: Double(words[2])!)
switch words[0] {
case "move":
    let from = at
    for step in 1...20 {
        let part = Double(step) / 20
        post(.mouseMoved, CGPoint(x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part))
    }
case "click":
    post(.leftMouseDown, to)
    post(.leftMouseUp, to)
case "right":
    post(.rightMouseDown, to, .right)
    post(.rightMouseUp, to, .right)
case "scroll":
    for _ in 1...5 {
        CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: -20, wheel2: 0, wheel3: 0)!.post(tap: .cghidEventTap)
        usleep(30_000)
    }
default: fatalError()
}
print("pointer of the Mac", at)
