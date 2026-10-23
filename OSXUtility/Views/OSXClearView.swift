import SwiftUI

struct OSXClearView: View {
    @EnvironmentObject private var clearManager: OSXClearManager

    var body: some View {
        BeagleXCacheCleanerView(manager: clearManager)
            .navigationTitle("OSXClear")
            .task {
                await clearManager.prepareMoleOnFirstEntry()
            }
    }
}
