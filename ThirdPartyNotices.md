# Third-Party Notices

## XStats CPU sampler

`OSXUtility/Services/OSXStatsCPUSampler.swift` is adapted from `CPUSampler.swift` in [ysicing/XStats](https://github.com/ysicing/XStats). Copyright © 2026 ysicing. The adapted file is licensed under AGPL-3.0-or-later. The full license text is in [LICENSES/XStats-AGPL-3.0-or-later.txt](LICENSES/XStats-AGPL-3.0-or-later.txt).

## Machunt macOS security scanner

`OSXUtility/Resources/machunt.sh` includes Machunt v2.0.0 from [mobinert/machunt](https://github.com/mobinert/machunt), pinned at commit `ee21b2ac86528d4a9581bd93fd069de33c519e8e`. Copyright © 2026 Mobin Erteghaie. Machunt is licensed under the MIT License; the full license text is bundled at `OSXUtility/Resources/Machunt-LICENSE.txt`.

OSXUtility modifications add an app-integration mode that skips Apple Events login-item access and persistent home-directory baseline writes, records background-item inventory and non-Apple kernel/system extensions as structured findings, and checks Hosts mappings outside the GitHub block managed by OSXHosts. The app separately checks that managed block against the fingerprint saved after the last successful OSXHosts update. Runtime reports and temporary scanner files are created in a unique temporary directory and removed after parsing.
