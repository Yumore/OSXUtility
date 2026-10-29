import SwiftUI

struct OSXClamView: View {
    @ObservedObject var securityScheduler: BeagleXSecurityScheduler
    @StateObject private var clamAVManager = ClamAVManager()

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                ClamAVView(clamAVManager: clamAVManager)
                BeagleXSecurityView(scheduler: securityScheduler)
            }
            .frame(maxWidth: 1000, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .top)
        }
        .background(Color.surfacePrimary)
        .navigationTitle(Text(ApplicationLanguage.localizedString("OSXClam")))
    }
}
