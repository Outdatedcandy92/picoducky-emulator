import AppKit

var positive = false
var negative = false
let app = NSApplication.shared
var moves: [String] = []
// stop() only takes effect after the run loop handles another event.
func finish() {
    app.stop(nil)
    app.postEvent(NSEvent.otherEvent(with: .applicationDefined, location: .zero, modifierFlags: [],
        timestamp: 0, windowNumber: 0, context: nil, subtype: 0, data1: 0, data2: 0)!, atStart: true)
}
let previousApp = NSWorkspace.shared.frontmostApplication
app.setActivationPolicy(.regular)
let cursor = NSEvent.mouseLocation
let window = NSWindow(
    contentRect: NSRect(x: cursor.x - 180, y: cursor.y - 100, width: 360, height: 200),
    styleMask: [.titled], backing: .buffered, defer: false
)
window.title = "PicoDucky HID test: leave mouse still"
window.acceptsMouseMovedEvents = true
let monitor = NSEvent.addLocalMonitorForEvents(matching: .mouseMoved) { event in
    moves.append("\(event.deltaX),\(event.deltaY)")
    if window.isKeyWindow && event.window === window && abs(event.deltaY) < abs(event.deltaX) {
        if event.deltaX > 0 { positive = true }
        if positive && event.deltaX < 0 { negative = true }
        if positive && negative { finish() }
    }
    return event
}
window.makeKeyAndOrderFront(nil)
app.activate(ignoringOtherApps: true)
let ready = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: false) { _ in
    guard window.isKeyWindow else {
        print("Could not focus HID test window")
        finish()
        return
    }
    print("READY")
    fflush(stdout)
}
let timeout = Timer.scheduledTimer(withTimeInterval: 10, repeats: false) { _ in finish() }
app.run()
ready.invalidate()
timeout.invalidate()
if let monitor { NSEvent.removeMonitor(monitor) }
window.orderOut(nil)
previousApp?.activate(options: [])
guard positive && negative else {
    print("Missing focused-window mouse events (right=\(positive), left=\(negative)); deltas: \(moves)")
    exit(1)
}
print("HID_VERIFIED")
