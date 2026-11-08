import SwiftUI

struct EmptySelectionView: View {
    let icon: String
    let message: String

    var body: some View {
        ContentUnavailableView {
            Label("No Selection", systemImage: icon)
        } description: {
            Text(ApplicationLanguage.localizedString(message))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.surfacePrimary)
    }
}
