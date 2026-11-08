import Combine
import Foundation

#if canImport(Sparkle)
import Sparkle
#endif

@MainActor
final class OSXUtilityUpdateManager: NSObject, ObservableObject {
    enum Channel: String, CaseIterable, Identifiable {
        case stable
        case beta
        case nightly

        var id: String { rawValue }

        var title: String {
            switch self {
            case .stable: "Stable"
            case .beta: "Beta"
            case .nightly: "Nightly"
            }
        }

        var sparkleChannels: Set<String> {
            switch self {
            case .stable: []
            case .beta: ["beta"]
            case .nightly: ["beta", "nightly"]
            }
        }
    }

    @Published var channel: Channel {
        didSet {
            UserDefaults.standard.set(channel.rawValue, forKey: Self.channelPreferenceKey)
            OperationLogFile.shared.record("[Updates] Selected update channel: \(channel.rawValue).")
        }
    }
    @Published var automaticallyChecksForUpdates: Bool {
        didSet {
            #if canImport(Sparkle)
            updaterController?.updater.automaticallyChecksForUpdates = automaticallyChecksForUpdates
            #endif
            UserDefaults.standard.set(automaticallyChecksForUpdates, forKey: Self.automaticCheckPreferenceKey)
            OperationLogFile.shared.record("[Updates] Automatic update checks \(automaticallyChecksForUpdates ? "enabled" : "disabled").")
        }
    }
    @Published var statusMessage: String

    nonisolated private static let channelPreferenceKey = "OSXUtility.updateChannel"
    nonisolated private static let automaticCheckPreferenceKey = "SUEnableAutomaticChecks"
    nonisolated private static let feedURLKey = "SUFeedURL"
    nonisolated private static let publicKeyKey = "SUPublicEDKey"

    #if canImport(Sparkle)
    private var updaterController: SPUStandardUpdaterController?
    #endif

    var isConfigured: Bool {
        Self.validatedConfiguration() != nil
    }

    var feedURL: URL? {
        Self.validatedConfiguration()?.feedURL
    }

    override init() {
        let defaults = UserDefaults.standard
        channel = Channel(rawValue: defaults.string(forKey: Self.channelPreferenceKey) ?? "") ?? .stable
        automaticallyChecksForUpdates = defaults.object(forKey: Self.automaticCheckPreferenceKey) as? Bool ?? true
        statusMessage = Self.validatedConfiguration() == nil
            ? "Add a signed appcast URL and Sparkle EdDSA public key to enable automatic updates."
            : "Ready to check for updates."
        super.init()
        OperationLogFile.shared.record(
            Self.validatedConfiguration() == nil
                ? "[Updates] Sparkle is installed, but signed update feed configuration is missing or invalid."
                : "[Updates] Sparkle updater is configured for \(Self.validatedConfiguration()?.feedURL.absoluteString ?? "") on the \(channel.rawValue) channel."
        )

        #if canImport(Sparkle)
        guard Self.validatedConfiguration() != nil else { return }
        let controller = SPUStandardUpdaterController(
            startingUpdater: true,
            updaterDelegate: self,
            userDriverDelegate: nil
        )
        updaterController = controller
        controller.updater.automaticallyChecksForUpdates = automaticallyChecksForUpdates
        #endif
    }

    func checkForUpdates() {
        #if canImport(Sparkle)
        guard let updaterController else {
            statusMessage = "Automatic updates are not configured for this build."
            OperationLogFile.shared.record("[Updates] Update check unavailable because this build has no valid signed feed configuration.")
            return
        }
        guard updaterController.updater.canCheckForUpdates else { return }
        statusMessage = "Checking for updates…"
        OperationLogFile.shared.record("[Updates] Started a user-requested update check.")
        updaterController.updater.checkForUpdates()
        #else
        statusMessage = "Sparkle is unavailable in this build."
        #endif
    }

    private static func validatedConfiguration() -> (feedURL: URL, publicKey: String)? {
        guard let feedString = Bundle.main.object(forInfoDictionaryKey: feedURLKey) as? String,
              let feedURL = URL(string: feedString),
              feedURL.scheme?.lowercased() == "https",
              let key = Bundle.main.object(forInfoDictionaryKey: publicKeyKey) as? String,
              let keyData = Data(base64Encoded: key),
              keyData.count == 32 else { return nil }
        return (feedURL, key)
    }
}

#if canImport(Sparkle)
extension OSXUtilityUpdateManager: SPUUpdaterDelegate {
    nonisolated func feedURLString(for updater: SPUUpdater) -> String? {
        Bundle.main.object(forInfoDictionaryKey: Self.feedURLKey) as? String
    }

    nonisolated func allowedChannels(for updater: SPUUpdater) -> Set<String> {
        MainActor.assumeIsolated { channel.sparkleChannels }
    }

    nonisolated func updater(_ updater: SPUUpdater, didFindValidUpdate item: SUAppcastItem) {
        MainActor.assumeIsolated {
            statusMessage = "Update available: \(item.displayVersionString)"
            OperationLogFile.shared.record("[Updates] Found OSXUtility update \(item.displayVersionString).")
        }
    }

    nonisolated func updaterDidNotFindUpdate(_ updater: SPUUpdater) {
        MainActor.assumeIsolated {
            statusMessage = "OSXUtility is up to date."
            OperationLogFile.shared.record("[Updates] No OSXUtility update is available.")
        }
    }

    nonisolated func updater(_ updater: SPUUpdater, didAbortWithError error: any Error) {
        MainActor.assumeIsolated {
            statusMessage = "Update check failed: \(error.localizedDescription)"
            OperationLogFile.shared.record("[Updates] Update check failed: \(error.localizedDescription)")
        }
    }
}
#endif
