# Findings & Decisions

## Requirements
- From the annotated screenshot, remove the in-content top bar containing the `OSXUtility` wordmark, `Material 工作区` label, and top-right Preferences button. Preserve the operating-system title bar and the left-side workspace navigation.
- Align common single-line text inputs and buttons to a consistent outer height, especially the model catalog filter and its refresh button. Apply this through shared Material styling so other feature screens follow the same sizing.
- Keep the existing system/light/dark theme setting, purple Material palette, language support, and current navigation behavior.
- The screenshot's page content and model names are reference context only; the actionable annotations are `delete` on the content header and `高度不统一` on the filter controls.

## Research Findings
- The duplicate header is rendered once in `runtimes/app-unified/src/main.rs` as `TopBottomPanel::top("top_bar")`. Its Preferences button routes to `Page::Preferences`; the left navigation already has a Preferences item.
- `runtimes/app-material/src/lib.rs` is the shared theme boundary. It currently sets a palette, button padding, item spacing, and heading size, but no explicit common field/button height.
- Numerous feature panels build `egui::TextEdit` controls directly, so local-only adjustment of the AI catalog filter would not satisfy the global request.
- egui 0.33.3's `TextEdit` calculates its outer height with `desired_outer_size.at_least(min_size)`, where the minimum is the style's `interact_size`; buttons also use that shared minimum. Setting its vertical dimension therefore makes both single-line fields and action buttons at least the same height while multiline fields keep their requested row height.
- The model catalog filter uses `ui.text_edit_singleline` next to `ui.button("Refresh catalog")`; it has no page-specific size override and will inherit the global Material metric.
- Preferences and tray errors already have full detail in the Preferences page. The removed global bar currently exposes a compact warning everywhere, so retain the localized warning label in the left navigation with its underlying error available on hover.
- The existing dark palette is `#141218` surface, `#211F26` container, lavender `#D0BCFF` primary, and purple `#4F378B` primary container. Keep these rather than introducing an unrelated color direction.

### Design plan and critique

**Tokens:** keep the current Material colors; use the existing proportional type scale and monospaced text for identifiers; establish one compact interactive row height in the shared theme, with multiline editors retaining content-driven height.

**Layout:** content becomes a single page canvas beside the existing left navigation. A model filter row remains left aligned and uses one shared control height:

```text
Before: [OSXUtility | Material 工作区                     Preferences]
        [Workspace navigation] [Page content]

After:  [Workspace navigation] [Page content]
                                [Filter label] [Input────────────] [Refresh]
```

**Principles:** remove duplicated chrome; keep page content as the visual focus; align controls by their outer bounds; preserve platform window chrome and existing information architecture.

**Critique:** A full palette or typography reset would be a generic redesign unsupported by the annotations. The selected changes are deliberately limited to the two marked inconsistencies and are implemented at shared boundaries.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use shared egui sizing metrics for single-line fields and action buttons rather than touching each panel. | The requested height consistency is global and the repository has many direct `TextEdit` call sites. |
| Leave multiline editors, navigation item height, and page-specific content spacing alone unless shared sizing demonstrably changes them. | Avoid unintended layout changes to large forms, chat composers, and dense tables. |
| Set the shared control minimum to 40 points. | This matches the existing 40-point navigation item height and provides a consistent Material-sized target for text fields, buttons, and other clickable controls. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The planning initializer defaults to a repository `.planning/` path, which conflicts with project instructions. | Initialized in `/tmp` and moved the plan directory into `documents/planning/2026-11-23-global-ui-material-style/`; all project planning artifacts stay under `documents/planning/`. |

## Resources
-
