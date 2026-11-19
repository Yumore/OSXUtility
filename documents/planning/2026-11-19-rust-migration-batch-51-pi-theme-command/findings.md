# Findings & Decisions

## Requirements

- The pinned pi-rust TUI reserves `/theme`; no-argument usage opens a selector and an argument selects a named theme.
- The unified app's required theme modes are System, Light, and Dark, persisted through `UserPreferences.theme` and applied by the main app frame.
- Material Agent must route the command locally and never send it to the model or an extension.

## Existing Implementation

- `crate::theme_choice::ThemeChoice` and the application preference already define System, Light, and Dark.
- `MainApp` observes preference changes, saves the preferences, and calls `app_material::apply_theme_preference`.
- `ChatSlashCommand::UnsupportedBuiltin` currently catches `theme`; the shared app theme selector exists only under application settings.
- Upstream pi-rust is pinned at `668d7d7b570954715f7781bf22e005ad83d51b2e` and licensed MIT.

## Scope

- This maps `/theme` to global Material theme settings and supports only the three user-requested modes.
- Upstream TUI monochrome and discovered terminal palettes remain outside the Material theme contract.
