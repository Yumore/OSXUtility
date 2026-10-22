import SwiftUI

struct OSXClearView: View {
    @EnvironmentObject private var portsManager: PortsManager
    @StateObject private var moleManager = MoleManager()
    @State private var selectedTool: CleanupTool = .mole

    private enum CleanupTool: String, CaseIterable {
        case mole = "Mole Cleanup"
        case cacheCleaner = "Cache Cleaner"
    }

    var body: some View {
        VStack(spacing: 0) {
            Picker("Cleanup tool", selection: $selectedTool) {
                ForEach(CleanupTool.allCases, id: \.self) { tool in
                    Text(tool.rawValue).tag(tool)
                }
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 360)
            .padding(.horizontal, 24)
            .padding(.vertical, 14)

            Group {
                switch selectedTool {
                case .mole:
                    moleCleanup
                case .cacheCleaner:
                    BeagleXCacheCleanerView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color.surfacePrimary)
        .navigationTitle("OSXClear")
    }

    private var moleCleanup: some View {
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
        .task {
            await moleManager.installAndClean()
        }
        .onChange(of: moleManager.statusMessage) { _, message in
            portsManager.appendConsoleLog("[OSXClear] \(message)")
        }
        .onChange(of: moleManager.latestOutput) { _, output in
            guard !output.isEmpty else { return }
            portsManager.appendConsoleLog("[OSXClear] Mole output:\n\(output)")
        }
        .onChange(of: moleManager.operationError) { _, error in
            guard let error else { return }
            portsManager.appendConsoleLog("[OSXClear] Error: \(error)")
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
                Text("OSXClear")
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
