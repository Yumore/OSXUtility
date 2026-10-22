# OSXUtility

<p align="center">
  <img src="https://img.shields.io/badge/Platform-macOS_14+-blue" alt="Platform: macOS 14+">
  <img src="https://img.shields.io/badge/Swift-5.9+-orange" alt="Swift 5.9+">
  <img src="https://img.shields.io/badge/SwiftUI-Native-green" alt="SwiftUI">
</p>

A native macOS application for managing [MacPorts](https://www.macports.org/) packages with a WhiteSur-inspired, native SwiftUI interface. Search, install, update, and manage your ports without touching the command line.

![OSXUtility Screenshot](screenshot.png)

## Features

### Search & Discover
- **Real-time Search** find ports by name with instant results
- **Category Filtering** browse 15 categories (devel, net, python, ruby, databases, security, and more) from a dedicated dropdown
- **Rich Port Details** view version, categories, description, and full port info loaded automatically
- **Drag & Drop** drag port names from search results

### Package Management
- **One-click Install** install ports with a single admin authentication prompt
- **Install Queue** select multiple ports across searches and install them all at once with drag-to-reorder support
- **Uninstall** remove individual ports or batch-uninstall selected ones, then clear their cached build and download files
- **Installed Ports Browser** filter by name, sort by name or version, see update badges at a glance

### Updates
- **Outdated Port Detection** see which ports have newer versions available
- **Selective Updates** update individual ports or a batch selection
- **Update All** one-click update for every outdated port
- **Visual Badges** sidebar and list badges show the number of available updates

### User Experience
- **Native macOS Design** built with SwiftUI using a three-column `NavigationSplitView`
- **WhiteSur-inspired appearance** soft neutral surfaces, macOS blue accents, rounded controls, and translucent section headers
- **Dark Mode** full dark-mode support with automatic or manual switching (System / Light / Dark)
- **Built-in Console** toggleable panel showing live operation output (capped at 50 KB)
- **Status Bar** persistent indicator of the current operation state
- **Keyboard Shortcuts** common actions accessible from the menu bar
- **Caching** search results, category listings, and port info are cached with a 5-minute TTL; caches auto-invalidate after installs, uninstalls, updates, or syncs

### Security
- **Beaglex** performs local ClamAV scans of common malware locations and reviews launch items, unsigned processes with active TCP connections, and apps holding multiple sensitive permissions
- **Review-first results** show paths and findings without deleting files; unsigned items are signals to inspect, not proof of malware

### System Statistics
- **OSXStats** shows per-core CPU load and thermal state, memory pressure and swap activity, GPU and disk readings, battery health on supported Macs, system details, and processes sortable by CPU or memory
- **Shared sampler** keeps OSXStats compatible with the existing menu bar status monitor without starting a second system metrics polling loop

The per-core CPU sampler is adapted from [XStats](https://github.com/ysicing/XStats) and licensed under AGPL-3.0-or-later; see [ThirdPartyNotices.md](ThirdPartyNotices.md) and the included license text.

### BeagleX
- **Memory monitor** adds a 24-hour memory pressure and per-process history, threshold alerts, configurable hold times, process cleanup suggestions, and an optional administrator-authorized memory purge
- **Security scanner** combines the existing local ClamAV and system checks with known malware-family path markers, scheduled scans, and review-first quarantine to Trash
- **Cache cleaner** inventories 30+ curated developer, browser, media, and application cache locations before moving selected data to Trash
- **Disk tools** find large files and SHA-256 verified duplicates in folders selected by the user
- **App uninstaller** finds user-installed applications and matching user Library leftovers, with an option to move both to Trash
- **Launch item manager** inspects user and system LaunchAgents and LaunchDaemons, with enable, disable, and remove actions; it also lists OSXUtility's login item
- **Login setting** lets OSXUtility register as a macOS login item
- **Desktop overlay** optionally keeps a small CPU, RAM, and network panel visible across Spaces without taking keyboard focus

BeagleX tools are available from the left sidebar. Automation, Large Files, and Launch Items have direct entries; security scanning, memory monitoring, cache cleaning, and app uninstalling are combined under **OSXClam**, **OSXStats**, **OSXClear**, and **Applications**. BeagleX-specific settings are available in Settings. Scheduled scans run while OSXUtility is open; automatic memory purge is off by default.

## Requirements

- **macOS 14.0 (Sonoma)** or later
- **[MacPorts](https://www.macports.org/install.php)** installed at `/opt/local/bin/port`
- **Xcode 15+** (for building from source)

## Installation

### From Source

1. Clone the repository:
   ```bash
   git clone https://github.com/yourusername/MacPortsUtility.git OSXUtility
   cd OSXUtility
   ```

2. Open in Xcode and build:
   ```bash
   open OSXUtility.xcodeproj
   ```

3. Press **⌘R** to build and run.

If MacPorts is not installed, MacPorts pages display an overlay with a link to the official download page. Applications, Automation, Large Files, Launch Items, OSXClam, OSXStats, OSXHosts, and OSXClear remain available independently.

## Architecture

```
OSXUtility/
├── MacPortsUtilityApp.swift    # App entry point, AppearanceMode enum, menu commands
├── ContentView.swift           # Three-column NavigationSplitView, console, status bar
├── AppIconView.swift           # Custom app-icon view
├── Models/
│   └── Port.swift              # Port model, PortCategory, PortOperationState enums
├── Services/
│   ├── PortsManager.swift      # Core service — search, install, update, cache, shell execution
│   └── SearchState.swift       # Per-window search state with client-side category filtering
├── Views/
│   ├── SearchView.swift        # Search interface with category dropdown & install queue
│   ├── InstalledView.swift     # Installed ports list with filter, sort, multi-select
│   ├── UpdatesView.swift       # Outdated ports list with batch & individual updates
│   ├── PortDetailView.swift    # Port info panel with auto-loaded details
│   ├── PortRowView.swift       # Reusable port list-row component
│   └── AboutView.swift         # About dialog with version & author info
├── Theme/
│   └── AppTheme.swift          # Design system — colours, gradients, button styles, card modifier
└── Assets.xcassets/            # App icons & accent colour
```

## Keyboard Shortcuts

| Shortcut | Action |
|----------|--------|
| `⌘R` | Refresh installed ports |
| `⇧⌘S` | Sync port tree (`port selfupdate`) |
| `⇧⌘I` | Open MacPorts download page |

## How It Works

OSXUtility wraps the `port` CLI at `/opt/local/bin/port`. It parses command output with compiled regular expressions to populate the UI.

Privileged operations (install, uninstall, update, sync) use **AppleScript** to request admin credentials via the system dialog, consolidating batch operations into a single password prompt. Port names are validated and shell-quoted before execution to prevent injection.

### Key Operations

| Operation | Command |
|-----------|---------|
| Search | `port search --name --glob "*query*"` |
| List Installed | `port installed` |
| Check Updates | `port outdated` |
| Install | `port install <portname>` |
| Uninstall | `port uninstall <portname> && port clean --all <portname>` |
| Update | `port upgrade <portname>` |
| Sync | `port selfupdate` |
| Port Info | `port info <portname>` |


## Theming

The app uses a native macOS design with visual cues from the WhiteSur theme and full dark mode support:

- **Brand Primary**: macOS blue (#007AFF) for primary actions and selection
- **Brand Accent**: Adaptive warm orange for update actions and warnings, tuned separately for light and dark appearances
- **Adaptive Surfaces**: Cool near-white grouped surfaces in light mode and neutral dark surfaces in dark mode
- **Native Materials**: SwiftUI materials for section headers and the sidebar appearance control

Toggle between Light, Dark, and System appearance modes via the sidebar footer or the app menu.

WhiteSur is a GTK theme for Linux desktops; this app uses its visual direction as inspiration while keeping its implementation in native SwiftUI. No WhiteSur theme assets are bundled.

## License

This project is licensed under the MIT License.

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.

1. Fork the repository
2. Create your feature branch (`git checkout -b feature/AmazingFeature`)
3. Commit your changes (`git commit -m 'Add some AmazingFeature'`)
4. Push to the branch (`git push origin feature/AmazingFeature`)
5. Open a Pull Request

## Acknowledgments

- [MacPorts Project](https://www.macports.org/) for the incredible package management system i use for more than 15 years now!
- [WhiteSur GTK Theme](https://github.com/vinceliuice/WhiteSur-gtk-theme) for visual inspiration.


## Disclaimer

This is an unofficial third-party application and is not affiliated with or endorsed by the MacPorts Project. Use at your own risk.
