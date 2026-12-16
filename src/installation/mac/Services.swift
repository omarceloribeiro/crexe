import AppKit
import UniformTypeIdentifiers

// LaunchServices passes URLs. User input is never part of a shell command.
final class Services: NSObject, NSApplicationDelegate {
    private var handled = false

    private func launch(_ command: String, _ url: URL? = nil) {
        handled = true
        let task = Process()
        task.executableURL = Bundle.main.bundleURL.deletingLastPathComponent().appendingPathComponent("crexe")
        task.arguments = [command, "--ui"] + (url.map { ["--", $0.path] } ?? [])
        do { try task.run() }
        catch { NSAlert(error: error).runModal() }
    }

    func applicationWillFinishLaunching(_ notification: Notification) {
        NSApp.servicesProvider = self
        NSUpdateDynamicServices()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        // A Finder service may arrive just after application startup.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
            if !self.handled { self.launch("configure") }
        }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        launch("configure")
        return true
    }

    func application(_ sender: NSApplication, open urls: [URL]) {
        for url in urls where url.isFileURL && url.pathExtension.lowercased() == "crexe" {
            launch("exec", url)
        }
    }

    @objc func crexeAction(_ pasteboard: NSPasteboard, userData: String, error: AutoreleasingUnsafeMutablePointer<NSString?>) {
        handled = true
        guard let items = pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL],
              items.count == 1, let item = items.first else {
            error.pointee = "Selecione um único arquivo ou pasta local."
            return
        }
        if userData == "new" {
            guard (try? item.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true else {
                error.pointee = "Selecione uma pasta para criar a receita."
                return
            }
            NSApp.activate(ignoringOtherApps: true)
            let panel = NSSavePanel()
            panel.directoryURL = item
            panel.nameFieldStringValue = "Arquivo CREXE.crexe"
            panel.allowedContentTypes = [UTType(exportedAs: "org.crexe.recipe", conformingTo: .plainText)]
            guard panel.runModal() == .OK, let file = panel.url else { return }
            let destination = file.pathExtension.lowercased() == "crexe" ? file : file.appendingPathExtension("crexe")
            do {
                try Data().write(to: destination, options: .withoutOverwriting)
                launch("edit", destination)
            } catch let failure { NSAlert(error: failure).runModal() }
        } else if item.pathExtension.lowercased() == "crexe" {
            switch userData {
            case "configure", "open-installation": launch(userData)
            case "open-cache", "edit": launch(userData, item)
            default: break
            }
        }
    }
}

let services = Services()
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
app.delegate = services
app.run()
