import SwiftUI

struct UpdatesView: View {
    @EnvironmentObject var portsManager: PortsManager
    @State private var selectedPorts: Set<String> = []
    @State private var selectedPort: Port?
    
    var body: some View {
        GeometryReader { geometry in
            HSplitView {
                // Left: Updates list
                VStack(spacing: 0) {
                    // Header bar
                    HStack(spacing: 12) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Available Updates")
                                .font(.headline)
                                .foregroundStyle(Color.textPrimary)
                            
                            Text("\(portsManager.outdatedPorts.count) port\(portsManager.outdatedPorts.count == 1 ? "" : "s") can be updated")
                                .font(.subheadline)
                                .foregroundStyle(Color.textSecondary)
                        }
                        
                        Spacer()
                        
                        Button {
                            Task {
                                await portsManager.checkForUpdates()
                            }
                        } label: {
                            Label("Check", systemImage: "arrow.clockwise")
                        }
                        .buttonStyle(.themeSecondary)
                        .disabled(portsManager.state.isLoading)
                        .accessibilityLabel("Check for updates")
                        
                        if !portsManager.outdatedPorts.isEmpty {
                            Button {
                                Task {
                                    await portsManager.updateAllPorts()
                                }
                            } label: {
                                Label("Update All", systemImage: "arrow.triangle.2.circlepath.circle.fill")
                            }
                            .buttonStyle(.themeAccent)
                            .disabled(portsManager.state.isLoading)
                            .accessibilityLabel("Update all \(portsManager.outdatedPorts.count) outdated ports")
                        }
                    }
                    .panelHeaderStyle()
                    
                    // Updates list
                    if portsManager.state == .checkingUpdates {
                        VStack {
                            Spacer()
                            ProgressView("Checking for updates...")
                                .progressViewStyle(.circular)
                            Spacer()
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(Color.surfacePrimary)
                    } else if portsManager.outdatedPorts.isEmpty {
                        ContentUnavailableView {
                            Label("Up to Date", systemImage: "checkmark.circle.fill")
                        } description: {
                            Text("All installed ports are up to date.\nSync the port tree if you expect newer versions.")
                        } actions: {
                            Button {
                                Task {
                                    await portsManager.syncPortTree()
                                }
                            } label: {
                                Text("Sync and Check")
                            }
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(Color.surfacePrimary)
                    } else {
                        List(selection: $selectedPort) {
                            // Select all toggle
                            HStack {
                                Button {
                                    if selectedPorts.count == portsManager.outdatedPorts.count {
                                        selectedPorts = []
                                    } else {
                                        selectAllOutdatedPorts()
                                    }
                                } label: {
                                    Image(systemName: selectedPorts.count == portsManager.outdatedPorts.count ? "checkmark.circle.fill" : "circle")
                                        .foregroundStyle(selectedPorts.count == portsManager.outdatedPorts.count ? Color.brandPrimary : Color.textTertiary)
                                }
                                .buttonStyle(.plain)
                                
                                Text("Select All")
                                    .font(.subheadline)
                                    .fontWeight(.medium)
                                    .foregroundStyle(Color.textSecondary)
                                
                                Spacer()
                            }
                            .padding(.vertical, 6)
                            
                            ForEach(portsManager.outdatedPorts) { port in
                                UpdateRowView(
                                    port: port,
                                    isSelected: selectedPorts.contains(port.id),
                                    onToggle: { toggleSelection(port) },
                                    onUpdate: {
                                        Task {
                                            await portsManager.updatePort(port)
                                        }
                                    }
                                )
                                .tag(port)
                            }
                        }
                        .listStyle(.inset(alternatesRowBackgrounds: true))
                        .scrollContentBackground(.hidden)
                        .background(Color.surfacePrimary)
                    }
                    
                    // Update selected button
                    if !selectedPorts.isEmpty {
                        Rectangle()
                            .fill(Color.surfaceSecondary)
                            .frame(height: 1)
                        HStack {
                            Label("\(selectedPorts.count) port\(selectedPorts.count == 1 ? "" : "s") selected", systemImage: "checkmark.circle.fill")
                                .font(.subheadline)
                                .fontWeight(.medium)
                                .foregroundStyle(Color.textSecondary)
                            
                            Spacer()
                            
                            Button("Clear") {
                                selectedPorts.removeAll()
                            }
                            .buttonStyle(.plain)
                            .foregroundStyle(Color.textTertiary)
                            
                            Button {
                                updateSelected()
                            } label: {
                                Label("Update Selected", systemImage: "arrow.triangle.2.circlepath")
                            }
                            .buttonStyle(.themeAccent)
                            .disabled(portsManager.state.isLoading)
                        }
                        .padding(16)
                        .background(Color.surfacePrimary)
                    }
                }
                .frame(
                    minWidth: 400,
                    idealWidth: max(400, geometry.size.width * 0.45),
                    maxWidth: .infinity,
                    maxHeight: .infinity
                )
                .background(Color.surfacePrimary)
                
                // Right: Port details
                VStack(spacing: 0) {
                    if let port = selectedPort {
                        PortDetailView(port: port)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    } else {
                        EmptySelectionView(icon: "sidebar.right", message: "Select a port to view details")
                    }
                }
                .frame(minWidth: 300, maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .navigationTitle(Text(ApplicationLanguage.localizedString("Port Updates")))
    }
    
    private func toggleSelection(_ port: Port) {
        if selectedPorts.contains(port.id) {
            selectedPorts.remove(port.id)
        } else {
            selectedPorts.insert(port.id)
        }
    }
    
    private func updateSelected() {
        let outdatedPorts = portsManager.outdatedPorts
        let selectedIDs = selectedPorts
        Task {
            let portsToUpdate = await Task.detached(priority: .utility) {
                outdatedPorts.filter { selectedIDs.contains($0.id) }
            }.value
            await portsManager.updatePorts(portsToUpdate)
            selectedPorts = []
        }
    }

    private func selectAllOutdatedPorts() {
        let ports = portsManager.outdatedPorts
        Task {
            selectedPorts = await Task.detached(priority: .utility) {
                Set(ports.map(\.id))
            }.value
        }
    }
}

// MARK: - Update Row View

struct UpdateRowView: View {
    let port: Port
    var isSelected: Bool = false
    var onToggle: (() -> Void)? = nil
    var onUpdate: (() -> Void)? = nil
    
    @State private var isHovering = false
    
    var body: some View {
        HStack(spacing: 12) {
            // Checkbox
            Button {
                onToggle?()
            } label: {
                Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                    .font(.title3)
                    .foregroundStyle(isSelected ? Color.brandPrimary : Color.textTertiary)
            }
            .buttonStyle(.plain)
            
            // Port icon
            ZStack {
                RoundedRectangle(cornerRadius: 8)
                    .fill(Color.brandAccent.gradient)
                    .frame(width: 36, height: 36)
                
                Image(systemName: "arrow.triangle.2.circlepath")
                    .font(.system(size: 16, weight: .medium))
                    .foregroundStyle(Color.textOnAccent)
            }
            
            // Port info
            VStack(alignment: .leading, spacing: 5) {
                HStack(spacing: 6) {
                    Text(port.name)
                        .font(.headline)
                        .foregroundStyle(Color.textPrimary)
                        .lineLimit(1)
                    UpdateBadgeView()
                }
                
                HStack(spacing: 6) {
                    Text(port.installedVersion ?? "")
                        .foregroundStyle(Color.textTertiary)
                    
                    Image(systemName: "arrow.right")
                        .font(.caption)
                        .fontWeight(.semibold)
                        .foregroundStyle(Color.textTertiary)
                    
                    Text(port.version)
                        .foregroundStyle(Color.brandAccent)
                        .fontWeight(.semibold)
                }
                .font(.subheadline)
            }
            
            Spacer()
            
            // Update button (shows on hover)
            if isHovering {
                Button {
                    onUpdate?()
                } label: {
                    Label("Update", systemImage: "arrow.triangle.2.circlepath")
                        .font(.caption)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
        }
        .padding(.vertical, 10)
        .padding(.horizontal, 8)
        .contentShape(Rectangle())
        .onHover { hovering in
            isHovering = hovering
        }
    }
}

#Preview {
    UpdatesView()
        .environmentObject(PortsManager())
        .frame(width: 800, height: 500)
}
