import Combine
import Foundation

@MainActor
final class OSXClearManager: ObservableObject {
    struct FolderPresentationSummary: Sendable {
        let fileCount: Int
        let totalSizeBytes: Int64
        let engineSummary: String
    }

    private struct PresentationSnapshot: Sendable {
        let fileTypes: [String]
        let filteredCandidates: [BeagleXCleanerItem]
        let groupedItems: [String: [BeagleXCleanerItem]]
        let folderSummaries: [String: FolderPresentationSummary]
        let folderPaths: [String]
        let totalSizeBytes: Int64
        let folderCount: Int
    }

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
    @Published private(set) var fileTypes: [String] = []
    @Published private(set) var filteredCandidates: [BeagleXCleanerItem] = []
    @Published private(set) var groupedItemsByFolder: [String: [BeagleXCleanerItem]] = [:]
    @Published private(set) var folderSummaries: [String: FolderPresentationSummary] = [:]
    @Published private(set) var folderPaths: [String] = []
    @Published private(set) var totalSizeBytes: Int64 = 0
    @Published private(set) var folderCount = 0
    @Published private(set) var isRefreshingPresentation = false
    @Published private(set) var lastScanDate: Date?
    @Published private(set) var moleSetupState: MoleSetupState = .notChecked
    @Published private(set) var moleSetupMessage = "Mole will be checked each time you start a scan."
    @Published private(set) var moleSetupError: String?

    private let cacheService = BeagleXCacheCleanerService()
    private let moleManager = MoleManager()
    private var presentationGeneration = 0
    private var currentFileTypeFilter = "All Types"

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

    func scan() async {
        guard !isBusy else { return }

        hasScannedThisSession = true
        scanWarning = nil
        moleSetupError = nil
        moleSetupState = .notChecked
        moleSetupMessage = "Mole will be checked each time you start a scan."
        operationOutput = ""
        candidates = []
        resetPresentation()

        scanState = .scanningCache
        statusMessage = "Scanning cache folders with Cache…"
        appendOutput(statusMessage)
        let cacheRoots = await cacheService.scanCacheRoots()
        let cacheItems = await cacheService.collectFiles(cacheRoots: cacheRoots, molePaths: [])
        let cacheSummary = await Task.detached(priority: .utility) {
            (cacheItems.count, Set(cacheItems.map(\.folderPath)).count)
        }.value
        appendOutput("Cache scan found \(cacheSummary.0) file(s) in \(cacheSummary.1) folder(s).")

        scanState = .scanningMole
        statusMessage = "Scanning with Mole…"
        moleSetupState = .checking
        moleSetupMessage = "Checking whether Mole is installed…"
        appendOutput(statusMessage)

        let molePaths: [String]
        do {
            molePaths = try await moleManager.installAndScan { [weak self] phase in
                guard let self else { return }
                switch phase {
                case .checking:
                    self.moleSetupState = .checking
                    self.moleSetupMessage = "Checking whether Mole is installed…"
                case .installing:
                    self.moleSetupState = .installing
                    self.moleSetupMessage = "Mole is missing. Installing it for this user in ~/.local/bin…"
                case .ready:
                    self.moleSetupState = .ready
                    self.moleSetupMessage = self.moleManager.molePath.map { "Mole is ready at \($0)." } ?? "Mole is ready."
                }
            }
            if !moleManager.operationOutput.isEmpty {
                appendOutput(moleManager.operationOutput)
            }
        } catch {
            molePaths = []
            if moleSetupState == .checking || moleSetupState == .installing {
                moleSetupState = .failed
                moleSetupError = error.localizedDescription
                moleSetupMessage = "Mole could not be prepared. Run the scan again to retry."
            }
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
        let mergedCandidates = await Task.detached(priority: .utility) {
            Self.merge(cacheItems, moleItems)
        }.value
        candidates = mergedCandidates
        await refreshPresentation(for: currentFileTypeFilter)
        lastScanDate = Date()
        scanState = .ready

        let fileCount = candidates.count
        statusMessage = "Scan complete · \(fileCount) file(s) in \(folderCount) folder(s)"
        appendOutput(statusMessage)
    }

    func moveToTrash(paths: [String]) async -> BeagleXCacheCleanerService.CleanupResult? {
        guard scanState == .ready, !paths.isEmpty else { return nil }

        scanWarning = nil
        scanState = .cleaning
        statusMessage = "Moving selected files to Trash…"
        appendOutput(statusMessage)

        let result = await cacheService.moveToTrash(paths, among: candidates)
        let movedPaths = Set(result.movedPaths)
        let remainingCandidates = candidates
        candidates = await Task.detached(priority: .utility) {
            remainingCandidates.filter { !movedPaths.contains($0.path) }
        }.value
        await refreshPresentation(for: currentFileTypeFilter)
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

    func refreshPresentation(for fileTypeFilter: String) async {
        currentFileTypeFilter = fileTypeFilter
        presentationGeneration += 1
        let generation = presentationGeneration
        let candidates = candidates
        isRefreshingPresentation = true
        let snapshot = await Task.detached(priority: .utility) {
            let fileTypes = Set(candidates.map(\.fileType)).sorted {
                $0.localizedStandardCompare($1) == .orderedAscending
            }
            let visibleItems = fileTypeFilter == "All Types"
                ? candidates
                : candidates.filter { $0.fileType == fileTypeFilter }
            let groupedItems = Dictionary(grouping: visibleItems, by: \.folderPath)
            let folderSummaries = groupedItems.mapValues { items in
                let engines = items.reduce(into: Set<BeagleXCleanerItem.ScanEngine>()) {
                    $0.formUnion($1.engines)
                }
                return FolderPresentationSummary(
                    fileCount: items.count,
                    totalSizeBytes: items.reduce(0) { $0 + $1.sizeBytes },
                    engineSummary: engines.map(\.rawValue).sorted().joined(separator: " + ")
                )
            }
            let folderPaths = groupedItems.keys.sorted {
                $0.localizedStandardCompare($1) == .orderedAscending
            }
            return PresentationSnapshot(
                fileTypes: fileTypes,
                filteredCandidates: visibleItems,
                groupedItems: groupedItems,
                folderSummaries: folderSummaries,
                folderPaths: folderPaths,
                totalSizeBytes: candidates.reduce(0) { $0 + $1.sizeBytes },
                folderCount: Set(candidates.map(\.folderPath)).count
            )
        }.value
        guard generation == presentationGeneration else { return }
        fileTypes = snapshot.fileTypes
        filteredCandidates = snapshot.filteredCandidates
        groupedItemsByFolder = snapshot.groupedItems
        folderSummaries = snapshot.folderSummaries
        folderPaths = snapshot.folderPaths
        totalSizeBytes = snapshot.totalSizeBytes
        folderCount = snapshot.folderCount
        isRefreshingPresentation = false
    }

    private func resetPresentation() {
        presentationGeneration += 1
        isRefreshingPresentation = false
        fileTypes = []
        filteredCandidates = []
        groupedItemsByFolder = [:]
        folderSummaries = [:]
        folderPaths = []
        totalSizeBytes = 0
        folderCount = 0
    }

    private func appendOutput(_ text: String) {
        let trimmedText = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedText.isEmpty else { return }
        operationOutput += (operationOutput.isEmpty ? "" : "\n") + trimmedText
        operationOutput = String(operationOutput.suffix(40_000))
    }

    nonisolated private static func merge(
        _ cacheItems: [BeagleXCleanerItem],
        _ moleItems: [BeagleXCleanerItem]
    ) -> [BeagleXCleanerItem] {
        var itemsByPath = Dictionary(uniqueKeysWithValues: cacheItems.map { ($0.path, $0) })

        for moleItem in moleItems {
            guard let cacheItem = itemsByPath[moleItem.path] else {
                itemsByPath[moleItem.path] = moleItem
                continue
            }

            let cautions = Set([cacheItem.caution, moleItem.caution].compactMap { $0 })
            itemsByPath[moleItem.path] = BeagleXCleanerItem(
                id: cacheItem.path,
                name: cacheItem.name,
                path: cacheItem.path,
                folderPath: cacheItem.folderPath,
                fileType: cacheItem.fileType,
                sizeBytes: max(cacheItem.sizeBytes, moleItem.sizeBytes),
                modifiedDate: max(cacheItem.modifiedDate, moleItem.modifiedDate),
                engines: cacheItem.engines.union(moleItem.engines),
                ruleIDs: cacheItem.ruleIDs.union(moleItem.ruleIDs),
                categories: cacheItem.categories.union(moleItem.categories),
                modules: cacheItem.modules.union(moleItem.modules),
                safetyLevel: max(cacheItem.safetyLevel, moleItem.safetyLevel),
                caution: cautions.isEmpty ? nil : cautions.sorted().joined(separator: " ")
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
