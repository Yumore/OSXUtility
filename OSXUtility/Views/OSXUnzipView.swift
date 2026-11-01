import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct OSXUnzipView: View {
    @EnvironmentObject private var manager: OSXUnzipManager
    @EnvironmentObject private var portsManager: PortsManager
    @State private var showingArchivePicker = false
    @State private var showingDestinationPicker = false

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider()
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color.surfacePrimary)
        .navigationTitle("OSXUnzip")
        .fileImporter(
            isPresented: $showingArchivePicker,
            allowedContentTypes: [.data],
            allowsMultipleSelection: false,
            onCompletion: handleArchiveSelection
        )
        .fileImporter(
            isPresented: $showingDestinationPicker,
            allowedContentTypes: [.folder],
            allowsMultipleSelection: false,
            onCompletion: handleDestinationSelection
        )
    }

    private var header: some View {
        HStack {
            VStack(alignment: .leading, spacing: 4) {
                Text("OSXUnzip")
                    .font(.title2.weight(.semibold))
                    .foregroundStyle(Color.textPrimary)
                Text("Extract archives on this Mac")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }

            Spacer()

            Button {
                manager.registerDefaultHandler(using: portsManager)
            } label: {
                Label("Set as Default Extractor", systemImage: "arrow.down.doc")
            }
            .buttonStyle(.themeSecondary)
            .disabled(manager.isExtracting || manager.isRegisteringDefaultHandler)
        }
        .padding(20)
        .background(Color.surfacePrimary)
    }

    @ViewBuilder
    private var content: some View {
        if let archive = manager.selectedArchive {
            archiveDetails(archive)
        } else {
            emptyState
        }
    }

    private var emptyState: some View {
        VStack(spacing: 18) {
            Image(systemName: "archivebox")
                .font(.system(size: 48, weight: .light))
                .foregroundStyle(Color.brandPrimary)
            Text("Open an archive to extract")
                .font(.title3.weight(.semibold))
                .foregroundStyle(Color.textPrimary)
            Text("ZIP, 7Z, RAR, TAR and other supported formats")
                .font(.subheadline)
                .foregroundStyle(Color.textSecondary)
            Button("Choose Archive…") {
                showingArchivePicker = true
            }
            .buttonStyle(.themePrimary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func archiveDetails(_ archive: URL) -> some View {
        VStack(alignment: .leading, spacing: 18) {
            GroupBox("Selected Archive") {
                VStack(alignment: .leading, spacing: 10) {
                    Label(archive.lastPathComponent, systemImage: "archivebox.fill")
                        .font(.headline)
                        .lineLimit(2)
                        .foregroundStyle(Color.textPrimary)
                    Text(archive.path)
                        .font(.caption)
                        .textSelection(.enabled)
                        .foregroundStyle(Color.textSecondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 4)
            }

            GroupBox("Extraction Folder") {
                VStack(alignment: .leading, spacing: 10) {
                    Text(manager.displayedDestination?.path ?? "—")
                        .font(.caption)
                        .textSelection(.enabled)
                        .foregroundStyle(Color.textSecondary)
                    Button("Choose Parent Folder…") {
                        showingDestinationPicker = true
                    }
                    .buttonStyle(.themeSecondary)
                    .disabled(manager.isExtracting)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 4)
            }

            if manager.isExtracting {
                ProgressView(value: manager.progress)
                    .progressViewStyle(.linear)
                Label(manager.statusMessage, systemImage: "arrow.down.circle")
                    .font(.subheadline)
                    .foregroundStyle(Color.textSecondary)
            }

            if let resultMessage = manager.resultMessage {
                Text(resultMessage)
                    .font(.subheadline)
                    .foregroundStyle(manager.isShowingError ? Color.statusError : Color.textSecondary)
                    .textSelection(.enabled)
            }

            if let defaultHandlerMessage = manager.defaultHandlerMessage {
                Text(defaultHandlerMessage)
                    .font(.caption)
                    .foregroundStyle(Color.textSecondary)
                    .textSelection(.enabled)
            }

            HStack {
                Button("Choose Another…") {
                    showingArchivePicker = true
                }
                .buttonStyle(.themeSecondary)
                .disabled(manager.isExtracting)

                if manager.isExtractionComplete, let destination = manager.extractionDestination {
                    Button("Show in Finder") {
                        NSWorkspace.shared.activateFileViewerSelecting([destination])
                    }
                    .buttonStyle(.themeSecondary)
                }

                Spacer()

                Button("Extract") {
                    manager.extractSelectedArchive(using: portsManager)
                }
                .buttonStyle(.themePrimary)
                .disabled(manager.isExtracting || manager.isRegisteringDefaultHandler || !manager.isSelectedArchiveSupported)
            }
            Spacer(minLength: 0)
        }
        .padding(24)
        .frame(maxWidth: 760, maxHeight: .infinity, alignment: .topLeading)
    }

    private func handleArchiveSelection(_ result: Result<[URL], Error>) {
        guard case let .success(urls) = result, let url = urls.first else { return }
        manager.openArchive(url)
    }

    private func handleDestinationSelection(_ result: Result<[URL], Error>) {
        guard case let .success(urls) = result, let url = urls.first else { return }
        manager.chooseDestinationParent(url)
    }
}
