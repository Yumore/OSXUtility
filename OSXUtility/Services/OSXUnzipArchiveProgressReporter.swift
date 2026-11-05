import Foundation
import MacZipCore

final class OSXUnzipArchiveProgressReporter: ArchiveProgressReporting, @unchecked Sendable {
    private let progress: @Sendable (Double?, String) -> Void
    private let lock = NSLock()
    private var totalBytes: UInt64 = 0
    private var completedBytes: UInt64 = 0

    var isCancelled: Bool { false }

    init(progress: @escaping @Sendable (Double?, String) -> Void) {
        self.progress = progress
    }

    func begin(totalBytes: UInt64, title: String) {
        lock.lock()
        self.totalBytes = totalBytes
        completedBytes = 0
        lock.unlock()
        progress(nil, ApplicationLanguage.localizedString("Preparing archive compression"))
    }

    func willProcessFile(_ name: String) {
        progress(currentFraction(), name)
    }

    func advance(by bytes: UInt64) {
        lock.lock()
        let updated = completedBytes.addingReportingOverflow(bytes)
        completedBytes = updated.overflow ? totalBytes : min(updated.partialValue, totalBytes)
        lock.unlock()
        progress(currentFraction(), ApplicationLanguage.localizedString("Compressing archive"))
    }

    func willFinalize(message: String) {
        progress(currentFraction(), ApplicationLanguage.localizedString("Finalizing archive"))
    }

    func finish(message: String, subtitle: String?) {
        progress(1, ApplicationLanguage.localizedString("Compression complete."))
    }

    func fail(message: String) {
        progress(nil, message)
    }

    private func currentFraction() -> Double? {
        lock.lock()
        defer { lock.unlock() }
        guard totalBytes > 0 else { return nil }
        return min(Double(completedBytes) / Double(totalBytes), 0.99)
    }
}
