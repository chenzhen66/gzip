import Cocoa
import FinderSync

@objc(FinderSync)
class FinderSync: FIFinderSync {
    private let archiveExts: Set<String> = ["zip", "zipx", "jar", "7z", "rar", "tar", "tgz", "gz", "bz2", "tbz2", "xz", "txz", "zst", "tzst", "001"]

    override init() {
        super.init()
        FIFinderSyncController.default().directoryURLs = [URL(fileURLWithPath: "/")]
    }

    private func icon() -> NSImage? {
        // The icon is bundled inside the extension itself (sandboxed extensions may not
        // read the containing app's Resources folder).
        if let url = Bundle.main.url(forResource: "icon", withExtension: "png"),
           let img = NSImage(contentsOf: url) {
            let copy = img.copy() as! NSImage
            copy.size = NSSize(width: 16, height: 16)
            copy.isTemplate = false
            return copy
        }
        return nil
    }

    private func selectedPaths() -> [String] {
        let urls = FIFinderSyncController.default().selectedItemURLs() ?? []
        return urls.map { $0.path }
    }

    override func menu(for menuKind: FIMenuKind) -> NSMenu? {
        guard menuKind == .contextualMenuForItems || menuKind == .contextualMenuForContainer else { return nil }
        let menu = NSMenu(title: "")
        let img = icon()
        let paths = selectedPaths()
        guard !paths.isEmpty else { return nil }
        let archivesOnly = paths.allSatisfy { archiveExts.contains(($0 as NSString).pathExtension.lowercased()) }

        func add(_ title: String, _ action: Selector) {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
            item.image = img
            item.target = self
            item.isEnabled = true
            menu.addItem(item)
        }

        if paths.count == 1 && archivesOnly {
            add("解压到当前文件夹", #selector(extractArchive(_:)))
            add("用轻zip打开", #selector(openArchive(_:)))
        } else {
            add("用轻zip压缩为 ZIP", #selector(compressZip(_:)))
            add("用轻zip压缩为 7Z", #selector(compress7z(_:)))
            add("添加到压缩文件 (轻zip)", #selector(compressDefault(_:)))
        }
        return menu
    }

    private func writeRequest(action: String, format: String?, paths: [String]) {
        guard !paths.isEmpty else { return }
        let fm = FileManager.default
        guard let support = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first else { return }
        let dir = support.appendingPathComponent("com.phanthy.qzip/requests", isDirectory: true)
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        var lines = [action]
        if let f = format { lines.append("format=\(f)") }
        lines.append(contentsOf: paths)
        let name = "\(Int(Date().timeIntervalSince1970 * 1000))-\(ProcessInfo.processInfo.processIdentifier)-\(UInt32.random(in: 0...UInt32.max)).req"
        let text = lines.joined(separator: "\n") + "\n"
        try? text.write(to: dir.appendingPathComponent(name), atomically: true, encoding: .utf8)
        // Launch or activate the containing qzip.app (inside the sandbox, NSWorkspace is the supported way).
        let appex = Bundle.main.bundleURL
        let app = appex.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let config = NSWorkspace.OpenConfiguration()
        config.activates = true
        NSWorkspace.shared.openApplication(at: app, configuration: config, completionHandler: nil)
    }

    @objc func compressZip(_ sender: AnyObject?) { writeRequest(action: "compress", format: "zip", paths: selectedPaths()) }
    @objc func compress7z(_ sender: AnyObject?) { writeRequest(action: "compress", format: "7z", paths: selectedPaths()) }
    @objc func compressDefault(_ sender: AnyObject?) { writeRequest(action: "compress", format: nil, paths: selectedPaths()) }
    @objc func openArchive(_ sender: AnyObject?) { writeRequest(action: "open", format: nil, paths: selectedPaths()) }
    @objc func extractArchive(_ sender: AnyObject?) { writeRequest(action: "extract", format: nil, paths: selectedPaths()) }
}
