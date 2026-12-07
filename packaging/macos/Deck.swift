// Deck.app: deck as an app of its own on macOS.
//
// Deck.app stays in the Dock and the app switcher as "Deck" and runs `deck` in a Ghostty
// instance of its own. That instance reads the user's Ghostty config, hides its titlebar,
// its window buttons and its own Dock icon, and quits when deck's window closes. Deck.app
// brings that window forward when it is activated, and quits with it.
import AppKit

let ghosttyID = "com.mitchellh.ghostty"

final class AppDelegate: NSObject, NSApplicationDelegate {
    var ghostty: NSRunningApplication?
    // macOS posts no termination notification for a hidden (accessory) app, so Deck.app
    // watches the instance itself.
    var watch: NSKeyValueObservation?
    var quitting = false

    func applicationDidFinishLaunching(_ note: Notification) {
        guard let ghosttyURL = NSWorkspace.shared.urlForApplication(withBundleIdentifier: ghosttyID) else {
            return fail("Deck needs Ghostty", "Install Ghostty from ghostty.org, then open Deck again.")
        }
        // The login shell can be slow: look for deck off the main thread.
        DispatchQueue.global().async {
            let deck = self.findDeck()
            DispatchQueue.main.async {
                guard let deck else {
                    return self.fail("deck was not found", "Install deck (`deck` on your shell's PATH), then open Deck again.")
                }
                self.launch(ghosttyURL, deck)
            }
        }
    }

    func launch(_ ghosttyURL: URL, _ deck: String) {
        let config = NSWorkspace.OpenConfiguration()
        config.createsNewApplicationInstance = true
        config.activates = true
        config.arguments = [
            "--macos-titlebar-style=hidden",
            "--macos-hidden=always",
            "--window-save-state=never",
            "--confirm-close-surface=false",
            "--wait-after-command=false",
            "--quit-after-last-window-closed=true",
            "--window-padding-x=0",
            "--window-padding-y=0",
            // The client brings Deck.app forward, not the user's other Ghostty.
            "--env=DECK_APP=\(Bundle.main.bundleIdentifier ?? "")",
            // deck runs in the user's login, interactive shell, so it gets the environment
            // (PATH and the rest) a Ghostty tab has; Ghostty alone passes launchd's.
            "-e", userShell(), "-l", "-i", "-c", "exec '\(deck.replacingOccurrences(of: "'", with: "'\\''"))'",
        ]
        NSWorkspace.shared.openApplication(at: ghosttyURL, configuration: config) { app, error in
            DispatchQueue.main.async {
                guard let app else {
                    return self.fail("Ghostty did not start", error?.localizedDescription ?? "")
                }
                self.ghostty = app
                self.watch = app.observe(\.isTerminated, options: [.initial, .new]) { app, _ in
                    guard app.isTerminated else { return }
                    DispatchQueue.main.async {
                        self.ghostty = nil
                        if !self.quitting { NSApp.terminate(nil) }
                    }
                }
            }
        }
    }

    // A Dock click, the app switcher, or Deck.app opened again: bring deck's window forward.
    func applicationDidBecomeActive(_ note: Notification) { forward() }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        forward()
        return false
    }

    func applicationWillTerminate(_ note: Notification) {
        quitting = true
        ghostty?.terminate()
    }

    func forward() {
        guard let app = ghostty, !app.isTerminated else { return }
        app.unhide()
        if #available(macOS 14.0, *) {
            NSApp.yieldActivation(to: app)
            app.activate()
        } else {
            app.activate(options: [.activateIgnoringOtherApps])
        }
    }

    // The user's login shell, as the user database records it.
    func userShell() -> String {
        if let entry = getpwuid(getuid()), let shell = entry.pointee.pw_shell {
            let path = String(cString: shell)
            if FileManager.default.isExecutableFile(atPath: path) { return path }
        }
        return ProcessInfo.processInfo.environment["SHELL"] ?? "/bin/zsh"
    }

    // `deck` in its usual install places, else wherever the user's login shell finds it.
    func findDeck() -> String? {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        for path in ["\(home)/.local/bin/deck", "/opt/homebrew/bin/deck", "/usr/local/bin/deck"]
        where FileManager.default.isExecutableFile(atPath: path) {
            return path
        }
        let shell = userShell()
        let process = Process()
        process.executableURL = URL(fileURLWithPath: shell)
        process.arguments = ["-l", "-i", "-c", "command -v deck"]
        // As in deck's window, so startup files that test DECK_APP behave the same.
        var environment = ProcessInfo.processInfo.environment
        environment["DECK_APP"] = Bundle.main.bundleIdentifier ?? ""
        process.environment = environment
        let out = Pipe()
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = out
        process.standardError = FileHandle.nullDevice
        guard (try? process.run()) != nil else { return nil }
        // Read while the shell runs (a full pipe would block it), and give the read and the
        // exit 5 seconds together: a login shell that hangs, or leaves a child holding the
        // pipe, must not keep Deck from starting.
        var data = Data()
        let done = DispatchSemaphore(value: 0)
        DispatchQueue.global().async {
            data = out.fileHandleForReading.readDataToEndOfFile()
            done.signal()
        }
        guard done.wait(timeout: .now() + 5) == .success else {
            process.terminate()
            return nil
        }
        process.waitUntilExit()
        let text = String(decoding: data, as: UTF8.self)
        let path = text.split(separator: "\n").last.map(String.init) ?? ""
        let found = path.trimmingCharacters(in: .whitespaces)
        return process.terminationStatus == 0 && FileManager.default.isExecutableFile(atPath: found)
            && found.hasPrefix("/") ? found : nil
    }

    func fail(_ title: String, _ text: String) {
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = text
        alert.runModal()
        NSApp.terminate(nil)
    }
}

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
