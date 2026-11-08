import SwiftUI

struct InstalledView: View {
    @EnvironmentObject var portsManager: PortsManager
    @State private var searchText = ""
    @State private var filteredPorts: [Port] = []
    @State private var isFilteringPorts = false
    @State private var filteringGeneration = 0
    @State private var selectedPort: Port?
    @State private var selectedPorts: Set<String> = []
    @State private var sortOrder: SortOrder = .name
    
    enum SortOrder: String, CaseIterable, Sendable {
        case name = "Name"
        case version = "Version"
    }
    
    var body: some View {
        GeometryReader { geometry in
            HSplitView {
                // Left: Installed ports list
                VStack(spacing: 0) {
                    // Filter bar
                    HStack(spacing: 12) {
                        ThemedSearchField(placeholder: "Filter installed ports...", text: $searchText)
                        
                        Picker("Sort", selection: $sortOrder) {
                            ForEach(SortOrder.allCases, id: \.self) { order in
                                Text(ApplicationLanguage.localizedString(order.rawValue)).tag(order)
                            }
                        }
                        .pickerStyle(.menu)
                        .frame(width: 110)

                        if isFilteringPorts {
                            ProgressView().controlSize(.small)
                        }
                        
                        Button {
                            Task {
                                await portsManager.refreshInstalledPorts()
                            }
                        } label: {
                            Label("Refresh", systemImage: "arrow.clockwise")
                        }
                        .buttonStyle(.themeSecondary)
                        .disabled(portsManager.state.isLoading)
                        .accessibilityLabel("Refresh installed ports list")
                    }
                    .panelHeaderStyle()
                    
                    // Ports list
                    if portsManager.installedPorts.isEmpty {
                        ContentUnavailableView {
                            Label("No Installed Ports", systemImage: "shippingbox")
                        } description: {
                            Text("You haven't installed any ports yet.\nUse Port Search to find and install ports.")
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(Color.surfacePrimary)
                    } else if filteredPorts.isEmpty {
                        ContentUnavailableView {
                            Label("No Matches", systemImage: "magnifyingglass")
                        } description: {
                            Text("No installed ports match '\(searchText)'")
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(Color.surfacePrimary)
                    } else {
                        List(selection: $selectedPort) {
                            // Select all toggle
                            HStack {
                                Button {
                                    if selectedPorts.count == filteredPorts.count {
                                        selectedPorts = []
                                    } else {
                                        selectAllFilteredPorts()
                                    }
                                } label: {
                                    Image(systemName: selectedPorts.count == filteredPorts.count && !filteredPorts.isEmpty ? "checkmark.circle.fill" : "circle")
                                        .foregroundStyle(selectedPorts.count == filteredPorts.count && !filteredPorts.isEmpty ? Color.brandPrimary : Color.textTertiary)
                                }
                                .buttonStyle(.plain)
                                
                                Text("Select All")
                                    .font(.subheadline)
                                    .fontWeight(.medium)
                                    .foregroundStyle(Color.textSecondary)
                                
                                Spacer()
                            }
                            .padding(.vertical, 6)
                            
                            ForEach(filteredPorts) { port in
                                PortRowView(
                                    port: port,
                                    isSelected: selectedPorts.contains(port.id),
                                    showCheckbox: true,
                                    showUpdateBadge: true,
                                    onToggle: { toggleSelection(port) },
                                    onAction: port.hasUpdate ? {
                                        Task {
                                            await portsManager.updatePort(port)
                                        }
                                    } : nil,
                                    actionLabel: "Update",
                                    actionIcon: "arrow.triangle.2.circlepath"
                                )
                                .tag(port)
                                .contextMenu {
                                    Button {
                                        Task {
                                            await portsManager.uninstallPort(port)
                                        }
                                    } label: {
                                        Label("Uninstall", systemImage: "trash")
                                    }
                                    
                                    if port.hasUpdate {
                                        Button {
                                            Task {
                                                await portsManager.updatePort(port)
                                            }
                                        } label: {
                                            Label("Update", systemImage: "arrow.triangle.2.circlepath")
                                        }
                                    }
                                }
                            }
                        }
                        .listStyle(.inset(alternatesRowBackgrounds: true))
                        .scrollContentBackground(.hidden)
                        .background(Color.surfacePrimary)
                    }
                    
                    // Uninstall selected bar (shows when ports are selected)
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
                                selectedPorts = []
                            }
                            .buttonStyle(.plain)
                            .foregroundStyle(Color.textTertiary)
                            
                            Button {
                                uninstallSelected()
                            } label: {
                                Label("Uninstall Selected", systemImage: "trash")
                            }
                            .buttonStyle(.themeSecondary)
                            .disabled(portsManager.state.isLoading)
                        }
                        .padding(16)
                        .background(Color.surfacePrimary)
                    }
                    
                    // Summary bar
                    HStack {
                        Text("\(filteredPorts.count) of \(portsManager.installedPorts.count) ports")
                            .font(.caption)
                            .fontWeight(.medium)
                            .foregroundStyle(Color.textSecondary)
                        
                        Spacer()
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .background(LinearGradient.toolbarGradient)
                }
                .frame(
                    minWidth: 350,
                    idealWidth: max(350, geometry.size.width * 0.45),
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
        .navigationTitle(Text(ApplicationLanguage.localizedString("Installed Ports")))
        .onReceive(portsManager.$installedPorts) { ports in
            refreshFilteredPorts(from: ports)
        }
        .onChange(of: searchText) { _, _ in
            refreshFilteredPorts(from: portsManager.installedPorts)
        }
        .onChange(of: sortOrder) { _, _ in
            refreshFilteredPorts(from: portsManager.installedPorts)
        }
    }
    
    private func toggleSelection(_ port: Port) {
        if selectedPorts.contains(port.id) {
            selectedPorts.remove(port.id)
        } else {
            selectedPorts.insert(port.id)
        }
    }
    
    private func uninstallSelected() {
        let installedPorts = portsManager.installedPorts
        let selectedIDs = selectedPorts
        Task {
            let portsToUninstall = await Task.detached(priority: .utility) {
                installedPorts.filter { selectedIDs.contains($0.id) }
            }.value
            await portsManager.uninstallPorts(portsToUninstall)
            selectedPorts = []
        }
    }

    private func refreshFilteredPorts(from sourcePorts: [Port]) {
        filteringGeneration += 1
        let generation = filteringGeneration
        let searchText = searchText
        let sortOrder = sortOrder
        isFilteringPorts = true
        Task {
            let result = await Task.detached(priority: .userInitiated) {
                var ports = sourcePorts
                if !searchText.isEmpty {
                    ports = ports.filter { $0.name.localizedCaseInsensitiveContains(searchText) }
                }
                switch sortOrder {
                case .name:
                    ports.sort { $0.name < $1.name }
                case .version:
                    ports.sort { $0.version.compare($1.version, options: .numeric) == .orderedDescending }
                }
                return ports
            }.value
            guard generation == filteringGeneration,
                  searchText == self.searchText,
                  sortOrder == self.sortOrder else { return }
            filteredPorts = result
            isFilteringPorts = false
        }
    }

    private func selectAllFilteredPorts() {
        let ports = filteredPorts
        Task {
            selectedPorts = await Task.detached(priority: .utility) {
                Set(ports.map(\.id))
            }.value
        }
    }
}

#Preview {
    InstalledView()
        .environmentObject(PortsManager())
        .frame(width: 800, height: 500)
}
