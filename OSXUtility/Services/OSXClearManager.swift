import Combine
import Foundation

@MainActor
final class OSXClearManager: ObservableObject {
    enum MoleSetupState: Equatable {
        case notChecked
        case checking
        case installing
        case ready
        case failed
    }

    enum ScanState: Equatable {
        case idle
        case scanningCache
        case scanningMole
        case mergingResults
        case ready
        case cleaning
    }

    @Published private(set) var scanState: ScanState = .idle
    @Published private(set) var hasScannedThisSession = false
    @Published private(set) var statusMessage = "Ready to scan"
    @Published private(set) var scanWarning: String?
    @Published private(set) var operationOutput = ""
    @Published private(set) var candidates: [BeagleXCleanerItem] = []
    @Published private(set) var lastScanDate: Date?
    @Published private(set) var moleSetupState: MoleSetupState = .notChecked
    @Published private(set) var moleSetupMessage = "Mole will be checked when OSXClear opens."
    @Published private(set) var moleSetupError: String?

    private let cacheService = BeagleXCacheCleanerService()
    private let moleManager = MoleManager()
    private var didAttemptMoleSetupThisSession = false

    var isPreparingMole: Bool {
        moleSetupState == .checking || moleSetupState == .installing
    }

    var isScanning: Bool {
        switch scanState {
        case .scanningCache, .scanningMole, .mergingResults:
            return true
        case .idle, .ready, .cleaning:
            return false
        }
    }

    var isBusy: Bool {
        isScanning || scanState == .cleaning || isPreparingMole
    }

    var totalSizeBytes: Int64 {
        candidates.reduce(0) { $0 + $1.sizeBytes }
    }

    var folderCount: Int {
        Set(candidates.map(\.folderPath)).count
    }

    func prepareMoleOnFirstEntry() async {
        guard !didAttemptMoleSetupThisSession else { return }
        didAttemptMoleSetupThisSession = true
        await prepareMole()
    }

    func retryMoleSetup() async {
        guard !isBusy else { return }
        didAttemptMoleSetupThisSession = true
        await prepareMole()
    }

    func scan() async {
        guard !isBusy, moleSetupState == .ready else { return }

        hasScannedThisSession = true
        scanWarning = nil
        operationOutput = ""
        candidates = []

        scanState = .scanningCache
        statusMessage = "Scanning cache folders with Cache…"
        appendOutput(statusMessage)
        let cacheRoots = await cacheService.scanCacheRoots()
        let cacheItems = await cacheService.collectFiles(cacheRoots: cacheRoots, molePaths: [])
        appendOutput("Cache scan found \(cacheItems.count) file(s) in \(Set(cacheItems.map(\.folderPath)).count) folder(s).")

        scanState = .scanningMole
        statusMessage = "Scanning with Mole…"
        appendOutput(statusMessage)

        let molePaths: [String]
        do {
            molePaths = try await moleManager.installAndScan()
            if !moleManager.operationOutput.isEmpty {
                appendOutput(moleManager.operationOutput)
            }
        } catch {
            molePaths = []
            if !moleManager.operationOutput.isEmpty {
                appendOutput(moleManager.operationOutput)
            }
            let warning = "Mole scan failed. Cache scan results are still available. \(error.localizedDescription)"
            scanWarning = warning
            appendOutput(warning)
        }

        scanState = .mergingResults
        statusMessage = "Merging scan results by folder…"
        appendOutput(statusMessage)
        let moleItems = await cacheService.collectFiles(cacheRoots: [], molePaths: molePaths)
        candidates = merge(cacheItems, moleItems)
        lastScanDate = Date()
        scanState = .ready

        let fileCount = candidates.count
        let scannedFolderCount = Set(candidates.map(\.folderPath)).count
        statusMessage = "Scan complete · \(fileCount) file(s) in \(scannedFolderCount) folder(s)"
        appendOutput(statusMessage)
    }

    private func prepareMole() async {
        guard !isBusy else { return }
        operationOutput = ""
        moleSetupError = nil
        moleSetupState = .checking
        moleSetupMessage = "Checking for the Mole command-line engine…"

        do {
            try await moleManager.prepareInstallation { [weak self] phase in
                guard let self else { return }
                switch phase {
                case .checking:
                    self.moleSetupState = .checking
                    self.moleSetupMessage = "Checking whether Mole is installed…"
                case .installing:
                    self.moleSetupState = .installing
                    self.moleSetupMessage = "Mole is missing. Installing it for this user in ~/.local/bin…"
                }
            }
            if !moleManager.operationOutput.isEmpty {
                appendOutput(moleManager.operationOutput)
            }
            moleSetupState = .ready
            moleSetupMessage = moleManager.molePath.map { "Mole is ready at \($0)." } ?? "Mole is ready."
        } catch {
            moleSetupState = .failed
            moleSetupError = error.localizedDescription
            moleSetupMessage = "Mole could not be prepared. Retry the installation to use the Mole scan engine."
            if !moleManager.operationOutput.isEmpty {
                appendOutput(moleManager.operationOutput)
            }
            appendOutput("Mole setup failed: \(error.localizedDescription)")
        }
    }

    func moveToTrash(paths: [String]) async -> BeagleXCacheCleanerService.CleanupResult? {
        guard scanState == .ready, !paths.isEmpty else { return nil }

        scanWarning = nil
        scanState = .cleaning
        statusMessage = "Moving selected files to Trash…"
        appendOutput(statusMessage)

        let result = await cacheService.moveToTrash(paths, among: candidates)
        let movedPaths = Set(result.movedPaths)
        candidates.removeAll { movedPaths.contains($0.path) }
        scanState = .ready

        if result.failures.isEmpty {
            statusMessage = "Cleanup complete · \(result.movedPaths.count) file(s) moved to Trash. Rescan to refresh results."
        } else {
            scanWarning = result.failures.joined(separator: "\n")
            statusMessage = "Cleanup complete · \(result.movedPaths.count) moved, \(result.failures.count) failed. Rescan to refresh results."
        }
        appendOutput(statusMessage)
        return result
    }

    private func appendOutput(_ text: String) {
        let trimmedText = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedText.isEmpty else { return }
        operationOutput += (operationOutput.isEmpty ? "" : "\n") + trimmedText
        operationOutput = String(operationOutput.suffix(40_000))
    }

    private func merge(
        _ cacheItems: [BeagleXCleanerItem],
        _ moleItems: [BeagleXCleanerItem]
    ) -> [BeagleXCleanerItem] {
        var itemsByPath = Dictionary(uniqueKeysWithValues: cacheItems.map { ($0.path, $0) })

        for moleItem in moleItems {
            guard let cacheItem = itemsByPath[moleItem.path] else {
                itemsByPath[moleItem.path] = moleItem
                continue
            }

            itemsByPath[moleItem.path] = BeagleXCleanerItem(
                id: cacheItem.path,
                name: cacheItem.name,
                path: cacheItem.path,
                folderPath: cacheItem.folderPath,
                fileType: cacheItem.fileType,
                sizeBytes: max(cacheItem.sizeBytes, moleItem.sizeBytes),
                engines: cacheItem.engines.union(moleItem.engines),
                caution: cacheItem.caution ?? moleItem.caution
            )
        }

        return itemsByPath.values.sorted {
            if $0.folderPath == $1.folderPath {
                return $0.name.localizedStandardCompare($1.name) == .orderedAscending
            }
            return $0.folderPath.localizedStandardCompare($1.folderPath) == .orderedAscending
        }
    }
}
