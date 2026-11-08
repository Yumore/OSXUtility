import SwiftUI

struct BeagleXDesktopOverlayView: View {
    @EnvironmentObject private var monitor: SystemMetricsMonitor

    private var snapshot: SystemMetricsSnapshot { monitor.snapshot }

    var body: some View {
        HStack(spacing: 14) {
            metric("CPU", value: percentage(snapshot.cpuUsage))
            separator
            metric("RAM", value: percentage(snapshot.memoryUsedPercent))
            separator
            VStack(alignment: .leading, spacing: 5) {
                rateRow(color: Color(hex: 0xFF5B58), symbol: "arrow.down", value: snapshot.networkDownloadBytesPerSecond)
                rateRow(color: Color(hex: 0x62A9FF), symbol: "arrow.up", value: snapshot.networkUploadBytesPerSecond)
            }
        }
        .padding(.horizontal, 18)
        .frame(width: 300, height: 78)
        .background(Color(hex: 0x111827).opacity(0.94), in: RoundedRectangle(cornerRadius: 18))
        .overlay(RoundedRectangle(cornerRadius: 18).stroke(Color.white.opacity(0.14), lineWidth: 1))
        .shadow(color: .black.opacity(0.35), radius: 16, y: 6)
        .preferredColorScheme(.dark)
    }

    private var separator: some View {
        Rectangle().fill(Color.white.opacity(0.28)).frame(width: 1, height: 36)
    }

    private func metric(_ title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(ApplicationLanguage.localizedString(title)).font(.system(size: 12, weight: .semibold)).foregroundStyle(Color.white.opacity(0.6))
            Text(value).font(.system(size: 20, weight: .bold, design: .rounded).monospacedDigit()).foregroundStyle(.white)
        }
    }

    private func rateRow(color: Color, symbol: String, value: Double?) -> some View {
        HStack(spacing: 5) {
            Image(systemName: symbol).font(.system(size: 9, weight: .bold)).foregroundStyle(color)
            Text(rate(value)).font(.system(size: 12, weight: .semibold, design: .rounded).monospacedDigit()).foregroundStyle(.white)
        }
    }

    private func percentage(_ value: Double?) -> String {
        value.map { "\(Int($0.rounded()))%" } ?? "--"
    }

    private func rate(_ bytesPerSecond: Double?) -> String {
        guard let bytesPerSecond else { return "-- K/s" }
        return String(format: "%.1f K/s", bytesPerSecond / 1_024)
    }
}
