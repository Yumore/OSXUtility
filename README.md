# OSXUtility

<p align="center">
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platform: macOS, Windows, Linux">
  <img src="https://img.shields.io/badge/Rust-egui-orange" alt="Rust and egui">
  <img src="https://img.shields.io/badge/UI-Material-green" alt="Material UI">
</p>

A cross-platform desktop utility built in Rust with a shared egui + Material interface. It combines macOS, Windows, and Linux tools behind one application; platform-specific operations are selected by build target and runtime capability checks.

![OSXUtility Screenshot](screenshot.png)

## Rust 跨平台迁移（进行中）

工程已将 Rust `app-unified` 设为当前桌面入口，并逐功能迁移原 macOS 与 AntiDefender 能力。本次清除了已由 Rust 覆盖的旧 Swift 应用入口，以及清理、下载、Hosts 和截图模块。Applications、MacPorts、Monitoring Swift 源仍供尚未迁移完的 Swift 档案、自动化和安全模块调用，因此继续保留；档案、自动化、安全、OSXUtility 自更新及 Cleaner Plus 规则商店也仍有迁移差异。`runtimes/app-unified` 使用 `app-material` 主题，主题支持跟随系统、白天模式和黑夜模式，左侧导航左对齐，界面语言支持简体中文、繁体中文和英语。完整迁移状态及平台验证限制见 [Rust 跨平台整合文档](documents/demands/2026-11-08-rust-cross-platform-integration.md) 和 [旧语言源码清理记录](documents/loggers/2026-11-15-legacy-source-cleanup.md)。

统一 Rust UI 使用 egui + Material 风格，主题支持跟随系统、白天模式和黑夜模式，左侧导航左对齐，并支持简体中文、繁体中文和英语。macOS Release app 需同时构建主程序与 Finder 扩展：`cargo build --release -p app-unified -p finder-uninstall-extension`。Windows Release GUI 与 CLI 通过 `scripts/BuildRust.ps1 -Action Release` 编译，GUI 部署时保留 `AntiDefender.exe` 名称并嵌入产品图标；当前 macOS 主机没有 Windows 目标工具链，尚未验证该 Release 构建。迁移进度及平台验证限制见 [Rust 跨平台整合文档](documents/demands/2026-11-08-rust-cross-platform-integration.md)。

## Legacy macOS feature reference

以下条目保留旧 macOS Swift 应用的功能背景；当前 Rust 功能和验收状态以跨平台整合文档为准。Swift/Xcode 应用入口已退役。

### Search & Discover
- **Real-time Search** find ports by name with instant results
- **Category Filtering** browse 15 categories (devel, net, python, ruby, databases, security, and more) from a dedicated dropdown
- **Rich Port Details** view version, categories, description, and full port info loaded automatically
- **Drag & Drop** drag port names from search results
- **Application Search** search installed apps by display name, Bundle ID, MacPorts port, or path
- **Homebrew Cask discovery** search the full Cask catalog with locally indexed, ranked prefix matching; the catalog remains searchable from its last cached copy when offline
- **One-click Cask install** stream Homebrew download progress in the console and prepare a private Homebrew runtime on demand when no system brew is installed
- **Applications workspace** combines app inventory, app updates, app removal, port search, installed ports, and port updates behind one top-level sidebar entry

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

### Application Updates
- **Update-only filter** choose **Filter > Update** in Applications to show installed apps with detected updates. Scans report available versions without installing software in the background; the fixed-height **Update All** toolbar action updates the currently visible matching apps when clicked. Other filters show **Refresh** to rescan applications and update availability.
- **Update Sources** check MacPorts, Sparkle appcasts, the Homebrew Cask catalog, and App Store receipts for newer application versions when Applications opens or the user requests a check
- **Mixed-source update checks** compare every available provider for each application and display each source version in the app details
- **Provider Actions** install, update, or uninstall Homebrew Casks and App Store apps through their command-line tools; update MacPorts ports
- **Repo Store installs** download the latest macOS release asset, unpack ZIP and common TAR variants, then process a single `.app`, DMG, PKG, or MPKG payload. DMGs are mounted read-only and apps are copied to `/Applications`; PKG/MPKG files run through macOS Installer. The staged source is removed after successful installation; 7z, RAR, and arbitrary self-extracting installers are not supported.
- **App Store management** uses the [mas CLI](https://github.com/mas-cli/mas) to get free apps, install previously purchased apps, update apps, and uninstall apps; app metadata remains sourced from Apple's iTunes Search API
- **Store Region** choose an App Store country in Preferences
- **Vendor Sparkle updates** use the verified installer for supported signed ZIP/DMG archives; if the archive format or EdDSA metadata is unsupported, **Open** visits the vendor's HTTPS update page for manual installation. OSXUtility does not replace arbitrary third-party application bundles.
- **OSXUtility self-updates** use Sparkle with Stable, Beta, and Nightly channels. Update checks stay disabled until a release build includes the project's EdDSA public key and a signed appcast is published; see [ThirdPartyNotices.md](ThirdPartyNotices.md) for the release configuration boundary.

### Download Management
- **OSXMotrix** manages HTTP, HTTPS, FTP, BitTorrent magnet, and `.torrent` downloads through a local aria2 engine, with live progress, pause/resume, and task removal
- aria2 RPC listens on localhost and uses a per-user secret; aria2 is installed separately with MacPorts or Homebrew and is not bundled in OSXUtility

### Archive Management
- **OSXUnzip** keeps archive creation and extraction in the existing sidebar workspace. Create ZIP or TAR.GZ archives from selected files and folders, or extract supported archives into a conflict-free folder; the workspace shows progress and offers Finder access to the verified output
- **MacZipCore and LiteZipCore** handle ZIP/JAR/TAR, Apple Archive, and extended formats; ZIP/JAR and LiteZip extraction enforce a 100 GB output ceiling, while MacZip's system `tar`/`gzip` fallback does not apply that aggregate limit. Apple Archive uses the system archive API; 7Z/RAR and several less common formats use an installed `7zz`/`7z` command from MacPorts or Homebrew
- **Archive creation** uses the existing pinned MacZipCore dependency for ZIP and macOS `tar` for TAR.GZ. TAR.GZ requires the selected inputs and output folder to share a parent; outputs inside selected folders are rejected to avoid archiving the file being written. Existing archives are given a unique name instead of being overwritten
- **Default file handler** declares archive content types with Launch Services. Use **Set as Default Extractor** to ask macOS to approve OSXUtility for the supported formats; macOS may ask for consent per format

### User Experience
- **Unified desktop UI** the current application uses egui with Material styling
- **WhiteSur-inspired appearance** soft neutral surfaces, macOS blue accents, rounded controls, and translucent section headers
- **Dark Mode** full dark-mode support with automatic or manual switching (System / Light / Dark)
- **Interface Language** English, Italian, Spanish, French, German, Portuguese, Japanese, Korean, Simplified Chinese, and Traditional Chinese are available. The app follows the macOS system language by default; choose a language in Preferences to override it.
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
- **OSXSnap** captures displays, selects and annotates regions, copies or saves PNGs, pins images in floating windows, and runs on-device Vision OCR

The per-core CPU sampler is adapted from [XStats](https://github.com/ysicing/XStats) and licensed under AGPL-3.0-or-later; see [ThirdPartyNotices.md](ThirdPartyNotices.md) and the included license text.

### BeagleX
- **Memory monitor** adds a 24-hour memory pressure and per-process history, threshold alerts, configurable hold times, process cleanup suggestions, and an optional administrator-authorized memory purge
- **Security scanner** combines the existing local ClamAV and system checks with known malware-family path markers, scheduled scans, and review-first quarantine to Trash
- **Cache cleaner** scans 30+ curated locations plus dynamic user caches, logs, Homebrew downloads, and Xcode Simulator caches before moving selected items to Trash
- **Disk tools** find large files and SHA-256 verified duplicates in folders selected by the user
- **Application removal** starts from installed software rows in Applications; row context menus select local apps for batch removal, review matching user Library leftovers, and move only the app and leftovers selected by the user to Trash
- **App collections** filter the Applications list and keep their Bundle ID membership locally; row context menus add and remove apps without changing their installed state
- **Homebrew package manager** is available from the Applications tools menu and Leftover Scanner, which lists installed Casks and Formulae and uninstalls them through Homebrew
- **Finder right-click uninstall** sends selected apps to the same Applications review and confirmation flow. Enable the Finder Sync extension from the Applications tools menu or in System Settings > General > Login Items & Extensions > Finder; the menu is limited to apps directly inside `/Applications` and `~/Applications`.
- **Recently Uninstalled** is available from the Applications tools menu. It records app bundles and selected leftovers moved to Trash, and can restore items while they remain there and their original paths are free
- **Leftover Scanner** reviews installed applications and their possible Library leftovers, installed Homebrew Casks and Formulae, MacPorts ports, and orphan files in the current user's Library. App removals use the same review and Trash flow as Applications; managed packages are removed by their owning package manager.
- **Conservative matching** requires manual selection, rechecks App Group ownership before removal, treats Team ID and unique app-name matches as review-only evidence, and avoids broad vendor-prefix matching that could capture another app's data
- **Local by design** collections and uninstall history are stored on this Mac. OSXUtility adds no analytics or account service; Homebrew and configured Sparkle update checks contact their package/update sources when used.
- **Unified OSXClear workspace** groups cache cleanup, large-file and duplicate review, and the Leftover Scanner's app, package-manager, and orphan review flows without adding another OSXClear entry
- **Launch item manager** inspects user and system LaunchAgents and LaunchDaemons, with enable, disable, and remove actions; it also lists OSXUtility's login item
- **Login setting** lets OSXUtility register as a macOS login item
- **Desktop overlay** optionally keeps a small CPU, RAM, and network panel visible across Spaces without taking keyboard focus

BeagleX tools are available from the left sidebar. **Automation** and **OSXLaunch** have direct entries; security scanning, memory monitoring, and cleanup are grouped under **OSXClam**, **OSXStats**, and **OSXClear**. OSXClear contains cache/Mole cleanup, large-file and duplicate review, and Leftover Scanner. The scanner reviews installed apps and package-manager inventory in the existing OSXClear workspace. **OSXUnzip** is a direct sidebar workspace for archive creation, extraction, and default file-handler setup. **OSXSnap** is a separate screenshot and floating-pin workspace below OSXClear. **OSXMotrix** is the download workspace below OSXHosts and uses a separately installed aria2 engine. The sidebar uses direct top-level entries without expandable submenus. BeagleX-specific settings are available in Settings. Scheduled scans run while OSXUtility is open; automatic memory purge is off by default.

### Sidebar Labels

| English | 简体中文 |
| --- | --- |
| Applications | 应用管理 |
| OSXClam | 联合查杀 |
| OSXClear | 深度清理 |
| OSXUnzip | OSXUnzip |
| OSXSnap | 截了个图 |
| OSXHosts | 探索之门 |
| OSXMotrix | 磁力链接 |
| OSXStats | 运行状态 |
| Automation | 自己动着 |
| OSXLaunch | 天赋神通 |

## Requirements

- **Rust stable toolchain** (for building from source)
- **Git LFS** for the bundled Windows/runtime toolchain files
- **Optional [MacPorts](https://www.macports.org/install.php) or Homebrew** for platform tools managed by the application
- **Optional 7-Zip CLI** (`7zz` or `7z`) for 7Z, RAR, and extended archive formats

## Installation

### From Source

1. Clone the repository:
   ```bash
   git lfs install
   git clone https://github.com/Yumore/OSXUtility.git
   cd OSXUtility
   ```

Git LFS must be installed before cloning so the Windows and cross-compilation runtime files are downloaded as real files.

2. Build and run the unified Rust application:
   ```bash
   cargo run --locked --package app-unified
   ```

### Build Release Package

Use the shell entry point to select a release platform, or omit the argument to detect the current operating system:

```bash
scripts/build-release.sh                 # detect the current operating system
scripts/build-release.sh macos           # or linux / windows
# Equivalent: scripts/build-release.sh --platform linux
```

macOS builds and assembles a local `.app`; Linux builds the Cargo release binary and packages it as a `.tar.gz`; Windows runs the existing `BuildRust.ps1 -Action Release` workflow when invoked on Windows. A Windows cross-build from macOS/Linux requires the x86_64 MinGW linker and `windres`, and emits Cargo binaries without Windows release staging. Linux cross-builds require the Rust target and linker for the selected host architecture. macOS app packaging requires a macOS host.

Build the Rust macOS app and Finder extension, then assemble the `.app` bundle:

```bash
cargo build --release --locked --jobs 6 --package app-unified --package finder-uninstall-extension
cargo run --locked --release --package app-macos-packager --bin package-unified-macos
```

The Rust packager writes `dist/OSXUtility-Unified.app`. On Ubuntu 26.04, create a hybrid macOS installer ISO with `cargo run --locked --release --package app-macos-iso-packager --bin package-macos-iso -- [--app /path/to/OSXUtility.app] [--output-dir /path/to/output]`. Publisher signing and notarization are separate release steps. Rust provides signed macOS Sparkle checks and installation, stable/beta/nightly channels, and daily notification preferences; Windows/Linux self-update remains open pending a product-owned feed, signature, and replacement contract.

Finder integration is delivered by the Rust Finder Sync extension. After installing a signed build, enable **OSXUtility Finder Integration** in **System Settings > General > Login Items & Extensions > Finder**. The repository does not contain signing private keys.

Applications remain searchable across the installed app list, and update checks query all detected sources together. Sparkle updates install directly only when the feed archive and embedded EdDSA key pass the app's preflight checks; unsupported formats or signature metadata offer an HTTPS vendor page for manual installation. Homebrew Cask search uses a local SQLite FTS5 index with ranked prefix matching and can fall back to the cached catalog offline. Cask installs use an existing Homebrew when available; otherwise, the app downloads the official Homebrew source tarball into Application Support after the user chooses Install. Homebrew output and download percentages stream to the console. MacPorts remains a separate install dependency.

## Architecture

The active desktop application is the Rust workspace. `runtimes/app-unified` owns the shared egui interface; `app-core` contains cross-platform contracts and policy; platform crates provide Windows and macOS system integrations; `app-material` supplies the shared visual system. Some Rust-covered Swift sources remain because unfinished Swift features still call into them; they can be retired after those remaining call paths migrate. See the [feature organization record](documents/demands/2026-11-08-functional-module-structure.md) and [migration status](documents/demands/2026-11-08-rust-cross-platform-integration.md).

## Keyboard Shortcuts

| Shortcut | Action |
|----------|--------|
| `⌘R` | Refresh installed ports |
| `⇧⌘S` | Sync port tree (`port selfupdate`) |
| `⇧⌘I` | Open MacPorts download page |

## How It Works

OSXUtility wraps the `port` CLI at `/opt/local/bin/port`. It parses command output with compiled regular expressions to populate the UI.

Application update checks run when Applications opens and when the user refreshes the list. The app reads Sparkle feed URLs from installed app metadata, checks App Store receipt apps against the selected store region, and matches installed Homebrew Casks against Homebrew's public catalog. Cask metadata is cached for 12 hours and an expired copy remains available during network failures. The catalog search index uses SQLite FTS5, prefix matching, and BM25 ranking. Only Sparkle Feed URLs and Bundle IDs for apps with an App Store receipt are queried; the full local app list is not uploaded. Sparkle results use the app's verified update flow. App Store install, update, and uninstall actions call an installed `mas` executable; install uses `mas get` for free apps and `mas install` for apps already acquired with the signed-in Apple Account. Install `mas` with Homebrew or MacPorts when it is not present.

Privileged operations (install, uninstall, update, sync) use **AppleScript** to request admin credentials via the system dialog, consolidating batch operations into a single password prompt. Port names are validated and shell-quoted before execution to prevent injection.

### Key Operations

| Operation | Command |
|-----------|---------|
| Search | `port search --name --glob "*query*"` |
| List Installed | `port installed` |
| Check Port Updates | `port outdated` |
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
- [Applite](https://github.com/milanvarady/applite) for reference on Homebrew Cask search, streaming progress, and on-demand Homebrew setup; the adapted Git version shim is licensed under MIT in [ThirdPartyNotices.md](ThirdPartyNotices.md).
- [MotrixMac](https://github.com/ShawnRn/MotrixMac) for reference on aria2-backed download workflows; OSXUtility uses its own RPC service and does not bundle MotrixMac code or the aria2 engine.
- [WhiteSur GTK Theme](https://github.com/vinceliuice/WhiteSur-gtk-theme) for visual inspiration.
- [拾新 (Shixin)](https://github.com/1m01m0/shixin) for reference on local app search and update-source discovery.
- [Uninstally](https://github.com/gostonx/uninstally) for reference on app removal, leftovers, Finder integration, Homebrew package management, collections, and uninstall history. Its MIT license is included in [ThirdPartyNotices.md](ThirdPartyNotices.md).
- [AppList](https://github.com/ura14h/AppList) for reference on macOS app-leftover locations and Bundle ID, Team ID, and App Group matching; OSXUtility implements its review and ownership rules independently.
- [Sparkle](https://github.com/sparkle-project/Sparkle) for signed OSXUtility self-updates; distributed under its MIT license as documented in [ThirdPartyNotices.md](ThirdPartyNotices.md).


## Disclaimer

This is an unofficial third-party application and is not affiliated with or endorsed by the MacPorts Project. Use at your own risk.
