# FX, 2D Lighting, InputMap & Play Debug Overlay

> Spec ID: `SD-FXDBG-01` (established by `PLAN-033`)

## 1. Unified FX, Time-of-Day Lighting, InputMap & Audio Manifests (`forge-runtime::fx_input_audio`)
- `ForgeFxLightingDoc` (`schema: "forge.fx2d.v1"`, saved at `assets/fx/default.fx2d.json`) configures `Fx2dPresetKind` (`Fireflies`, `Rain`, `Snow`, `Petals`, `SoilBurst`, `WaterSplash`, `None`) backed by `agp::render2d::particles2d::ParticleEmitter2d`, normalized 24-hour lighting (`time_of_day`, `ambient_enabled`, `day_night_auto`) sampled via `agp::render2d::lighting2d::{CanvasModulate, DayNightCurve2D}`, and radial `PointLight2d` entries (`ForgePointLightDef`).
- `InputMapDoc` (`agp::input2d::InputMapDoc`, saved at `assets/input/default.inputmap.json`) supports persistent action rebinding (`rebind_action_primary`, `normalize_key_to_input_code`) and runtime evaluation via `InputState2D` (`get_vector`, `is_action_just_pressed`, buffered `jump`). Note `InputState2D::get_vector` uses screen `+Y` down; Play mode negates `v[1]` when driving `+Y`-up `Play2dWorld`.
- `ForgeAudioEventMapDoc` (`schema: "forge.audio_events.v1"`, saved at `assets/audio/sfx_events.json`) binds gameplay events (`jump`, `interact`, `footstep`, `hit`) and ambient BGM to deterministic PCM16 WAV assets (`synthesize_wav_pcm16`) playable by `agp::audio::AudioEngine`.

## 2. Minimalist FX & InputMap Studios + `F3` Play Debug Overlay (`forge-studio`)
- Preserving `SD-MINUI-01` minimalist defaults, `Studios` menu opens centered modals `fx-studio-modal` (`FX & Lighting`) and `inputmap-modal` (`InputMap & Audio`), both dismissible on `Escape`.
- `FxPreviewCanvas` provides live real-time particle emitter + `DayNightCurve2D` ambient modulation + radial `PointLight2d` previewing; Play/Edit viewports only apply ambient veils when `has_persisted_fx` is set so unconfigured projects keep default lighting.
- `StudioRuntime::step_play_frame` evaluates `InputState2D` across held keys, triggers event SFX (`sfx:jump`, `sfx:interact`, `sfx:hit`), steps persisted FX emitters/day-night cycle, and captures live `PlayDebugSnapshot` state.
- `F3` (`TogglePlayDebug` / `NamedKey::F3`) toggles the `Play Debug` overlay in Studio and `forge-player`: green wireframe colliders for player and solid TileMap cells, velocity vector line, and an interactive telemetry card (`FPS`, `frame_ms`, `Pos`, `Vel`, `Move`, `Anim`, `Facing`, `Particles`, `ToD`, `Ambient`, and recent SFX/debug events).

## 3. Standalone Cold Bundle & `forge-player.exe` Parity (`forge-outputs` / `forge-player`)
- `StandaloneBundleManifest` includes `fx_config: Option<BundleFxConfig2d>` (`fx_path`, `inputmap_path`, `audio_map_path`), syncing `assets/fx/*.json`, `assets/input/*.json`, `assets/audio/*.json`, and `.wav`/`.ogg` assets into standalone cold bundles.
- `forge-player.exe` (`ColdFxRuntime`, using `agp::input2d`, `agp::render2d::{lighting2d, particles2d}`, and `agp::audio` directly with zero `forge-*`, `ureq`, or `auto-lang-cli` dependencies) supports `--debug-overlay` CLI flag and `F3` key toggle with full Play visual and input parity.
