import SwiftUI

struct UpdateBadgeView: View {
    var body: some View {
        Text("Update")
            .font(.caption2)
            .fontWeight(.semibold)
            .padding(.horizontal, 7)
            .padding(.vertical, 3)
            .background(Color.brandAccent)
            .foregroundStyle(Color.textOnAccent)
            .clipShape(Capsule())
    }
}
