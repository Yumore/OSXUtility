import Foundation

actor ApplicationUninstallHistoryStore {
    static let shared = ApplicationUninstallHistoryStore()

    private let fileURL: URL
    private var cachedRecords: [ApplicationUninstallRecord]?

    init(fileURL: URL? = nil) {
        self.fileURL = fileURL ?? FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/OSXUtility/uninstall-history.json")
    }

    func records() -> [ApplicationUninstallRecord] {
        loadIfNeeded()
        return (cachedRecords ?? []).sorted { $0.uninstalledAt > $1.uninstalledAt }
    }

    func upsert(_ record: ApplicationUninstallRecord) throws {
        loadIfNeeded()
        if let index = cachedRecords?.firstIndex(where: { $0.id == record.id }) {
            cachedRecords?[index] = record
        } else {
            cachedRecords?.append(record)
        }
        try persist()
    }

    func remove(id: UUID) throws {
        loadIfNeeded()
        cachedRecords?.removeAll { $0.id == id }
        try persist()
    }

    private func loadIfNeeded() {
        guard cachedRecords == nil else { return }
        guard let data = try? Data(contentsOf: fileURL),
              let records = try? JSONDecoder().decode([ApplicationUninstallRecord].self, from: data) else {
            cachedRecords = []
            return
        }
        cachedRecords = records
    }

    private func persist() throws {
        let parent = fileURL.deletingLastPathComponent()
        try FileManager.default.createDirectory(
            at: parent,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: parent.path)
        let data = try JSONEncoder().encode(cachedRecords ?? [])
        try data.write(to: fileURL, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: fileURL.path)
    }
}
