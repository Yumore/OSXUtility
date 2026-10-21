import Foundation

@main
struct ApplicationCatalogSmoke {
    static func main() async throws {
        if CommandLine.arguments.contains("--live") {
            let result = try await ApplicationCatalog().scan()
            let managed = result.filter { $0.portName != nil }
            print("Found \(result.count) applications; \(managed.count) managed by MacPorts")
            return
        }

        let fileManager = FileManager.default
        let fixture = fileManager.temporaryDirectory
            .appendingPathComponent("MacPortsUtility-Applications-\(UUID().uuidString)")
        defer { try? fileManager.removeItem(at: fixture) }

        let applications = fixture.appendingPathComponent("Applications")
        let managed = applications.appendingPathComponent("Managed.app")
        let nested = applications.appendingPathComponent("Utilities/Nested.app")
        let unmanaged = applications.appendingPathComponent("Plain.app")
        let embedded = managed.appendingPathComponent("Contents/Resources/Embedded.app")

        for app in [managed, nested, unmanaged, embedded] {
            let contents = app.appendingPathComponent("Contents")
            try fileManager.createDirectory(at: contents, withIntermediateDirectories: true)
            let plist = try PropertyListSerialization.data(
                fromPropertyList: ["CFBundleName": app.deletingPathExtension().lastPathComponent],
                format: .xml,
                options: 0
            )
            try plist.write(to: contents.appendingPathComponent("Info.plist"))
        }

        let fakePort = fixture.appendingPathComponent("port")
        let script = """
        #!/bin/sh
        shift
        for path in "$@"; do
            case "$path" in
                */Managed.app/Contents/Info.plist) printf '%s is provided by: managed-port\\n' "$path" ;;
                */Nested.app/Contents/Info.plist) printf '%s is provided by: nested-port\\n' "$path" ;;
                *) printf '%s is not provided by a MacPorts port.\\n' "$path" ;;
            esac
        done
        """
        try script.write(to: fakePort, atomically: true, encoding: .utf8)
        try fileManager.setAttributes([.posixPermissions: 0o755], ofItemAtPath: fakePort.path)

        let result = try await ApplicationCatalog(
            applicationsURL: applications,
            portCommand: fakePort.path
        ).scan()

        precondition(result.count == 3, "Expected three top-level or nested apps")
        precondition(result.first { $0.name == "Managed" }?.portName == "managed-port")
        precondition(result.first { $0.name == "Nested" }?.portName == "nested-port")
        precondition(result.first { $0.name == "Plain" }?.portName == nil)
        precondition(!result.contains { $0.name == "Embedded" })
        print("ApplicationCatalog smoke test passed")
    }
}
