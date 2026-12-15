# Production App Controls, Dynamic Lists & Local Persistence

> Spec ID: `SD-APPUI-01` (established by `PLAN-034`)

## 1. Extended App Projection & Persistence Contract (`forge-runtime`)
- `VerifiedWidgetElement` (`crates/forge-runtime/src/language.rs`) projects rich desktop App metadata alongside `tag`, `label`, `style`, and `bind_field`: `src`, `cond`, `for_var`, `for_source`, `options`, `min_val`, `max_val`, `page_id`, `else_children`, and `ComponentViewItem::Cond` (`if`) / `ComponentViewItem::For` (`for`).
- `AppDataStore` (`crates/forge-runtime/src/app_data.rs`, `schema: "forge.app_data.v1"`, saved at `app_data.json`) provides typed KV accessors (`get_str`/`set_str`, `get_bool`/`set_bool`, `get_f32`/`set_f32`, `delete_key`), list CRUD (`add_list_item`, `toggle_list_item`, `delete_list_item`, `clear_done`, `filtered_list_items`, `completion_ratio`), conditional evaluation (`eval_condition`), template interpolation (`interpolate_template` for `#{kv.<k>}` / `#{<list>.done|total|pct}`), and declarative `@...` action dispatch (`@page:<id>`, `@list:add|toggle|delete|clear_done`, `@kv:set|toggle`).

## 2. Studio Live App Controls & AutoUI Token Rendering (`forge-studio`)
- `ProductSurfaceUi` renders `scrollable`, `card`, `tabs`, `page`, `list`/`for`, `if`, `checkbox`, `switch`/`toggle`, `select`/`picker`, `slider`, `progress`, and `image` using AutoUI `ResolvedThemeTokens` + `AutoUiBoxStyle`.
- Interactive App state mutations (`ToggleBool`, `SliderChanged`, `SelectChanged`, `AppAction`, `@...` button presses, `InputChanged`) immediately persist back to `<project_root>/app_data.json`.

## 3. Standalone Cold Bundle & `forge-player.exe` Parity (`forge-outputs` / `forge-player`)
- `BundleWidgetNode` mirrors all extended control fields, and `build_standalone_bundle` copies `app_data.json` plus `assets/*` into `WidgetApp` cold bundles.
- `forge-player.exe` (`ColdAppDataStore` + `render_player_bundle_node` with zero `forge-*`, `ureq`, or `auto-lang-cli` dependencies) supports `--data-file <path>` and `--app-action <cmd>` alongside full interactive `winit`/`wgpu` persistence across separate process launches.
