import SwiftUI

struct AboutView: View {
    @Environment(\.dismiss) private var dismiss
    
    private var appVersion: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "Unknown"
    }
    
    private var buildNumber: String {
        Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "Unknown"
    }
    
    var body: some View {
        VStack(spacing: 20) {
            // App Icon
            Image(nsImage: NSApp.applicationIconImage)
                .resizable()
                .frame(width: 128, height: 128)
                .shadow(color: Color.black.opacity(0.2), radius: 8, y: 4)
            
            // App Name
            Text("OSXUtility")
                .font(.title)
                .fontWeight(.bold)
                .foregroundStyle(Color.textPrimary)
            
            // Version
            Text("Version \(appVersion) (\(buildNumber))")
                .font(.subheadline)
                .foregroundStyle(Color.textSecondary)
            
            Divider()
                .frame(width: 200)
            
            // Author
            VStack(spacing: 4) {
                Text("Created by")
                    .font(.caption)
                    .foregroundStyle(Color.textTertiary)
                Text("Nathaniel")
                    .font(.headline)
                    .foregroundStyle(Color.textPrimary)
            }
            
            // Description
            Text("A modern GUI for managing MacPorts packages on macOS")
                .font(.subheadline)
                .foregroundStyle(Color.textSecondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 280)
            
            // GitHub Link
            Button {
                if let url = URL(string: "https://github.com/Yumore/OSXUtility") {
                    OperationLogFile.shared.record("[操作] 打开 OSXUtility GitHub 页面：开始")
                    Task {
                        let opened = await SystemWorkspaceService.open(url)
                        OperationLogFile.shared.record("[操作] 打开 OSXUtility GitHub 页面：\(opened ? "完成" : "失败")")
                    }
                }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "link")
                    Text("View on GitHub")
                }
                .font(.subheadline)
            }
            .buttonStyle(.link)
            
            Spacer()
            
            // Copyright
            Text("Copyright © 2026 Nathaniel. All rights reserved.")
                .font(.caption2)
                .foregroundStyle(Color.textTertiary)
        }
        .padding(30)
        .frame(width: 350, height: 420)
        .background(Color.surfacePrimary)
        .overlay(alignment: .topTrailing) {
            Button {
                dismiss()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .bold))
                    .foregroundStyle(Color.textSecondary)
                    .frame(width: 24, height: 24)
                    .background(Color.surfaceElevated, in: Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close")
            .help("Close About")
            .padding(12)
        }
    }
}

#Preview {
    AboutView()
}
