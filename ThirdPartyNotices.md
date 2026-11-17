# Third-Party Notices

## Applite Homebrew integration reference

The Rust Homebrew integration retains Applite-derived ideas for pseudo-terminal progress output and a private Homebrew fallback. Its small Git version shim is adapted from Applite's `GitShim.swift`. Copyright © 2023-2026 Milán Várady. Applite is licensed under the MIT License; the full text is in [LICENSES/Applite-MIT.txt](LICENSES/Applite-MIT.txt). The ranked local catalog search was confined to a retired Swift helper with no product call sites and was not carried into Rust.

When no system Homebrew is available, OSXUtility downloads the official Homebrew `main` tarball at the user's request and installs it in the user's Application Support directory. It is not bundled in the app; the upstream source and its license files remain in that runtime installation.

## Uninstally uninstaller integration reference

The application-uninstall workflow uses the upstream [gostonx/uninstally](https://github.com/gostonx/uninstally) localization catalog and feature behavior as a reference. Reference source revision: `26ac1a0e967c0effac390122ef4f1ab8f61409a1`. The repository is licensed under MIT; the full text is in [LICENSES/Uninstally-MIT.txt](LICENSES/Uninstally-MIT.txt).

## Sparkle software updates

OSXUtility links Sparkle 2.10.1 from the official `sparkle-project/Sparkle` Swift package for application self-updates and release channels. Sparkle is distributed under its MIT license; the upstream license file is in [LICENSES/Sparkle-MIT.txt](LICENSES/Sparkle-MIT.txt).

## Rust macOS system bindings

The Rust macOS monitoring implementation uses `objc2-io-kit` 0.3.2 and `objc2-core-foundation` 0.3.2 from [madsmtm/objc2](https://github.com/madsmtm/objc2), licensed under Zlib OR Apache-2.0 OR MIT. The crates are consumed as Cargo dependencies without local source modifications; Cargo.lock pins the versions.

The Rust CPU monitoring implementation uses `mach2` 0.6.0 from [JohnTitor/mach2](https://github.com/JohnTitor/mach2), licensed under BSD-2-Clause OR MIT OR Apache-2.0, and `libc` 0.2.191 from [rust-lang/libc](https://github.com/rust-lang/libc), licensed under MIT OR Apache-2.0. They provide the macOS Mach port and host CPU statistics bindings; no upstream source is modified. macOS thermal status uses Apple's Foundation `NSProcessInfo` binding from `objc2-foundation`.

## XStats CPU sampler

The retired Swift file `OSXUtility/Features/Monitoring/Services/OSXStatsCPUSampler.swift` was adapted from `CPUSampler.swift` in [ysicing/XStats](https://github.com/ysicing/XStats). No XStats-derived source is present in the Rust implementation. Copyright © 2026 ysicing. The legacy source's AGPL-3.0-or-later license text remains in [LICENSES/XStats-AGPL-3.0-or-later.txt](LICENSES/XStats-AGPL-3.0-or-later.txt).

## Machunt macOS security scanner

`OSXUtility/Resources/machunt.sh` retains Machunt v2.0.0 from [mobinert/machunt](https://github.com/mobinert/machunt), pinned at commit `ee21b2ac86528d4a9581bd93fd069de33c519e8e`, for standalone `--deep` and report workflows; the macOS app no longer executes or bundles this Bash source. The app-visible security audit is implemented in Rust. Copyright © 2026 Mobin Erteghaie. Machunt is licensed under the MIT License; the full license text is retained at `OSXUtility/Resources/Machunt-LICENSE.txt` and included in app license notices.

OSXUtility modifications add an app-integration mode that skips Apple Events login-item access and persistent home-directory baseline writes, records background-item inventory and non-Apple kernel/system extensions as structured findings, and checks Hosts mappings outside the GitHub block managed by OSXHosts. The app separately checks that managed block against the fingerprint saved after the last successful OSXHosts update. Runtime reports and temporary scanner files are created in a unique temporary directory and removed after parsing.

## TwinClams ClamAV community signatures

OSXClam downloads the `twinclams.ldb`, `twinclams.hdb`, and `twinwave.ign2` signature files from the rolling `master` branch of [splunk/twinclams](https://github.com/splunk/twinclams) at runtime; no rule data is bundled in the application. Copyright © 2019 TwinWave Security. The repository is licensed under BSD 2-Clause; the full license text is in [LICENSES/TwinClams-BSD-2-Clause.txt](LICENSES/TwinClams-BSD-2-Clause.txt). The downloaded rules are stored per-user, validated by the installed ClamAV scanner before activation, and loaded alongside every detected official ClamAV database directory when scanning. The Rust migration does not modify upstream files.

The ClamAV engine is detected as a separately installed MacPorts or Homebrew tool; OSXUtility does not bundle the scanner executable.

## Mole cleanup CLI

OSXClear invokes the separately installed [tw93/Mole](https://github.com/tw93/Mole) CLI for `mo clean --dry-run` and reads its review list. If Mole is missing, a user-started scan installs the official release `V1.69.0`, pinned to commit `5e44e5a7755cbce2e0d9c782ccbf6a5ddb624235`, under the current user's `~/.local/bin`. Mole is [GPL-3.0 licensed](https://github.com/tw93/Mole/blob/V1.69.0/LICENSE). OSXUtility does not bundle Mole or copy its source; it does not invoke the destructive `mo clean` command.

## Mac App Store CLI

Applications calls the separately installed [mas-cli/mas](https://github.com/mas-cli/mas) CLI for App Store install, update, and uninstall actions. Upstream is [MIT licensed](https://github.com/mas-cli/mas/blob/main/LICENSE). The executable is not bundled or pinned because its version is managed by the user's Homebrew or MacPorts installation; OSXUtility invokes documented `mas` commands without incorporating mas source.

## OSXUnzip archive engines

OSXUnzip uses `MacZipCore` from [wzlstudy/MacZip](https://github.com/wzlstudy/MacZip), pinned to revision `f41d40b9dbfa86e4fd2ab25e4418a89ee49abb8f`, for ZIP/TAR.GZ archive creation and common archive extraction. It uses `LiteZipCore` from [gentpan/LiteZip](https://github.com/gentpan/LiteZip), pinned to revision `ea3ad1242a6ab44e1099aca0520b84383dc3c4e8`, for extended extraction formats. Both upstream projects declare MIT licensing. The complete MIT notices are bundled in `OSXUtility/Resources/OSXUnzip-Licenses.md`.

The [kadevin/ilab-zip](https://github.com/kadevin/ilab-zip) repository is pinned as an integration reference at `bbb3af4d1dfafc99d8e6ca256396ae6bd157b207`. It is an application project, not a Swift Package library. Its repository is LGPL-2.1 and its 7zz engine carries an unRAR restriction. OSXUtility does not copy its source or executable; extended formats use a compatible 7zz/7z command already installed by the user.
