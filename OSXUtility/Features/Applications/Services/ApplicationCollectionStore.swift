import Combine
import Foundation

@MainActor
final class ApplicationCollectionStore: ObservableObject {
    @Published private(set) var collections: [ApplicationCollection]

    private let defaults: UserDefaults
    private let key = "applicationUninstallerCollections"

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        if let data = defaults.data(forKey: key),
           let decoded = try? JSONDecoder().decode([ApplicationCollection].self, from: data) {
            collections = decoded
        } else {
            collections = []
        }
    }

    @discardableResult
    func create(name: String, applicationKeys: Set<String>) -> UUID? {
        let normalizedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !normalizedName.isEmpty,
              !collections.contains(where: { $0.name.localizedCaseInsensitiveCompare(normalizedName) == .orderedSame }) else {
            return nil
        }
        let collection = ApplicationCollection(name: normalizedName, applicationKeys: applicationKeys)
        collections.append(collection)
        persist()
        return collection.id
    }

    func add(_ applicationKey: String, to collectionID: UUID) {
        guard let index = collections.firstIndex(where: { $0.id == collectionID }) else { return }
        collections[index].applicationKeys.insert(applicationKey)
        persist()
    }

    func remove(_ applicationKey: String, from collectionID: UUID) {
        guard let index = collections.firstIndex(where: { $0.id == collectionID }) else { return }
        collections[index].applicationKeys.remove(applicationKey)
        persist()
    }

    func delete(_ collectionID: UUID) {
        collections.removeAll { $0.id == collectionID }
        persist()
    }

    private func persist() {
        guard let data = try? JSONEncoder().encode(collections) else { return }
        defaults.set(data, forKey: key)
    }
}
