import SwiftUI

struct ClearOSXView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @StateObject private var moleManager = MoleManager()

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                header
                statusCard

                if !moleManager.operationOutput.isEmpty {
                    outputCard
                }

                if let error = moleManager.operationError {
                    Text(error)
                        .font(.subheadline)
                        .foregroundStyle(Color.statusWarning)
                        .textSelection(.enabled)
                        .padding(16)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
                }
            }
            .frame(maxWidth: 900, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .navigationTitle("ClearOSX")
        .task {
            await moleManager.installAndClean()
        }
        .onChange(of: moleManager.statusMessage) { _, message in
            portsManager.appendConsoleLog("[ClearOSX] \(message)")
        }
        .onChange(of: moleManager.latestOutput) { _, output in
            guard !output.isEmpty else { return }
            portsManager.appendConsoleLog("[ClearOSX] Mole output:\n\(output)")
        }
        .onChange(of: moleManager.operationError) { _, error in
            guard let error else { return }
            portsManager.appendConsoleLog("[ClearOSX] Error: \(error)")
        }
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(systemName: "sparkles")
                .font(.system(size: 30))
                .foregroundStyle(Color.brandPrimary)
                .frame(width: 56, height: 56)
                .background(Color.brandPrimary.opacity(0.12), in: RoundedRectangle(cornerRadius: 14))

            VStack(alignment: .leading, spacing: 4) {
                Text("ClearOSX")
                    .font(.largeTitle.bold())
                    .foregroundStyle(Color.textPrimary)
                Text("Opening this page runs `mo clean`; Mole permanently removes selected files.")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }

            Spacer()

            if moleManager.didFinish {
                Button {
                    Task { await moleManager.installAndClean() }
                } label: {
                    Label("Run Again", systemImage: "arrow.clockwise")
                }
                .buttonStyle(.themeSecondary)
                .disabled(moleManager.isRunning)
            }
        }
    }

    private var statusCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 10) {
                if moleManager.isRunning {
                    ProgressView()
                        .controlSize(.small)
                } else if moleManager.operationError == nil && moleManager.didFinish {
                    Image(systemName: "checkmark.circle.fill")
                        .foregroundStyle(Color.statusSuccess)
                } else if moleManager.operationError != nil {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(Color.statusWarning)
                }

                Text(moleManager.statusMessage)
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)

                Spacer()
            }

            if let path = moleManager.molePath {
                Text("Mole: \(path)")
                    .font(.caption.monospaced())
                    .foregroundStyle(Color.textSecondary)
                    .textSelection(.enabled)
            }
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }

    private var outputCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label("Execution Log", systemImage: "terminal")
                .font(.headline)
                .foregroundStyle(Color.textPrimary)

            ScrollView {
                Text(moleManager.operationOutput)
                    .font(.system(.caption, design: .monospaced))
                    .foregroundStyle(Color.textSecondary)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(minHeight: 120, maxHeight: 360)
        }
        .padding(18)
        .background(Color.surfaceElevated, in: RoundedRectangle(cornerRadius: 14))
    }
}
