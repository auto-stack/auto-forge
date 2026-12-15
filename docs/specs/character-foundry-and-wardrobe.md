# Character Foundry & Wardrobe/Gear Studio

> Spec ID: `SD-CHAR2D-01` (established by `PLAN-031`)

## 1. Character Recipe & Equipment Registry Assets (`forge-runtime::character_gear`)
- `ForgeCharacterDoc` (`schema: "autoforge.char2d.v1"`, saved at `assets/characters/hero.char.json` and `assets/characters/npc_XX.char.json`) stores deterministic seed & appearance attributes (`face_style`, `hair_style`, `skin_tone`, `hair_color`, `eye_color`, `body_build`, `height_scale`), slot equipment bindings (`BTreeMap<GearSlot, String>`), and a Z-ordered `agp::render2d::anim2d::PaperDollRig`.
- `ForgeItemRegistryDoc` (`schema: "autoforge.gear2d.v1"`, saved at `assets/items/registry.json`) holds starter and prompt-forged `GearItemDef` definitions combining `agp::gameplay2d::inventory::{ItemDef, ItemQuality}`, `GearSlot` (`Head`, `Armor`, `Cape`, `MainHand`, `OffHand`), `visual_style`, RGBA `tint`, `GearStats` (`atk`, `def`, `spd`, `hp`, `crit_pct`), and `affixes`, binding cleanly into `agp::gameplay2d::inventory::ItemRegistry`.
- `synthesize_paperdoll_atlas` generates a `256x448` (4 walk frames × 7 Z-layered rows of 64×64) pixel-art layer atlas (`assets/sprites/paperdoll_layers.png`) where gear silhouettes use high-contrast grayscale luminance tinted cleanly at composite time via `PaperDollRig::compose` and `SpriteFxCmd`.

## 2. Minimalist Character Foundry & Wardrobe Modals (`forge-studio::character_studio`)
- Accessible from top bar `Studios` -> `Character Foundry` (`open-char-foundry`) and `Wardrobe & Gear` (`open-wardrobe-studio`), preserving `SD-MINUI-01` minimalist defaults and dismissing on `Escape`.
- **Character Foundry (`char-foundry-modal`)**: interactive `PaperDollPreviewCanvas` with `Turn`/`Step` facing/frame preview, deterministic SplitMix64 seed stepping (`Seed -` / `Seed +` / `Randomize`), face/hair/skin/hair-color/eye-color/build/height controls, and one-click `Batch 4 NPCs` (`npc_01`..`npc_04`).
- **Wardrobe & Gear Studio (`wardrobe-studio-modal`)**: slot tabs (`Head`, `Armor`, `Cape`, `MainHand`, `OffHand`), instant equip/unequip, tint swatches (`Steel`, `Cobalt`, `Crimson`, `Emerald`, `Gold`, `Obsidian`), `ATK`/`DEF`/quality stat editing, and prompt-driven deterministic `ForgeItemRegistryDoc::generate_for_style`.
- When persisted, Studio Edit/Create viewports and 60Hz `Play` (`StepPlay` / `WindowedStudioApp`) composite the active `PaperDollRig` character facing & walk stride onto `scout`/`player` and report `Char <name> ATK:<atk> DEF:<def>` in the Play HUD.

## 3. Standalone Cold Bundle & `forge-player.exe` Parity (`forge-outputs` / `forge-player`)
- `StandaloneBundleManifest` adds `character_2d: Option<BundleCharacter2d>` (`char_path`, `registry_path`, `layers_atlas_path`), staging `assets/characters/*.json`, `assets/items/*.json`, and `assets/sprites/paperdoll_layers.png` into standalone cold bundles.
- `forge-player` (`ColdPaperDoll`) binds `agp::render2d::anim2d::PaperDollRig` and `agp::gameplay2d::inventory::ItemRegistry` directly with zero `forge-*`, `ureq`, or `auto-lang-cli` dependencies, rendering identical multi-layer tinted paper-doll characters and displaying `Char <name> | Gear <n> | ATK <atk> DEF <def>` in the HUD.
