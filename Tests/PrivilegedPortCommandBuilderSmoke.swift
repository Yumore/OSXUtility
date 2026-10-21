import AppKit

@main
struct PrivilegedPortCommandBuilderSmoke {
    static func main() {
        let builder = PrivilegedPortCommandBuilder(portCommand: "/opt/local/bin/port")
        let portNames = ["libarchive", "p5.34-cpanel-json-xs"]
        let commands = ["install", "uninstall", "upgrade", "clean --all"]
            .map { builder.command(action: $0, portNames: portNames) }
        let cleanup = "\(builder.command(action: "uninstall", portNames: portNames))"
            + " && if \(builder.command(action: "clean --all", portNames: portNames)); then echo CLEANED; else echo FAILED; fi"

        for command in commands + [cleanup, "/opt/local/bin/port upgrade outdated", "/opt/local/bin/port selfupdate"] {
            var errorInfo: NSDictionary?
            let script = NSAppleScript(source: builder.script(for: command))!
            precondition(script.compileAndReturnError(&errorInfo), "AppleScript failed: \(String(describing: errorInfo))")
        }

        let argument = "a'b\"c\\d"
        let printBuilder = PrivilegedPortCommandBuilder(portCommand: "/usr/bin/printf")
        let printCommand = printBuilder.command(action: "%s", portNames: [argument])
        let unprivilegedScript = printBuilder.script(for: printCommand)
            .replacingOccurrences(of: " with administrator privileges", with: "")
        var errorInfo: NSDictionary?
        let output = NSAppleScript(source: unprivilegedScript)!.executeAndReturnError(&errorInfo)
        precondition(errorInfo == nil, "Shell quoting failed: \(String(describing: errorInfo))")
        precondition(output.stringValue == argument, "Argument changed while crossing AppleScript and shell")

        print("Privileged command quoting smoke test passed")
    }
}
