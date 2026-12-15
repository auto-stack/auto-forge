//! FX particles, 2D time-of-day lighting, InputMap, and audio event runtime helpers
//! backed by `agp::render2d::{particles2d, lighting2d}`, `agp::input2d`, and `agp::audio`.

use std::fs;
use std::path::{Path, PathBuf};

use agp::input2d::{InputBinding, InputMapDoc, INPUT_MAP_SCHEMA};
use agp::render2d::lighting2d::{CanvasModulate, DayNightCurve2D, DayNightSample, PointLight2d};
use agp::render2d::particles2d::{ParticleEmitter2d, ParticleEmitterConfig, ParticlePreset};
use serde::{Deserialize, Serialize};

pub const DEFAULT_INPUT_MAP_REL: &str = "assets/input/default.inputmap.json";
pub const DEFAULT_AUDIO_MAP_REL: &str = "assets/audio/sfx_events.json";
pub const DEFAULT_FX_DOC_REL: &str = "assets/fx/default.fx2d.json";
pub const FX_DOC_SCHEMA: &str = "forge.fx2d.v1";
pub const AUDIO_MAP_SCHEMA: &str = "forge.audio_events.v1";

/// Supported 2D particle presets for the FX Studio and cold Player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fx2dPresetKind {
    None,
    #[default]
    Fireflies,
    Rain,
    Snow,
    Petals,
    SoilBurst,
    WaterSplash,
}

impl Fx2dPresetKind {
    pub fn all() -> &'static [Self] {
        &[
            Self::Fireflies,
            Self::Rain,
            Self::Snow,
            Self::Petals,
            Self::SoilBurst,
            Self::WaterSplash,
            Self::None,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Fireflies => "Fireflies",
            Self::Rain => "Rain",
            Self::Snow => "Snow",
            Self::Petals => "Petals",
            Self::SoilBurst => "Soil Burst",
            Self::WaterSplash => "Water Splash",
        }
    }

    pub fn to_agp_preset(self) -> Option<ParticlePreset> {
        match self {
            Self::None => None,
            Self::Fireflies => Some(ParticlePreset::Fireflies),
            Self::Rain => Some(ParticlePreset::Rain),
            Self::Snow => Some(ParticlePreset::Snow),
            Self::Petals => Some(ParticlePreset::Petals),
            Self::SoilBurst => Some(ParticlePreset::SoilBurst),
            Self::WaterSplash => Some(ParticlePreset::WaterSplash),
        }
    }
}

/// Persisted radial 2D point light entry inside `ForgeFxLightingDoc`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForgePointLightDef {
    pub id: String,
    pub position: [f32; 2],
    pub radius: f32,
    pub color: [f32; 3],
    pub intensity: f32,
}

impl ForgePointLightDef {
    pub fn to_agp(&self) -> PointLight2d {
        PointLight2d::radial(self.position, self.radius, self.color, self.intensity)
    }
}

/// Persisted 2D FX particles + ambient day/night lighting + point lights manifest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForgeFxLightingDoc {
    pub schema: String,
    pub preset: Fx2dPresetKind,
    pub emission_rate: f32,
    /// Normalized 24h day fraction (`0.0` midnight, `0.25` dawn, `0.50` noon, `0.78` dusk).
    pub time_of_day: f32,
    pub ambient_enabled: bool,
    #[serde(default)]
    pub day_night_auto: bool,
    pub lights: Vec<ForgePointLightDef>,
}

impl Default for ForgeFxLightingDoc {
    fn default() -> Self {
        Self {
            schema: FX_DOC_SCHEMA.to_string(),
            preset: Fx2dPresetKind::Fireflies,
            emission_rate: 14.0,
            time_of_day: 0.76,
            ambient_enabled: true,
            day_night_auto: false,
            lights: vec![
                ForgePointLightDef {
                    id: "torch_plaza".to_string(),
                    position: [-1.4, 0.8],
                    radius: 2.8,
                    color: [1.0, 0.72, 0.34],
                    intensity: 1.15,
                },
                ForgePointLightDef {
                    id: "lantern_east".to_string(),
                    position: [1.8, -0.6],
                    radius: 2.4,
                    color: [0.54, 0.86, 1.0],
                    intensity: 0.95,
                },
            ],
        }
    }
}

impl ForgeFxLightingDoc {
    pub fn day_night_sample(&self) -> DayNightSample {
        DayNightCurve2D::stardew_default().sample(self.time_of_day)
    }

    pub fn ambient_modulate(&self) -> CanvasModulate {
        if !self.ambient_enabled {
            return CanvasModulate::default();
        }
        CanvasModulate::from_time_of_day(self.time_of_day)
    }

    pub fn to_agp_lights(&self) -> Vec<PointLight2d> {
        self.lights.iter().map(ForgePointLightDef::to_agp).collect()
    }

    pub fn build_emitter(&self) -> Option<ParticleEmitter2d> {
        let preset = self.preset.to_agp_preset()?;
        let mut cfg =
            ParticleEmitterConfig::preset(preset, "fx_particles", [0, 0, 16, 16], [0.0, 0.0]);
        cfg.box_extents = [4.5, 2.8];
        cfg.rate = self.emission_rate.clamp(1.0, 120.0);
        if matches!(
            preset,
            ParticlePreset::Rain | ParticlePreset::Snow | ParticlePreset::Petals
        ) {
            // Keep screen-top rain/snow velocities aligned with world-up (+Y) or gentle fall.
            cfg.vel_min[1] = -cfg.vel_min[1].abs().max(0.4);
            cfg.vel_max[1] = -cfg.vel_max[1].abs().max(0.6);
            cfg.gravity[1] = -cfg.gravity[1].abs();
        }
        Some(ParticleEmitter2d::new(cfg))
    }
}

/// Gameplay event -> sound asset binding for Studio and cold Player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioEventBinding {
    pub event: String,
    pub asset_rel: String,
    pub volume: f64,
    pub pitch: f64,
}

/// Persisted event-to-SFX + BGM config manifest (`assets/audio/sfx_events.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForgeAudioEventMapDoc {
    pub schema: String,
    pub master_muted: bool,
    pub bgm_asset_rel: String,
    pub bgm_volume: f64,
    pub bindings: Vec<AudioEventBinding>,
}

impl Default for ForgeAudioEventMapDoc {
    fn default() -> Self {
        Self {
            schema: AUDIO_MAP_SCHEMA.to_string(),
            master_muted: false,
            bgm_asset_rel: "assets/audio/ambient_bgm.wav".to_string(),
            bgm_volume: 0.35,
            bindings: vec![
                AudioEventBinding {
                    event: "jump".to_string(),
                    asset_rel: "assets/audio/jump.wav".to_string(),
                    volume: 0.85,
                    pitch: 1.0,
                },
                AudioEventBinding {
                    event: "interact".to_string(),
                    asset_rel: "assets/audio/interact.wav".to_string(),
                    volume: 0.80,
                    pitch: 1.0,
                },
                AudioEventBinding {
                    event: "footstep".to_string(),
                    asset_rel: "assets/audio/footstep.wav".to_string(),
                    volume: 0.45,
                    pitch: 1.0,
                },
                AudioEventBinding {
                    event: "hit".to_string(),
                    asset_rel: "assets/audio/hit.wav".to_string(),
                    volume: 0.85,
                    pitch: 0.92,
                },
            ],
        }
    }
}

impl ForgeAudioEventMapDoc {
    pub fn find_event(&self, event: &str) -> Option<&AudioEventBinding> {
        self.bindings.iter().find(|b| b.event == event)
    }
}

pub fn project_has_fx_doc(project_root: &Path) -> bool {
    project_root.join(DEFAULT_FX_DOC_REL).is_file()
}

pub fn project_has_input_map(project_root: &Path) -> bool {
    project_root.join(DEFAULT_INPUT_MAP_REL).is_file()
}

pub fn project_has_audio_map(project_root: &Path) -> bool {
    project_root.join(DEFAULT_AUDIO_MAP_REL).is_file()
}

pub fn load_fx_doc_or_default(project_root: &Path) -> ForgeFxLightingDoc {
    let path = project_root.join(DEFAULT_FX_DOC_REL);
    let Ok(bytes) = fs::read(path) else {
        return ForgeFxLightingDoc::default();
    };
    serde_json::from_slice::<ForgeFxLightingDoc>(&bytes)
        .ok()
        .filter(|d| d.schema == FX_DOC_SCHEMA)
        .unwrap_or_default()
}

pub fn save_fx_doc(project_root: &Path, doc: &ForgeFxLightingDoc) -> Result<PathBuf, String> {
    let path = project_root.join(DEFAULT_FX_DOC_REL);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create fx dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(doc).map_err(|e| format!("serialize fx doc: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("write fx doc: {e}"))?;
    Ok(path)
}

pub fn load_input_map_or_default(project_root: &Path) -> InputMapDoc {
    let path = project_root.join(DEFAULT_INPUT_MAP_REL);
    InputMapDoc::load_file(&path).unwrap_or_default()
}

pub fn save_input_map(project_root: &Path, doc: &InputMapDoc) -> Result<PathBuf, String> {
    let path = project_root.join(DEFAULT_INPUT_MAP_REL);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create input dir: {e}"))?;
    }
    let mut normalized = doc.clone();
    normalized.schema = INPUT_MAP_SCHEMA.to_string();
    normalized.save_file(&path)?;
    Ok(path)
}

pub fn rebind_action_primary(doc: &mut InputMapDoc, action: &str, key_code: &str) {
    let normalized = normalize_key_to_input_code(key_code);
    let entry = doc.actions.entry(action.to_string()).or_default();
    entry.retain(|b| !matches!(b, InputBinding::Key { code } if code == &normalized));
    entry.insert(0, InputBinding::Key { code: normalized });
}

pub fn format_action_bindings(doc: &InputMapDoc, action: &str) -> String {
    let Some(list) = doc.actions.get(action) else {
        return "-".to_string();
    };
    if list.is_empty() {
        return "-".to_string();
    }
    list.iter()
        .map(|b| match b {
            InputBinding::Key { code } => code.clone(),
            InputBinding::MouseButton { button } => format!("Mouse:{button}"),
            InputBinding::MouseWheel { dir } => {
                if *dir >= 0 {
                    "WheelUp".to_string()
                } else {
                    "WheelDown".to_string()
                }
            }
            InputBinding::GamepadButton { button } => format!("Pad:{button:?}"),
            InputBinding::GamepadAxis { axis, dir, .. } => {
                format!("Axis:{axis:?}{}", if *dir >= 0 { "+" } else { "-" })
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn binding_summary_list(doc: &InputMapDoc) -> Vec<(String, String)> {
    doc.actions
        .keys()
        .map(|action| (action.clone(), format_action_bindings(doc, action)))
        .collect()
}

/// Converts Iced/script key names (`"w"`, `"ArrowUp"`, `" "`) into `InputMapDoc` key codes (`"KeyW"`, `"ArrowUp"`, `"Space"`).
pub fn normalize_key_to_input_code(key: &str) -> String {
    let trimmed = key.trim();
    match trimmed {
        "" => String::new(),
        " " | "Space" | "space" => "Space".to_string(),
        "Enter" | "enter" => "Enter".to_string(),
        "Escape" | "escape" | "Esc" => "Escape".to_string(),
        "Tab" | "tab" => "Tab".to_string(),
        "ArrowUp" | "Up" | "up" => "ArrowUp".to_string(),
        "ArrowDown" | "Down" | "down" => "ArrowDown".to_string(),
        "ArrowLeft" | "Left" | "left" => "ArrowLeft".to_string(),
        "ArrowRight" | "Right" | "right" => "ArrowRight".to_string(),
        "ShiftLeft" | "Shift" => "ShiftLeft".to_string(),
        "ControlLeft" | "Ctrl" => "ControlLeft".to_string(),
        "F3" | "f3" => "F3".to_string(),
        "F6" | "f6" => "F6".to_string(),
        other if other.starts_with("Key") || other.starts_with("Digit") => other.to_string(),
        other if other.len() == 1 => {
            let ch = other.chars().next().unwrap_or('a');
            if ch.is_ascii_alphabetic() {
                format!("Key{}", ch.to_ascii_uppercase())
            } else if ch.is_ascii_digit() {
                format!("Digit{ch}")
            } else {
                other.to_string()
            }
        }
        other => other.to_string(),
    }
}

pub fn load_audio_map_or_default(project_root: &Path) -> ForgeAudioEventMapDoc {
    let path = project_root.join(DEFAULT_AUDIO_MAP_REL);
    let Ok(bytes) = fs::read(path) else {
        return ForgeAudioEventMapDoc::default();
    };
    serde_json::from_slice::<ForgeAudioEventMapDoc>(&bytes)
        .ok()
        .filter(|d| d.schema == AUDIO_MAP_SCHEMA)
        .unwrap_or_default()
}

pub fn save_audio_map(project_root: &Path, doc: &ForgeAudioEventMapDoc) -> Result<PathBuf, String> {
    let path = project_root.join(DEFAULT_AUDIO_MAP_REL);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create audio dir: {e}"))?;
    }
    ensure_default_sfx_wavs(project_root, doc)?;
    let json =
        serde_json::to_string_pretty(doc).map_err(|e| format!("serialize audio map: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("write audio map: {e}"))?;
    Ok(path)
}

/// Generates a deterministic mono 22050 Hz PCM16 WAV buffer playable directly by `agp::audio::AudioEngine`.
pub fn synthesize_wav_pcm16(
    freq_start_hz: f32,
    freq_end_hz: f32,
    duration_secs: f32,
    decay: f32,
) -> Vec<u8> {
    let sample_rate: u32 = 22_050;
    let num_samples = ((sample_rate as f32 * duration_secs.clamp(0.04, 2.0)) as u32).max(256);
    let data_bytes = num_samples * 2;
    let riff_size = 36 + data_bytes;

    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    let mut phase = 0.0f32;
    for idx in 0..num_samples {
        let t = idx as f32 / num_samples as f32;
        let freq = freq_start_hz + (freq_end_hz - freq_start_hz) * t;
        phase += std::f32::consts::TAU * freq / sample_rate as f32;
        let env = (1.0 - t).powf(decay.max(0.2)) * (t * 24.0).min(1.0);
        let sample = (phase.sin() * 0.42 * env * i16::MAX as f32) as i16;
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

pub fn synthesize_default_event_wav(event_or_rel: &str) -> Vec<u8> {
    let lower = event_or_rel.to_ascii_lowercase();
    if lower.contains("jump") {
        synthesize_wav_pcm16(360.0, 740.0, 0.14, 1.4)
    } else if lower.contains("interact") {
        synthesize_wav_pcm16(520.0, 880.0, 0.12, 1.6)
    } else if lower.contains("footstep") {
        synthesize_wav_pcm16(190.0, 95.0, 0.08, 2.2)
    } else if lower.contains("bgm") {
        synthesize_wav_pcm16(220.0, 261.63, 0.65, 0.45)
    } else {
        synthesize_wav_pcm16(440.0, 290.0, 0.15, 1.5)
    }
}

pub fn ensure_default_sfx_wavs(
    project_root: &Path,
    doc: &ForgeAudioEventMapDoc,
) -> Result<(), String> {
    let mut paths = vec![doc.bgm_asset_rel.as_str()];
    for b in &doc.bindings {
        paths.push(b.asset_rel.as_str());
    }
    for rel in paths {
        if rel.trim().is_empty() {
            continue;
        }
        let full = project_root.join(rel);
        if full.is_file() {
            continue;
        }
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create wav dir: {e}"))?;
        }
        let wav = synthesize_default_event_wav(rel);
        fs::write(&full, wav).map_err(|e| format!("write wav {}: {e}", full.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use agp::audio::AudioEngine;
    use agp::input2d::InputState2D;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_tmp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("autoforge_plan033_{tag}_{nanos}"));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn input_map_rebind_and_state_roundtrip() {
        let dir = unique_tmp_dir("input");
        let mut doc = load_input_map_or_default(&dir);
        rebind_action_primary(&mut doc, "jump", "KeyK");
        save_input_map(&dir, &doc).expect("save inputmap");

        let reloaded = load_input_map_or_default(&dir);
        assert!(format_action_bindings(&reloaded, "jump").contains("KeyK"));

        let mut state = InputState2D::new(reloaded);
        state.set_key("KeyD", true);
        state.set_key("KeyK", true);
        state.step(1.0 / 60.0);
        let vec2 = state.get_vector("move_left", "move_right", "move_up", "move_down");
        assert!(vec2[0] > 0.5);
        assert!(state.is_action_just_pressed("jump"));
        assert!(state.is_buffered("jump"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fx_doc_particles_and_day_night_curve_work() {
        let dir = unique_tmp_dir("fx");
        let doc = ForgeFxLightingDoc {
            preset: Fx2dPresetKind::Rain,
            time_of_day: 0.0, // midnight
            ..Default::default()
        };
        save_fx_doc(&dir, &doc).expect("save fx");

        let reloaded = load_fx_doc_or_default(&dir);
        assert_eq!(reloaded.preset, Fx2dPresetKind::Rain);
        let mod_night = reloaded.ambient_modulate();
        assert!(mod_night.enabled);
        assert!(mod_night.ambient[0] < 0.35);

        let mut emitter = reloaded.build_emitter().expect("rain emitter");
        for _ in 0..10 {
            emitter.step(1.0 / 30.0);
        }
        assert!(emitter.active_count() > 0);
        assert_eq!(reloaded.to_agp_lights().len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn audio_event_map_and_mock_engine_playback_succeed() {
        let dir = unique_tmp_dir("audio");
        let doc = ForgeAudioEventMapDoc::default();
        save_audio_map(&dir, &doc).expect("save audio map + wavs");
        assert!(dir.join("assets/audio/jump.wav").is_file());

        let mut engine = AudioEngine::new_mock(22_050);
        let wav_bytes = fs::read(dir.join("assets/audio/jump.wav")).expect("read wav");
        engine
            .load_bytes("jump", wav_bytes)
            .expect("decode wav in mock engine");
        engine.play_sfx("jump", 0.85, 1.0).expect("play sfx");
        let _ = fs::remove_dir_all(&dir);
    }
}
