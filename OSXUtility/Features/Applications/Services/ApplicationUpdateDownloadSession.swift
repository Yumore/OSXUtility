import Foundation

final class ApplicationUpdateDownloadSession: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    private let directory: URL
    private let fileExtension: String
    private let expectedLength: Int64?
    private let progress: @Sendable (Int) -> Void
    private let lock = NSLock()
    private var continuation: CheckedContinuation<URL, Error>?
    private var finished = false
    private var lastReportedPercentage = -1
    private var lastProgressAt = Date.distantPast
    private lazy var session = URLSession(configuration: .ephemeral, delegate: self, delegateQueue: nil)

    init(
        directory: URL,
        fileExtension: String,
        expectedLength: Int64?,
        progress: @escaping @Sendable (Int) -> Void
    ) {
        self.directory = directory
        self.fileExtension = fileExtension
        self.expectedLength = expectedLength
        self.progress = progress
    }

    func download(from url: URL) async throws -> URL {
        try await withCheckedThrowingContinuation { continuation in
            lock.lock()
            self.continuation = continuation
            lock.unlock()

            var request = URLRequest(url: url)
            request.timeoutInterval = 300
            request.setValue("application/octet-stream", forHTTPHeaderField: "Accept")
            session.downloadTask(with: request).resume()
        }
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didWriteData bytesWritten: Int64,
        totalBytesWritten: Int64,
        totalBytesExpectedToWrite: Int64
    ) {
        guard totalBytesWritten <= ApplicationUpdateInstaller.maximumArchiveSize else {
            finish(.failure(ApplicationUpdateInstallError.invalidArchiveSize))
            downloadTask.cancel()
            return
        }
        let total = totalBytesExpectedToWrite > 0 ? totalBytesExpectedToWrite : (expectedLength ?? 0)
        guard total > 0 else { return }
        let value = min(99, max(0, Int((Double(totalBytesWritten) / Double(total) * 100).rounded(.down))))
        let now = Date()
        guard value != lastReportedPercentage,
              now.timeIntervalSince(lastProgressAt) >= 0.25 else { return }
        lastReportedPercentage = value
        lastProgressAt = now
        progress(value)
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didFinishDownloadingTo location: URL
    ) {
        guard let response = downloadTask.response as? HTTPURLResponse,
              (200..<300).contains(response.statusCode) else {
            finish(.failure(ApplicationUpdateInstallError.downloadFailed("HTTP 响应无效。")))
            return
        }
        do {
            let suffix = fileExtension.isEmpty ? "archive" : fileExtension
            let destination = directory.appendingPathComponent("update.\(suffix)")
            try FileManager.default.moveItem(at: location, to: destination)
            progress(100)
            finish(.success(destination))
        } catch {
            finish(.failure(error))
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        if let error {
            finish(.failure(ApplicationUpdateInstallError.downloadFailed(error.localizedDescription)))
        }
        session.finishTasksAndInvalidate()
    }

    private func finish(_ result: Result<URL, Error>) {
        lock.lock()
        guard !finished, let continuation else {
            lock.unlock()
            return
        }
        finished = true
        self.continuation = nil
        lock.unlock()
        continuation.resume(with: result)
    }
}
