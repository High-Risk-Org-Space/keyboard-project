import AppKit
import InputMethodKit

let connectionName = "KbIme_Connection"
let bundleId = Bundle.main.bundleIdentifier ?? "com.kbime.inputmethod.KbIme"

let server = IMKServer(name: connectionName, bundleIdentifier: bundleId)
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
app.run()
