//! Standalone cold product executable (`forge-player.exe`).
//!
//! Reads `bundle-manifest.json` / `output-manifest.json` from the directory
//! containing the executable (or `--bundle-dir`), verifies digests and
//! `uses_av_fallback == false`, loads the native AC (`ac.mod/1`) or A2R
//! (`a2r.mod/1`) DLL(s) with zero `forge-*` or LLM dependencies, and runs:
//! - Default (no verify/smoke flags): native Windows `winit` + `wgpu` window
//! - `--verify` (and legacy `--smoke`): fast console verification exit + optional `--report`
//! - `--smoke-frames <N> --smoke-out <png>`: real offscreen GPU frame render & PNG capture

mod autoui_theme;
mod gameplay3d_cold;
mod glb_loader;
#[path = "../../play_camera.rs"]
mod play_camera;
mod runtime_ui;
#[path = "../../scene3d_runtime.rs"]
mod scene3d_runtime;

use ace_av::age_gfx::{AgeGfxCall, AgeGfxFault, AgeGfxHost, AgeGfxReturn};
use ace_av_core::contract::Value;
use ace_core::source::age_h0::LegacyWidgetAlias;
use ace_core::source::age_package::{
    checked_scene_instances, compile_age_package, AgePackageDescription, AgeRowLayer,
    AgeSceneValue, CheckedSceneInstance,
};
use ace_core::source::packages::{PackageModuleInput, PACKAGES_CAPABILITY};
use ace_native::acmod::AcmodEntryKind;
use ace_native::acmod_load::{parse_receipt, verify as verify_ac_receipt, LoadedModule, Receipt};
use agp::audio::AudioEngine;
use agp::gameplay2d::inventory::{ItemDef, ItemRegistry};
use agp::host::surface_runtime::SurfaceRuntime;
use agp::input2d::{InputMapDoc, InputState2D};
use agp::physics2d::world::{BodyId2d, BodyKind2d, BodySpec2d, ColliderShape2d, PhysicsWorld2d};
use agp::render2d::anim2d::{AnimClipDef, AnimSample, FacingDir, PaperDollRig, SpriteAnimGraph};
use agp::render2d::lighting2d::DayNightCurve2D;
use agp::render2d::particles2d::{ParticleEmitter2d, ParticleEmitterConfig, ParticlePreset};
use agp::render2d::skeleton2d::{BoneWorldPose, Skeleton2d, SkeletonMeshDeformer2d, SkinVertex2d};
use agp::render2d::sprite_fx::SpriteEffect;
use agp::render2d::tileset::TileSetV2;
use agp::render3d::{Camera3d, Projection};
use agp::renderer::device::GpuDevice;
use autographics_auto_driver::a2r_asset::{A2rAssetGuest, A2rAssetModule};
use autographics_auto_driver::ac_asset::{AcAssetGuest, AcAssetModule};
use autographics_auto_driver::authoring::document::Layer;
use autographics_auto_driver::authoring::gfx_host_arms::{HostRow, NeutralGfxHost};
use autographics_auto_driver::lighting_env_scene::{LightingEnvSession, PreparedLightingEnv};
use glam::{Mat4, Vec3};
use libloading::Library;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use thiserror::Error;

pub const SCENE3D_DEFAULT_PIXELS: [f32; 2] = [320.0, 240.0];
pub const SCENE3D_DEFAULT_EYE: [f32; 3] = [0.0, 3.2, 8.5];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputBackend {
    Av,
    Ac,
    A2r,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductShape {
    WidgetApp,
    Topdown2d,
    Scene3d,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct OutputManifest {
    format: String,
    project_id: String,
    revision_seq: u64,
    backend: OutputBackend,
    shape: ProductShape,
    abi: String,
    uses_av_fallback: bool,
    sdk_version: String,
    runtime_precondition: String,
    source_hashes: BTreeMap<String, String>,
    asset_licenses: BTreeMap<String, String>,
    entry_module: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct BundleWidgetNode {
    pub tag: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub onclick_msg: Option<String>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub bind_field: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub text_index: Option<usize>,
    #[serde(default)]
    pub src: Option<String>,
    #[serde(default)]
    pub cond: Option<String>,
    #[serde(default)]
    pub for_var: Option<String>,
    #[serde(default)]
    pub for_source: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub min_val: Option<f32>,
    #[serde(default)]
    pub max_val: Option<f32>,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub else_children: Vec<BundleWidgetNode>,
    #[serde(default)]
    pub children: Vec<BundleWidgetNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct BundleUiPresentation {
    pub theme_family: String,
    pub theme_mode: String,
    #[serde(default)]
    pub window_title: Option<String>,
    #[serde(default)]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub view_tree: Vec<BundleWidgetNode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BundleTileMap2d {
    pub tileset_path: String,
    pub map_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BundleSpriteAnim2d {
    pub anim_path: String,
    pub spritesheet_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BundleCharacter2d {
    pub char_path: String,
    pub registry_path: String,
    pub layers_atlas_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BundleRig2d {
    pub rig_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BundleFxConfig2d {
    #[serde(default)]
    pub fx_path: Option<String>,
    #[serde(default)]
    pub inputmap_path: Option<String>,
    #[serde(default)]
    pub audio_map_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct BundleGameplay2d {
    gameplay_path: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BundleCollider3d {
    name: String,
    min: [f32; 3],
    max: [f32; 3],
    is_solid: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BundleGameplay3d {
    gameplay_path: String,
    #[serde(default)]
    colliders: Vec<BundleCollider3d>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StandaloneBundleManifest {
    format: String,
    product_name: String,
    exe_file: String,
    backend: OutputBackend,
    shape: ProductShape,
    uses_av_fallback: bool,
    asset_licenses: BTreeMap<String, String>,
    output_manifest: OutputManifest,
    #[serde(default)]
    ui_presentation: Option<BundleUiPresentation>,
    #[serde(default)]
    tilemap_2d: Option<BundleTileMap2d>,
    #[serde(default)]
    sprite_anim_2d: Option<BundleSpriteAnim2d>,
    #[serde(default)]
    character_2d: Option<BundleCharacter2d>,
    #[serde(default)]
    rig_2d: Option<BundleRig2d>,
    #[serde(default)]
    fx_config: Option<BundleFxConfig2d>,
    #[serde(default)]
    gameplay_2d: Option<BundleGameplay2d>,
    #[serde(default)]
    gameplay_3d: Option<BundleGameplay3d>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PlayerTileCell {
    pub tile_id: u32,
    #[serde(default)]
    pub terrain: Option<u8>,
    #[serde(default)]
    pub mask: u8,
    #[serde(default)]
    pub solid_override: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PlayerTileLayer {
    pub name: String,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub cells: BTreeMap<String, PlayerTileCell>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PlayerTileMapDoc {
    pub schema: String,
    pub tileset_path: String,
    pub tile_size: f32,
    #[serde(default)]
    pub layers: Vec<PlayerTileLayer>,
}

pub(crate) fn parse_player_cell_key(key: &str) -> Option<(i32, i32)> {
    let (x, y) = key.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

pub(crate) fn is_player_cell_solid(tileset: Option<&TileSetV2>, cell: &PlayerTileCell) -> bool {
    cell.solid_override.unwrap_or_else(|| {
        tileset
            .and_then(|ts| ts.tile(cell.tile_id))
            .map(|t| t.solid)
            .unwrap_or(false)
    })
}

fn load_bundle_tilemap_and_tileset(
    bundle_dir: &Path,
) -> (Option<PlayerTileMapDoc>, Option<TileSetV2>) {
    let manifest_meta = fs::read_to_string(bundle_dir.join("bundle-manifest.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<StandaloneBundleManifest>(&s).ok())
        .and_then(|bm| bm.tilemap_2d);
    let (map_rel, ts_rel) = match manifest_meta {
        Some(tm) => (tm.map_path, Some(tm.tileset_path)),
        None => (
            "assets/maps/default.tilemap.json".to_string(),
            Some("assets/tilesets/default.tileset.json".to_string()),
        ),
    };
    let map_path = bundle_dir.join(&map_rel);
    let Ok(map_raw) = fs::read_to_string(&map_path) else {
        return (None, None);
    };
    let Ok(tilemap) = serde_json::from_str::<PlayerTileMapDoc>(&map_raw) else {
        return (None, None);
    };
    let effective_ts_rel = if !tilemap.tileset_path.trim().is_empty() {
        tilemap.tileset_path.clone()
    } else {
        ts_rel.unwrap_or_else(|| "assets/tilesets/default.tileset.json".to_string())
    };
    let tileset = fs::read(bundle_dir.join(effective_ts_rel))
        .ok()
        .and_then(|bytes| TileSetV2::from_json_bytes(&bytes).ok());
    (Some(tilemap), tileset)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ColdCollectibleKind {
    Coin,
    Chest,
    Key,
    Potion,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct ColdCollectibleDef {
    pub id: String,
    pub kind: ColdCollectibleKind,
    pub pos: [f32; 2],
    #[serde(default = "default_cold_collectible_radius")]
    pub radius: f32,
    #[serde(default = "default_cold_collectible_points")]
    pub points: i32,
}

fn default_cold_collectible_radius() -> f32 {
    12.0
}

fn default_cold_collectible_points() -> i32 {
    100
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct ColdHazardPatrolDef {
    pub id: String,
    pub start_pos: [f32; 2],
    pub end_pos: [f32; 2],
    #[serde(default = "default_cold_hazard_speed")]
    pub speed: f32,
    #[serde(default = "default_cold_hazard_radius")]
    pub radius: f32,
    #[serde(default = "default_cold_hazard_damage")]
    pub damage: i32,
}

fn default_cold_hazard_speed() -> f32 {
    48.0
}

fn default_cold_hazard_radius() -> f32 {
    12.0
}

fn default_cold_hazard_damage() -> i32 {
    1
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct ColdGoalPortalDef {
    pub id: String,
    pub pos: [f32; 2],
    #[serde(default = "default_cold_portal_radius")]
    pub radius: f32,
    #[serde(default = "default_true")]
    pub requires_all_collectibles: bool,
}

fn default_cold_portal_radius() -> f32 {
    18.0
}

fn default_cold_max_hp() -> i32 {
    3
}

fn default_cold_cam_smooth() -> f32 {
    8.0
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct ColdGameplay2dDoc {
    pub title: String,
    pub objective: String,
    #[serde(default = "default_cold_max_hp")]
    pub max_hp: i32,
    #[serde(default = "default_true")]
    pub camera_follow: bool,
    #[serde(default = "default_cold_cam_smooth")]
    pub camera_smooth: f32,
    #[serde(default)]
    pub collectibles: Vec<ColdCollectibleDef>,
    #[serde(default)]
    pub hazards: Vec<ColdHazardPatrolDef>,
    pub portal: ColdGoalPortalDef,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColdGameplay2dOutcome {
    Playing,
    Victory,
    GameOver,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColdGameplayBurstDot {
    pub pos: [f32; 2],
    pub vel: [f32; 2],
    pub age: f32,
    pub max_age: f32,
    pub rgba: [f32; 4],
    pub radius: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColdGameplayCollectibleDraw {
    pub kind: ColdCollectibleKind,
    pub pos: [f32; 2],
    pub radius: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColdGameplayHazardDraw {
    pub pos: [f32; 2],
    pub radius: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColdGameplay2dDrawState {
    pub hp: i32,
    pub max_hp: i32,
    pub score: i32,
    pub collected_count: usize,
    pub total_collectibles: usize,
    pub portal_pos: [f32; 2],
    pub portal_radius: f32,
    pub portal_unlocked: bool,
    pub invuln_active: bool,
    pub outcome: ColdGameplay2dOutcome,
    pub collectibles: Vec<ColdGameplayCollectibleDraw>,
    pub hazards: Vec<ColdGameplayHazardDraw>,
    pub bursts: Vec<ColdGameplayBurstDot>,
}

pub(crate) struct ColdGameplay2dRuntime {
    pub doc: ColdGameplay2dDoc,
    pub hp: i32,
    pub max_hp: i32,
    pub score: i32,
    pub collected_ids: std::collections::BTreeSet<String>,
    pub invuln_secs: f32,
    pub hazard_positions: Vec<[f32; 2]>,
    pub hazard_t: Vec<f32>,
    pub hazard_dirs: Vec<f32>,
    pub outcome: ColdGameplay2dOutcome,
    pub bursts: Vec<ColdGameplayBurstDot>,
}

fn cold_dist2d(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    (dx * dx + dy * dy).sqrt()
}

impl ColdGameplay2dRuntime {
    fn from_doc(doc: ColdGameplay2dDoc) -> Self {
        let max_hp = doc.max_hp.max(1);
        let hazard_positions = doc.hazards.iter().map(|h| h.start_pos).collect();
        let hazard_t = vec![0.0; doc.hazards.len()];
        let hazard_dirs = vec![1.0; doc.hazards.len()];
        Self {
            doc,
            hp: max_hp,
            max_hp,
            score: 0,
            collected_ids: std::collections::BTreeSet::new(),
            invuln_secs: 0.0,
            hazard_positions,
            hazard_t,
            hazard_dirs,
            outcome: ColdGameplay2dOutcome::Playing,
            bursts: Vec::new(),
        }
    }

    fn reset(&mut self) {
        self.hp = self.max_hp.max(1);
        self.score = 0;
        self.collected_ids.clear();
        self.invuln_secs = 0.0;
        self.hazard_positions = self.doc.hazards.iter().map(|h| h.start_pos).collect();
        self.hazard_t = vec![0.0; self.doc.hazards.len()];
        self.hazard_dirs = vec![1.0; self.doc.hazards.len()];
        self.outcome = ColdGameplay2dOutcome::Playing;
        self.bursts.clear();
    }

    fn portal_unlocked(&self) -> bool {
        !self.doc.portal.requires_all_collectibles
            || self.collected_ids.len() >= self.doc.collectibles.len()
    }

    fn spawn_burst(&mut self, center: [f32; 2], rgba: [f32; 4], count: usize) {
        let total = count.max(4);
        for i in 0..total {
            let ang = (i as f32 / total as f32) * std::f32::consts::TAU;
            let spd = 55.0 + (i % 3) as f32 * 22.0;
            self.bursts.push(ColdGameplayBurstDot {
                pos: center,
                vel: [ang.cos() * spd, ang.sin() * spd],
                age: 0.0,
                max_age: 0.45,
                rgba,
                radius: 3.4,
            });
        }
    }

    fn step(&mut self, dt: f32, player_pos: [f32; 2]) {
        let clamped_dt = if dt.is_finite() && dt > 0.0 {
            dt.min(0.1)
        } else {
            0.0
        };
        self.invuln_secs = (self.invuln_secs - clamped_dt).max(0.0);
        for b in &mut self.bursts {
            b.age += clamped_dt;
            b.pos[0] += b.vel[0] * clamped_dt;
            b.pos[1] += b.vel[1] * clamped_dt;
            b.vel[0] *= 0.94;
            b.vel[1] *= 0.94;
        }
        self.bursts.retain(|b| b.age < b.max_age);
        if self.outcome != ColdGameplay2dOutcome::Playing {
            return;
        }
        for (idx, h) in self.doc.hazards.iter().enumerate() {
            let dx = h.end_pos[0] - h.start_pos[0];
            let dy = h.end_pos[1] - h.start_pos[1];
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > 1e-3 && h.speed > 0.0 {
                let dt_norm = (h.speed * clamped_dt) / dist;
                let mut t = self.hazard_t[idx] + self.hazard_dirs[idx] * dt_norm;
                if t >= 1.0 {
                    t = 1.0 - (t - 1.0).min(1.0);
                    self.hazard_dirs[idx] = -1.0;
                } else if t <= 0.0 {
                    t = (-t).min(1.0);
                    self.hazard_dirs[idx] = 1.0;
                }
                self.hazard_t[idx] = t.clamp(0.0, 1.0);
                self.hazard_positions[idx] = [h.start_pos[0] + dx * t, h.start_pos[1] + dy * t];
            }
        }
        let mut bursts_to_spawn = Vec::new();
        for c in &self.doc.collectibles {
            if self.collected_ids.contains(&c.id) {
                continue;
            }
            if cold_dist2d(player_pos, c.pos) <= c.radius.max(6.0) + 16.0 {
                self.collected_ids.insert(c.id.clone());
                if c.kind == ColdCollectibleKind::Potion {
                    self.hp = (self.hp + 1).min(self.max_hp);
                }
                self.score += c.points;
                let col = match c.kind {
                    ColdCollectibleKind::Coin | ColdCollectibleKind::Chest => {
                        [1.0, 0.84, 0.22, 0.95]
                    }
                    ColdCollectibleKind::Key => [0.34, 0.92, 1.0, 0.95],
                    ColdCollectibleKind::Potion => [0.32, 0.96, 0.56, 0.95],
                };
                bursts_to_spawn.push((c.pos, col));
            }
        }
        for (pos, col) in bursts_to_spawn {
            self.spawn_burst(pos, col, 10);
        }
        if self.invuln_secs <= 0.0 {
            let mut hit_dmg: Option<i32> = None;
            for (idx, h) in self.doc.hazards.iter().enumerate() {
                if cold_dist2d(player_pos, self.hazard_positions[idx]) <= h.radius.max(6.0) + 14.0 {
                    hit_dmg = Some(h.damage.max(1));
                    break;
                }
            }
            if let Some(dmg) = hit_dmg {
                self.hp = (self.hp - dmg).max(0);
                self.invuln_secs = 0.95;
                self.spawn_burst(player_pos, [1.0, 0.28, 0.30, 0.95], 12);
                if self.hp <= 0 {
                    self.outcome = ColdGameplay2dOutcome::GameOver;
                    return;
                }
            }
        }
        if self.portal_unlocked()
            && cold_dist2d(player_pos, self.doc.portal.pos)
                <= self.doc.portal.radius.max(10.0) + 14.0
        {
            self.outcome = ColdGameplay2dOutcome::Victory;
            self.score += 500;
            self.spawn_burst(self.doc.portal.pos, [0.30, 0.98, 0.65, 0.98], 16);
        }
    }

    fn hud_summary(&self) -> String {
        let total = self.doc.collectibles.len();
        let got = self.collected_ids.len();
        let status = match self.outcome {
            ColdGameplay2dOutcome::Playing => {
                if self.portal_unlocked() {
                    "Portal OPEN! Reach EXIT"
                } else {
                    self.doc.objective.as_str()
                }
            }
            ColdGameplay2dOutcome::Victory => "VICTORY! Press R to Restart",
            ColdGameplay2dOutcome::GameOver => "GAME OVER! Press R to Restart",
        };
        format!(
            "{} | HP {}/{} | Relics {}/{} | Score {} | {}",
            self.doc.title, self.hp, self.max_hp, got, total, self.score, status
        )
    }

    fn draw_snapshot(&self) -> ColdGameplay2dDrawState {
        let collectibles = self
            .doc
            .collectibles
            .iter()
            .filter(|c| !self.collected_ids.contains(&c.id))
            .map(|c| ColdGameplayCollectibleDraw {
                kind: c.kind,
                pos: c.pos,
                radius: c.radius,
            })
            .collect();
        let hazards = self
            .doc
            .hazards
            .iter()
            .enumerate()
            .map(|(i, h)| ColdGameplayHazardDraw {
                pos: self.hazard_positions[i],
                radius: h.radius,
            })
            .collect();
        ColdGameplay2dDrawState {
            hp: self.hp,
            max_hp: self.max_hp,
            score: self.score,
            collected_count: self.collected_ids.len(),
            total_collectibles: self.doc.collectibles.len(),
            portal_pos: self.doc.portal.pos,
            portal_radius: self.doc.portal.radius,
            portal_unlocked: self.portal_unlocked(),
            invuln_active: self.invuln_secs > 0.0,
            outcome: self.outcome,
            collectibles,
            hazards,
            bursts: self.bursts.clone(),
        }
    }
}

fn load_cold_gameplay2d(bundle_dir: &Path) -> Option<ColdGameplay2dRuntime> {
    let rel = fs::read_to_string(bundle_dir.join("bundle-manifest.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<StandaloneBundleManifest>(&s).ok())
        .and_then(|bm| bm.gameplay_2d)
        .map(|g| g.gameplay_path)
        .unwrap_or_else(|| "assets/gameplay/default.gameplay2d.json".to_string());
    let raw = fs::read_to_string(bundle_dir.join(rel)).ok()?;
    let doc = serde_json::from_str::<ColdGameplay2dDoc>(&raw).ok()?;
    Some(ColdGameplay2dRuntime::from_doc(doc))
}

type LoadedGameplay3d = (
    gameplay3d_cold::ColdGameplay3dRuntime,
    Vec<gameplay3d_cold::ColdColliderBox3d>,
);

fn load_cold_gameplay3d(bundle_dir: &Path) -> Result<Option<LoadedGameplay3d>, PlayerError> {
    // Standalone packages can declare gameplay. Bare scene outputs and
    // presentation-only packages intentionally have no gameplay document.
    let path = bundle_dir.join("bundle-manifest.json");
    if !path.try_exists()? {
        return Ok(None);
    }
    #[derive(Deserialize)]
    struct GameplaySection {
        gameplay_3d: Option<BundleGameplay3d>,
    }
    let manifest: GameplaySection = serde_json::from_slice(&fs::read(path)?)?;
    let Some(gp3d) = manifest.gameplay_3d else {
        return Ok(None);
    };
    let rel = Path::new(&gp3d.gameplay_path);
    if !rel
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(PlayerError::Runtime(format!(
            "Invalid 3D gameplay path {}",
            rel.display()
        )));
    }
    let fail = |why: String| {
        PlayerError::Runtime(format!("Cannot load 3D gameplay {}: {why}", rel.display()))
    };
    let raw = fs::read(bundle_dir.join(rel)).map_err(|err| fail(err.to_string()))?;
    let doc: gameplay3d_cold::ColdGameplay3dDoc =
        serde_json::from_slice(&raw).map_err(|err| fail(err.to_string()))?;
    if doc.schema != gameplay3d_cold::COLD_GAMEPLAY3D_SCHEMA {
        return Err(fail(format!("unsupported schema {}", doc.schema)));
    }
    let colliders = gp3d
        .colliders
        .into_iter()
        .map(|c| gameplay3d_cold::ColdColliderBox3d {
            name: c.name,
            min: c.min,
            max: c.max,
            is_solid: c.is_solid,
        })
        .collect();
    Ok(Some((
        gameplay3d_cold::ColdGameplay3dRuntime::from_doc(doc),
        colliders,
    )))
}

#[test]
fn plan046_missing_declared_gameplay_does_not_become_a_static_scene() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("forge-gameplay-{}-{stamp}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let manifest = root.join("bundle-manifest.json");
    let data = root.join("scene.json");
    assert!(load_cold_gameplay3d(&root).unwrap().is_none());
    fs::write(&manifest, b"{}").unwrap();
    assert!(load_cold_gameplay3d(&root).unwrap().is_none());
    fs::write(
        &manifest,
        br#"{"gameplay_3d":{"gameplay_path":"scene.json"}}"#,
    )
    .unwrap();
    assert!(load_cold_gameplay3d(&root).is_err());
    fs::write(&data, b"broken").unwrap();
    assert!(load_cold_gameplay3d(&root).is_err());
    fs::remove_file(data).unwrap();
    fs::remove_file(manifest).unwrap();
    fs::remove_dir(root).unwrap();
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct AcWidgetBundleIndex {
    dll_file: String,
    receipt_file: String,
    text_thunks: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct A2rEntryMeta {
    kind: String,
    msg: Option<String>,
    symbol: String,
    thunk: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct A2rCellMeta {
    symbol: String,
    str_cell: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct A2rWidgetBundleIndex {
    dll_file: String,
    dll_sha256: String,
    entries: Vec<A2rEntryMeta>,
    cells: Vec<A2rCellMeta>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerSmokeReport {
    pub format: String,
    pub product_name: String,
    pub backend: OutputBackend,
    pub shape: ProductShape,
    pub uses_av_fallback: bool,
    pub asset_licenses: BTreeMap<String, String>,
    pub texts: Vec<String>,
    pub events_dispatched: Vec<String>,
    pub tick_world: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gameplay_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_summary: Option<String>,
    pub passed: bool,
}

#[derive(Debug, Error)]
pub enum PlayerError {
    #[error("argument error: {0}")]
    Arg(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("runtime error: {0}")]
    Runtime(String),
}

struct CliArgs {
    verify: bool,
    debug_overlay: bool,
    smoke_frames: Option<u32>,
    smoke_out: Option<PathBuf>,
    report: Option<PathBuf>,
    bundle_dir: Option<PathBuf>,
    data_file: Option<PathBuf>,
    send_messages: Vec<String>,
    app_actions: Vec<String>,
    input_script: Vec<(u32, u32, String)>,
    tick_secs: f32,
    width: u32,
    height: u32,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn parse_args() -> Result<CliArgs, PlayerError> {
    let mut args = std::env::args().skip(1);
    let mut verify = false;
    let mut debug_overlay = false;
    let mut smoke_frames: Option<u32> = None;
    let mut smoke_out: Option<PathBuf> = None;
    let mut report: Option<PathBuf> = None;
    let mut bundle_dir: Option<PathBuf> = None;
    let mut data_file: Option<PathBuf> = None;
    let mut send_messages: Vec<String> = Vec::new();
    let mut app_actions: Vec<String> = Vec::new();
    let mut input_script: Vec<(u32, u32, String)> = Vec::new();
    let mut tick_secs: f32 = 0.0;
    let mut width: u32 = 960;
    let mut height: u32 = 640;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--verify" | "--smoke" => verify = true,
            "--debug-overlay" => debug_overlay = true,
            "--data-file" => {
                let p = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--data-file`".into()))?;
                data_file = Some(PathBuf::from(p));
            }
            "--app-action" => {
                let act = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--app-action`".into()))?;
                app_actions.push(act);
            }
            "--tick-secs" => {
                let raw = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--tick-secs`".into()))?;
                tick_secs = raw
                    .parse::<f32>()
                    .map_err(|_| {
                        PlayerError::Arg(format!("invalid float for `--tick-secs`: `{raw}`"))
                    })?
                    .max(0.0);
            }
            "--input-script" => {
                let raw = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--input-script`".into()))?;
                for seg in raw.split(',') {
                    let trimmed = seg.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let (range_part, key_part) = trimmed.split_once(':').ok_or_else(|| {
                        PlayerError::Arg(format!("invalid `--input-script` token `{trimmed}`"))
                    })?;
                    let (start_s, end_s) = range_part.split_once('-').ok_or_else(|| {
                        PlayerError::Arg(format!(
                            "invalid `--input-script` frame range `{range_part}`"
                        ))
                    })?;
                    let s_f = start_s.trim().parse::<u32>().map_err(|_| {
                        PlayerError::Arg(format!("invalid start frame `{start_s}`"))
                    })?;
                    let e_f = end_s
                        .trim()
                        .parse::<u32>()
                        .map_err(|_| PlayerError::Arg(format!("invalid end frame `{end_s}`")))?;
                    input_script.push((s_f, e_f, key_part.trim().to_ascii_lowercase()));
                }
            }
            "--smoke-frames" => {
                let raw = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--smoke-frames`".into()))?;
                let val = raw.parse::<u32>().map_err(|_| {
                    PlayerError::Arg(format!("invalid integer for `--smoke-frames`: `{raw}`"))
                })?;
                smoke_frames = Some(val.max(1));
            }
            "--smoke-out" => {
                let p = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--smoke-out`".into()))?;
                smoke_out = Some(PathBuf::from(p));
            }
            "--report" => {
                let p = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--report`".into()))?;
                report = Some(PathBuf::from(p));
            }
            "--bundle-dir" => {
                let p = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--bundle-dir`".into()))?;
                bundle_dir = Some(PathBuf::from(p));
            }
            "--send" => {
                let msg = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--send`".into()))?;
                send_messages.push(msg);
            }
            "--width" => {
                let raw = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--width`".into()))?;
                width = raw.parse::<u32>().map_err(|_| {
                    PlayerError::Arg(format!("invalid integer for `--width`: `{raw}`"))
                })?;
            }
            "--height" => {
                let raw = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--height`".into()))?;
                height = raw.parse::<u32>().map_err(|_| {
                    PlayerError::Arg(format!("invalid integer for `--height`: `{raw}`"))
                })?;
            }
            other => return Err(PlayerError::Arg(format!("unknown flag `{other}`"))),
        }
    }

    if smoke_frames.is_some() && smoke_out.is_none() {
        return Err(PlayerError::Arg(
            "`--smoke-frames` requires `--smoke-out <png>`".into(),
        ));
    }

    Ok(CliArgs {
        verify,
        debug_overlay,
        smoke_frames,
        smoke_out,
        report,
        bundle_dir,
        data_file,
        send_messages,
        app_actions,
        input_script,
        tick_secs,
        width: width.max(320),
        height: height.max(240),
    })
}

fn resolve_bundle_dir(explicit: Option<PathBuf>) -> Result<PathBuf, PlayerError> {
    if let Some(dir) = explicit {
        return Ok(dir);
    }
    let exe = std::env::current_exe()?;
    let parent = exe
        .parent()
        .ok_or_else(|| PlayerError::Runtime("executable has no parent directory".into()))?;
    Ok(parent.to_path_buf())
}

fn load_bundle_metadata(
    bundle_dir: &Path,
) -> Result<(String, OutputManifest, Option<BundleUiPresentation>), PlayerError> {
    let bundle_path = bundle_dir.join("bundle-manifest.json");
    let (product_name, manifest, ui_presentation): (
        String,
        OutputManifest,
        Option<BundleUiPresentation>,
    ) = if bundle_path.is_file() {
        let bm: StandaloneBundleManifest =
            serde_json::from_str(&fs::read_to_string(&bundle_path)?)?;
        if bm.format != "forge.standalone-bundle/1" {
            return Err(PlayerError::Runtime(format!(
                "unsupported bundle format `{}`",
                bm.format
            )));
        }
        if bm.uses_av_fallback || bm.output_manifest.uses_av_fallback {
            return Err(PlayerError::Runtime(
                "refusing AV fallback inside standalone product bundle".into(),
            ));
        }
        (bm.product_name, bm.output_manifest, bm.ui_presentation)
    } else {
        let om: OutputManifest = serde_json::from_str(&fs::read_to_string(
            bundle_dir.join("output-manifest.json"),
        )?)?;
        if om.uses_av_fallback {
            return Err(PlayerError::Runtime(
                "refusing AV fallback inside standalone product bundle".into(),
            ));
        }
        (om.project_id.clone(), om, None)
    };

    if manifest.backend == OutputBackend::Av {
        return Err(PlayerError::Runtime(
            "standalone player only supports compiled AC or A2R artifacts".into(),
        ));
    }

    Ok((product_name, manifest, ui_presentation))
}

pub(crate) enum WidgetBackend {
    Ac {
        receipt: Box<Receipt>,
        index: AcWidgetBundleIndex,
        module: LoadedModule,
        root: Mutex<Vec<u64>>,
        state_release_entry: String,
    },
    A2r {
        index: A2rWidgetBundleIndex,
        library: Library,
    },
}

impl Drop for WidgetBackend {
    fn drop(&mut self) {
        if let Self::Ac {
            module,
            root,
            state_release_entry,
            ..
        } = self
        {
            if let Ok(sym) = module.symbol(state_release_entry) {
                if let Ok(guard) = root.get_mut() {
                    let release_fn: unsafe extern "C" fn(i64) -> i32 =
                        unsafe { std::mem::transmute(sym.address()) };
                    let _ = unsafe { release_fn(guard.as_mut_ptr() as i64) };
                }
            }
        }
    }
}

impl WidgetBackend {
    fn open_ac(bundle_dir: &Path) -> Result<Self, PlayerError> {
        let index: AcWidgetBundleIndex = serde_json::from_str(&fs::read_to_string(
            bundle_dir.join("ac-widget-index.json"),
        )?)?;
        let receipt_str = fs::read_to_string(bundle_dir.join(&index.receipt_file))?;
        let receipt =
            parse_receipt(&receipt_str).map_err(|e| PlayerError::Runtime(e.to_string()))?;
        let state = receipt
            .state
            .as_ref()
            .filter(|_| receipt.state_mode == ace_native::acmod_load::STATE_MODE_ROOT)
            .ok_or_else(|| PlayerError::Runtime("AC widget receipt missing state-root".into()))?
            .clone();
        let dll_path = bundle_dir.join(&index.dll_file);
        let dll_bytes = fs::read(&dll_path)?;
        verify_ac_receipt(&receipt, &dll_bytes).map_err(|e| PlayerError::Runtime(e.to_string()))?;
        let module = LoadedModule::load(&dll_path, &receipt)
            .map_err(|e| PlayerError::Runtime(e.to_string()))?;
        let mut root = vec![0u64; (state.size as usize).div_ceil(8)];
        let root_ptr = root.as_mut_ptr() as i64;

        let init_entry = receipt
            .entries
            .iter()
            .find(|e| e.kind == AcmodEntryKind::Init)
            .ok_or_else(|| PlayerError::Runtime("AC widget missing init entry".into()))?;
        let init_sym = module
            .symbol(&init_entry.symbol)
            .map_err(|e| PlayerError::Runtime(e.to_string()))?;
        let init_fn: unsafe extern "C" fn(i64) -> i32 =
            unsafe { std::mem::transmute(init_sym.address()) };
        let rc = unsafe { init_fn(root_ptr) };
        if rc != 0 {
            return Err(PlayerError::Runtime(format!("AC init returned {rc}")));
        }

        Ok(Self::Ac {
            receipt: Box::new(receipt),
            index,
            module,
            root: Mutex::new(root),
            state_release_entry: state.release_entry,
        })
    }

    fn open_a2r(bundle_dir: &Path) -> Result<Self, PlayerError> {
        let index: A2rWidgetBundleIndex = serde_json::from_str(&fs::read_to_string(
            bundle_dir.join("a2r-widget-index.json"),
        )?)?;
        let dll_path = bundle_dir.join(&index.dll_file);
        let actual_sha = sha256_hex(&fs::read(&dll_path)?);
        if actual_sha != index.dll_sha256 {
            return Err(PlayerError::Runtime(format!(
                "A2R DLL digest mismatch: expected {}, got {actual_sha}",
                index.dll_sha256
            )));
        }

        let library = unsafe { Library::new(&dll_path) }
            .map_err(|e| PlayerError::Runtime(format!("load `{}`: {e}", dll_path.display())))?;
        let init_sym = index
            .entries
            .iter()
            .find(|e| e.kind == "init")
            .map(|e| e.symbol.as_str())
            .unwrap_or("a2r.init.v1");
        let rc = unsafe {
            let f = library
                .get::<unsafe extern "C" fn() -> i32>(init_sym.as_bytes())
                .map_err(|e| PlayerError::Runtime(format!("init `{init_sym}`: {e}")))?;
            f()
        };
        if rc != 0 {
            return Err(PlayerError::Runtime(format!("A2R init returned {rc}")));
        }
        if let Some(cell) = index.cells.iter().find(|c| !c.str_cell) {
            let _ = unsafe {
                library
                    .get::<unsafe extern "C" fn() -> i64>(cell.symbol.as_bytes())
                    .map(|f| f())
            };
        }

        Ok(Self::A2r { index, library })
    }

    pub fn handlers(&self) -> Vec<String> {
        match self {
            Self::Ac { receipt, .. } => receipt
                .entries
                .iter()
                .filter(|e| e.kind == AcmodEntryKind::Handler)
                .filter_map(|e| e.message.clone())
                .collect(),
            Self::A2r { index, .. } => index
                .entries
                .iter()
                .filter(|e| e.kind == "handler")
                .map(|e| e.msg.clone().unwrap_or_else(|| e.symbol.clone()))
                .collect(),
        }
    }

    pub fn dispatch(&self, msg: &str) -> Result<(), PlayerError> {
        match self {
            Self::Ac {
                receipt,
                module,
                root,
                ..
            } => {
                let handler = receipt
                    .entries
                    .iter()
                    .find(|e| {
                        e.kind == AcmodEntryKind::Handler && e.message.as_deref() == Some(msg)
                    })
                    .ok_or_else(|| PlayerError::Runtime(format!("missing AC handler `{msg}`")))?;
                let sym = module
                    .symbol(&handler.symbol)
                    .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                let func: unsafe extern "C" fn(i64) -> i32 =
                    unsafe { std::mem::transmute(sym.address()) };
                let mut guard = root.lock().unwrap();
                let hrc = unsafe { func(guard.as_mut_ptr() as i64) };
                if hrc != 0 {
                    return Err(PlayerError::Runtime(format!(
                        "AC handler `{msg}` returned {hrc}"
                    )));
                }
                Ok(())
            }
            Self::A2r { index, library } => {
                let handler = index
                    .entries
                    .iter()
                    .find(|e| {
                        e.kind == "handler" && (e.msg.as_deref() == Some(msg) || e.symbol == msg)
                    })
                    .ok_or_else(|| PlayerError::Runtime(format!("missing A2R handler `{msg}`")))?;
                let hrc = unsafe {
                    let f = library
                        .get::<unsafe extern "C" fn() -> i32>(handler.symbol.as_bytes())
                        .map_err(|e| {
                            PlayerError::Runtime(format!("handler `{}`: {e}", handler.symbol))
                        })?;
                    f()
                };
                if hrc != 0 {
                    return Err(PlayerError::Runtime(format!(
                        "A2R handler `{}` returned {hrc}",
                        handler.symbol
                    )));
                }
                Ok(())
            }
        }
    }

    pub fn read_texts(&self) -> Result<Vec<String>, PlayerError> {
        match self {
            Self::Ac {
                index,
                module,
                root,
                ..
            } => {
                let mut guard = root.lock().unwrap();
                let root_ptr = guard.as_mut_ptr() as i64;
                let mut texts = Vec::with_capacity(index.text_thunks.len());
                for thunk_sym in &index.text_thunks {
                    let sym = module
                        .symbol(thunk_sym)
                        .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                    let func: unsafe extern "C" fn(i64, *mut u8, i32) -> i32 =
                        unsafe { std::mem::transmute(sym.address()) };
                    let mut buf = vec![0u8; 512];
                    let mut len = unsafe { func(root_ptr, buf.as_mut_ptr(), buf.len() as i32) };
                    if len < 0 && len > i32::MIN / 2 {
                        buf.resize((-len) as usize + 16, 0);
                        len = unsafe { func(root_ptr, buf.as_mut_ptr(), buf.len() as i32) };
                    }
                    if len < 0 {
                        return Err(PlayerError::Runtime(format!(
                            "AC text thunk `{thunk_sym}` failed ({len})"
                        )));
                    }
                    buf.truncate(len as usize);
                    texts.push(String::from_utf8_lossy(&buf).into_owned());
                }
                Ok(texts)
            }
            Self::A2r { index, library } => {
                let mut texts = Vec::new();
                for entry in index.entries.iter().filter(|e| e.kind == "text") {
                    let sym = entry.thunk.as_deref().unwrap_or(&entry.symbol);
                    let mut buf = vec![0u8; 512];
                    let mut len = unsafe {
                        let f = library
                            .get::<unsafe extern "C" fn(*mut u8, i32) -> i32>(sym.as_bytes())
                            .map_err(|e| PlayerError::Runtime(format!("text `{sym}`: {e}")))?;
                        f(buf.as_mut_ptr(), buf.len() as i32)
                    };
                    if len < 0 && len > i32::MIN / 2 {
                        buf.resize((-len) as usize + 16, 0);
                        len = unsafe {
                            let f = library
                                .get::<unsafe extern "C" fn(*mut u8, i32) -> i32>(sym.as_bytes())
                                .map_err(|e| PlayerError::Runtime(format!("text `{sym}`: {e}")))?;
                            f(buf.as_mut_ptr(), buf.len() as i32)
                        };
                    }
                    if len < 0 {
                        return Err(PlayerError::Runtime(format!(
                            "A2R text `{sym}` returned {len}"
                        )));
                    }
                    buf.truncate(len as usize);
                    texts.push(String::from_utf8_lossy(&buf).into_owned());
                }
                Ok(texts)
            }
        }
    }
}

fn topdown_source_pairs(
    bundle_dir: &Path,
    manifest: &OutputManifest,
) -> Result<Vec<(String, String)>, PlayerError> {
    let mut pairs = Vec::new();
    for rel in manifest.source_hashes.keys() {
        if !rel.ends_with(".at") || rel == "pac.at" || rel.ends_with("/pac.at") {
            continue;
        }
        let src = fs::read_to_string(bundle_dir.join(rel))?;
        let mod_name = Path::new(rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("main")
            .to_string();
        pairs.push((mod_name, src));
    }
    pairs.sort_by_key(|(id, _)| match id.as_str() {
        "resources" => (0, String::new()),
        "target" => (1, String::new()),
        "main" => (2, String::new()),
        other => (3, other.to_string()),
    });
    Ok(pairs)
}

struct DiscoveredTopdown {
    scene_module: String,
    scene_mod_id: String,
    scene_node: String,
    target_mod_id: Option<String>,
}

fn topdown_entry_mod_id(pairs: &[(String, String)]) -> String {
    if pairs.iter().any(|(id, _)| id == "main") {
        "main".to_string()
    } else if pairs.iter().any(|(id, _)| id == "app") {
        "app".to_string()
    } else {
        pairs
            .last()
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| "main".to_string())
    }
}

fn compile_topdown_desc(
    pairs: &[(String, String)],
) -> Result<(AgePackageDescription, DiscoveredTopdown), PlayerError> {
    let entry_mod_id = topdown_entry_mod_id(pairs);
    let inputs: Vec<PackageModuleInput> = pairs
        .iter()
        .map(|(id, src)| PackageModuleInput {
            package: "app".into(),
            version: "1.0.0".into(),
            id: id.clone(),
            source: src.clone(),
            provider: None,
        })
        .collect();
    let caps = [PACKAGES_CAPABILITY.to_string()];
    let entry_path = format!("app::{entry_mod_id}");
    let compiled = compile_age_package(&inputs, &entry_path, LegacyWidgetAlias::Accept, &caps)
        .map_err(|d| {
            PlayerError::Runtime(
                d.into_iter()
                    .map(|x| x.message)
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        })?;
    let desc = compiled.description;
    let scene_idx = desc
        .components
        .iter()
        .position(|c| c.name == "Scout" && !c.scene.is_empty())
        .or_else(|| {
            desc.components
                .iter()
                .position(|c| c.module == entry_path && !c.scene.is_empty())
        })
        .or_else(|| desc.components.iter().position(|c| !c.scene.is_empty()))
        .or((!desc.components.is_empty()).then_some(0))
        .ok_or_else(|| PlayerError::Runtime("no 2D scene component found in bundle".into()))?;
    let scene_comp = &desc.components[scene_idx];
    let scene_node = scene_comp.name.clone();
    let scene_module = scene_comp.module.clone();
    let scene_mod_id = scene_module
        .split("::")
        .last()
        .unwrap_or(&entry_mod_id)
        .to_string();

    let referenced_target = checked_scene_instances(&desc, &scene_module, &scene_node)
        .ok()
        .and_then(|insts| insts.into_iter().next().map(|i| i.target_node));
    let target_idx = desc
        .components
        .iter()
        .enumerate()
        .position(|(i, c)| i != scene_idx && c.name == "Lantern")
        .or_else(|| {
            referenced_target.as_deref().and_then(|tname| {
                desc.components
                    .iter()
                    .enumerate()
                    .position(|(i, c)| i != scene_idx && c.name == tname)
            })
        })
        .or_else(|| {
            desc.components
                .iter()
                .enumerate()
                .position(|(i, c)| i != scene_idx && c.module != scene_module)
        });
    let target_mod_id = target_idx.map(|idx| {
        desc.components[idx]
            .module
            .split("::")
            .last()
            .unwrap_or("target")
            .to_string()
    });

    Ok((
        desc,
        DiscoveredTopdown {
            scene_module,
            scene_mod_id,
            scene_node,
            target_mod_id,
        },
    ))
}

fn extract_host_rows(
    desc: &AgePackageDescription,
    node: &str,
) -> Result<Vec<HostRow>, PlayerError> {
    let comp = desc
        .components
        .iter()
        .find(|c| c.name == node)
        .ok_or_else(|| PlayerError::Runtime(format!("missing component `{node}`")))?;
    comp.scene
        .iter()
        .enumerate()
        .map(|(ordinal, row)| {
            let pos = row
                .cpu
                .iter()
                .find(|(k, _)| k == "position")
                .and_then(|(_, v)| match v {
                    AgeSceneValue::Floats(vals) if vals.len() >= 2 => Some([vals[0], vals[1]]),
                    _ => None,
                })
                .unwrap_or([0.0, 0.0]);
            let size = row
                .cpu
                .iter()
                .find(|(k, _)| k == "size")
                .and_then(|(_, v)| match v {
                    AgeSceneValue::Floats(vals) if vals.len() >= 2 => Some([vals[0], vals[1]]),
                    _ => None,
                })
                .unwrap_or([0.0, 0.0]);
            let visible = row
                .cpu
                .iter()
                .find(|(k, _)| k == "visible")
                .map(|(_, v)| matches!(v, AgeSceneValue::Bool(true)))
                .unwrap_or(true);
            let layer = match row.layer {
                Some(AgeRowLayer::RenderOnly) => Layer::RenderOnly,
                None => Layer::Collision,
            };
            Ok(HostRow {
                ordinal,
                world: [pos[0], pos[1]],
                half: [size[0] * 0.5, size[1] * 0.5],
                layer,
                visible,
            })
        })
        .collect()
}

struct SharedNeutralHost {
    inner: Arc<Mutex<NeutralGfxHost>>,
    instances: Vec<CheckedSceneInstance>,
}

impl AgeGfxHost for SharedNeutralHost {
    fn dispatch(&mut self, symbol: &str, args: &[Value]) -> Result<AgeGfxReturn, AgeGfxFault> {
        if symbol == ace_core::source::age_resources::INSTANCE_DISPATCH_SYMBOL {
            let [Value::I32(row_id), _] = args else {
                return Err(AgeGfxFault::new("bad-args", "expects (i32, str)"));
            };
            let _ = self
                .instances
                .iter()
                .find(|i| i.row_ordinal == *row_id)
                .ok_or_else(|| AgeGfxFault::new("not-an-instance", "row not instance"))?;
            return Ok(AgeGfxReturn::Scalar(Value::I32(1)));
        }
        self.inner.lock().unwrap().dispatch(symbol, args)
    }

    fn dispatch_with_ctx(
        &mut self,
        symbol: &str,
        args: &[Value],
        ctx: &AgeGfxCall<'_>,
    ) -> Result<AgeGfxReturn, AgeGfxFault> {
        if symbol == ace_core::source::age_resources::INSTANCE_DISPATCH_SYMBOL {
            return self.dispatch(symbol, args);
        }
        self.inner
            .lock()
            .unwrap()
            .dispatch_with_ctx(symbol, args, ctx)
    }
}

enum TopdownGuest {
    Ac {
        guest: AcAssetGuest,
        _lantern: Option<Rc<AcAssetModule>>,
    },
    A2r {
        guest: A2rAssetGuest,
        _lantern: Option<Rc<A2rAssetModule>>,
    },
}

pub(crate) struct ColdPhysicsWorld {
    pub physics: PhysicsWorld2d,
    pub player_body: BodyId2d,
    pub player_pos: [f32; 2],
    pub on_wall: bool,
    pub steps_total: u64,
    pub wall_hit_count: u64,
    was_on_wall: bool,
}

impl ColdPhysicsWorld {
    fn from_tilemap(
        map: &PlayerTileMapDoc,
        tileset: Option<&TileSetV2>,
        start_pos: [f32; 2],
        player_half_extents: [f32; 2],
    ) -> Result<Self, PlayerError> {
        let mut physics = PhysicsWorld2d::new([0.0, 0.0]);
        let ts = map.tile_size.max(8.0);
        let half = ts * 0.5;
        for (li, layer) in map.layers.iter().enumerate() {
            if !layer.visible {
                continue;
            }
            for (k, cell) in &layer.cells {
                let Some((cx, cy)) = parse_player_cell_key(k) else {
                    continue;
                };
                if is_player_cell_solid(tileset, cell) {
                    let center = [(cx as f32 + 0.5) * ts, (cy as f32 + 0.5) * ts];
                    physics
                        .add_body(BodySpec2d {
                            kind: BodyKind2d::Static,
                            pos: center,
                            shape: ColliderShape2d::Box {
                                half_extents: [half, half],
                            },
                            is_sensor: false,
                            base_elevation: 0.0,
                            height: 1.0,
                            tag: format!("tile:{li}:{cx},{cy}"),
                        })
                        .map_err(PlayerError::Runtime)?;
                }
            }
        }
        let player_body = physics
            .add_body(BodySpec2d {
                kind: BodyKind2d::Kinematic,
                pos: start_pos,
                shape: ColliderShape2d::Box {
                    half_extents: [
                        player_half_extents[0].max(2.0),
                        player_half_extents[1].max(2.0),
                    ],
                },
                is_sensor: false,
                base_elevation: 0.0,
                height: 1.0,
                tag: "player".to_string(),
            })
            .map_err(PlayerError::Runtime)?;
        Ok(Self {
            physics,
            player_body,
            player_pos: start_pos,
            on_wall: false,
            steps_total: 0,
            wall_hit_count: 0,
            was_on_wall: false,
        })
    }

    fn step(&mut self, dx: f32, dy: f32, dt: f32) -> Result<(), PlayerError> {
        let step_dt = if dt.is_finite() && dt > 0.0 {
            dt.min(0.1)
        } else {
            1.0 / 60.0
        };
        let len = (dx * dx + dy * dy).sqrt();
        let (nx, ny) = if len > 1e-4 {
            (dx / len, dy / len)
        } else {
            (0.0, 0.0)
        };
        let desired = [nx * 160.0 * step_dt, ny * 160.0 * step_dt];
        let mv = self
            .physics
            .move_character_2d(self.player_body, desired, 0.0, step_dt)
            .map_err(PlayerError::Runtime)?;
        self.player_pos = mv.pos;
        self.on_wall = mv.hit_obstacle;
        if self.on_wall && !self.was_on_wall {
            self.wall_hit_count += 1;
        }
        self.was_on_wall = self.on_wall;
        self.steps_total += 1;
        Ok(())
    }
}

pub(crate) struct ColdSpriteAnim {
    pub graph: SpriteAnimGraph,
    pub sheet: image::RgbaImage,
    pub cur_frame: Option<(u32, u32, Vec<u8>)>,
    pub hud_tag: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct PlayerSpriteAnimDoc {
    spritesheet_path: String,
    default_state: String,
    #[serde(default)]
    clips: BTreeMap<String, AnimClipDef>,
}

fn crop_player_anim_frame(
    sheet: &image::RgbaImage,
    rect: [u32; 4],
    flip_x: bool,
) -> (u32, u32, Vec<u8>) {
    let sw = sheet.width();
    let sh = sheet.height();
    if sw == 0 || sh == 0 || rect[2] == 0 || rect[3] == 0 {
        return (1, 1, vec![0, 0, 0, 0]);
    }
    let rx = rect[0].min(sw - 1);
    let ry = rect[1].min(sh - 1);
    let rw = rect[2].min(sw - rx).max(1);
    let rh = rect[3].min(sh - ry).max(1);
    let mut out = Vec::with_capacity((rw * rh * 4) as usize);
    for dy in 0..rh {
        for dx in 0..rw {
            let sx = if flip_x { rx + (rw - 1 - dx) } else { rx + dx };
            let px = sheet.get_pixel(sx, ry + dy).0;
            out.extend_from_slice(&px);
        }
    }
    (rw, rh, out)
}

fn load_cold_sprite_anim(bundle_dir: &Path) -> Option<ColdSpriteAnim> {
    let manifest_anim = fs::read_to_string(bundle_dir.join("bundle-manifest.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<StandaloneBundleManifest>(&s).ok())
        .and_then(|bm| bm.sprite_anim_2d);
    let anim_rel = manifest_anim
        .as_ref()
        .map(|a| a.anim_path.clone())
        .unwrap_or_else(|| "assets/anims/default.anim.json".to_string());
    let raw = fs::read_to_string(bundle_dir.join(&anim_rel)).ok()?;
    let doc: PlayerSpriteAnimDoc = serde_json::from_str(&raw).ok()?;
    let sheet_rel = if !doc.spritesheet_path.trim().is_empty() {
        doc.spritesheet_path.clone()
    } else if let Some(a) = manifest_anim {
        a.spritesheet_path
    } else {
        "assets/atlas.png".to_string()
    };
    let bytes = fs::read(bundle_dir.join(&sheet_rel)).ok()?;
    let sheet = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let mut graph = SpriteAnimGraph::new(doc.default_state);
    for (k, clip) in doc.clips {
        graph.add_clip(k, clip);
    }
    let mut anim = ColdSpriteAnim {
        graph,
        sheet,
        cur_frame: None,
        hud_tag: None,
    };
    anim.step(0.0, 0.0, 0.0);
    Some(anim)
}

impl ColdSpriteAnim {
    fn step(&mut self, dx: f32, dy: f32, dt: f32) {
        let moving = dx.abs() > 0.01 || dy.abs() > 0.01;
        if let Some(dir) = FacingDir::from_delta(dx, -dy, false) {
            self.graph.facing = dir;
        }
        if moving {
            self.graph.set_state("walk", None);
        } else {
            self.graph.set_state("idle", None);
        }
        if dt > 0.0 {
            let _ = self.graph.step(dt.min(0.1));
        }
        if let Some(sample) = self.graph.sample() {
            self.cur_frame = Some(crop_player_anim_frame(
                &self.sheet,
                sample.rect,
                sample.flip_x,
            ));
            self.hud_tag = Some(format!("Anim {}#{}", sample.state, sample.frame_index + 1));
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
struct PlayerCharAppearanceDoc {
    name: String,
    #[serde(default)]
    body_build: u8,
}

#[derive(Clone, Debug, Deserialize)]
struct PlayerCharDoc {
    appearance: PlayerCharAppearanceDoc,
    #[serde(default)]
    equipped: BTreeMap<String, String>,
    rig: PaperDollRig,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct PlayerGearStatsDoc {
    #[serde(default)]
    atk: i32,
    #[serde(default)]
    def: i32,
}

#[derive(Clone, Debug, Deserialize)]
struct PlayerGearItemDoc {
    item: ItemDef,
    #[serde(default)]
    stats: PlayerGearStatsDoc,
}

#[derive(Clone, Debug, Deserialize)]
struct PlayerItemRegistryDoc {
    #[serde(default)]
    items: Vec<PlayerGearItemDoc>,
}

pub(crate) struct ColdPaperDoll {
    pub name: String,
    pub rig: PaperDollRig,
    pub atlas: image::RgbaImage,
    pub atlas_key: String,
    pub item_registry: ItemRegistry,
    pub atk: i32,
    pub def: i32,
    pub equipped_count: usize,
    pub facing: FacingDir,
    pub elapsed: f32,
    pub cur_frame: Option<(u32, u32, Vec<u8>)>,
    pub hud_tag: Option<String>,
}

fn load_cold_paperdoll(bundle_dir: &Path) -> Option<ColdPaperDoll> {
    let cfg = fs::read_to_string(bundle_dir.join("bundle-manifest.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<StandaloneBundleManifest>(&s).ok())
        .and_then(|bm| bm.character_2d)?;

    let char_raw = fs::read_to_string(bundle_dir.join(&cfg.char_path)).ok()?;
    let char_doc: PlayerCharDoc = serde_json::from_str(&char_raw).ok()?;

    let mut item_registry = ItemRegistry::new();
    let mut atk = 8 + (char_doc.appearance.body_build as i32 % 3) * 2;
    let mut def = 6 + (char_doc.appearance.body_build as i32 % 3) * 3;
    if let Ok(reg_raw) = fs::read_to_string(bundle_dir.join(&cfg.registry_path)) {
        if let Ok(reg_doc) = serde_json::from_str::<PlayerItemRegistryDoc>(&reg_raw) {
            let mut by_id = BTreeMap::new();
            for entry in reg_doc.items {
                item_registry.register(entry.item.clone());
                by_id.insert(entry.item.id.clone(), entry.stats);
            }
            for eq_id in char_doc.equipped.values() {
                if let Some(st) = by_id.get(eq_id) {
                    atk += st.atk;
                    def += st.def;
                }
            }
        }
    }

    let atlas_bytes = fs::read(bundle_dir.join(&cfg.layers_atlas_path)).ok()?;
    let atlas = image::load_from_memory(&atlas_bytes).ok()?.to_rgba8();
    let atlas_key = char_doc
        .rig
        .layers
        .first()
        .map(|l| l.atlas.clone())
        .unwrap_or_else(|| cfg.layers_atlas_path.clone());

    let mut pd = ColdPaperDoll {
        name: char_doc.appearance.name,
        rig: char_doc.rig,
        atlas,
        atlas_key,
        item_registry,
        atk,
        def,
        equipped_count: char_doc.equipped.len(),
        facing: FacingDir::South,
        elapsed: 0.0,
        cur_frame: None,
        hud_tag: None,
    };
    pd.step(0.0, 0.0, 0.0);
    Some(pd)
}

impl ColdPaperDoll {
    fn step(&mut self, dx: f32, dy: f32, dt: f32) {
        let moving = dx.abs() > 0.01 || dy.abs() > 0.01;
        if let Some(dir) = FacingDir::from_delta(dx, -dy, false) {
            self.facing = dir;
        }
        if moving && dt > 0.0 {
            self.elapsed += dt.min(0.1);
        }
        let col = if moving {
            ((self.elapsed * 6.0).floor() as usize) % 4
        } else {
            0
        };
        let (_src, flip_x) = self.facing.mirrored_source();
        let sample = AnimSample {
            state: if moving { "walk" } else { "idle" }.to_string(),
            facing: self.facing,
            frame_index: col,
            rect: [(col as u32) * 64, 0, 64, 64],
            flip_x,
            finished: false,
        };
        let mut sizes = BTreeMap::new();
        let dims = [self.atlas.width(), self.atlas.height()];
        sizes.insert(self.atlas_key.clone(), dims);
        for layer in &self.rig.layers {
            sizes.entry(layer.atlas.clone()).or_insert(dims);
        }

        let mut out = vec![0u8; 64 * 64 * 4];
        if let Ok(cmds) = self.rig.compose(
            &sample,
            [0.0, 0.0],
            [64.0, 64.0],
            0.0,
            1.0,
            SpriteEffect::None,
            &sizes,
        ) {
            let aw = self.atlas.width() as f32;
            let ah = self.atlas.height() as f32;
            for cmd in cmds {
                let [u0, v0, u1, v1] = cmd.uv;
                for py in 0..64u32 {
                    let ty = (py as f32 + 0.5) / 64.0;
                    let sy = ((v0 + ty * (v1 - v0)) * ah).floor() as i32;
                    if sy < 0 || sy >= self.atlas.height() as i32 {
                        continue;
                    }
                    for px in 0..64u32 {
                        let tx = (px as f32 + 0.5) / 64.0;
                        let sx = ((u0 + tx * (u1 - u0)) * aw).floor() as i32;
                        if sx < 0 || sx >= self.atlas.width() as i32 {
                            continue;
                        }
                        let src = self.atlas.get_pixel(sx as u32, sy as u32).0;
                        if src[3] == 0 {
                            continue;
                        }
                        let idx = ((py * 64 + px) * 4) as usize;
                        let tr = ((src[0] as f32) * cmd.color[0]).clamp(0.0, 255.0);
                        let tg = ((src[1] as f32) * cmd.color[1]).clamp(0.0, 255.0);
                        let tb = ((src[2] as f32) * cmd.color[2]).clamp(0.0, 255.0);
                        let sa = ((src[3] as f32) / 255.0) * cmd.color[3].clamp(0.0, 1.0);
                        let da = (out[idx + 3] as f32) / 255.0;
                        let out_a = sa + da * (1.0 - sa);
                        if out_a <= 1e-5 {
                            continue;
                        }
                        let inv = da * (1.0 - sa);
                        out[idx] =
                            ((tr * sa + (out[idx] as f32) * inv) / out_a).clamp(0.0, 255.0) as u8;
                        out[idx + 1] = ((tg * sa + (out[idx + 1] as f32) * inv) / out_a)
                            .clamp(0.0, 255.0) as u8;
                        out[idx + 2] = ((tb * sa + (out[idx + 2] as f32) * inv) / out_a)
                            .clamp(0.0, 255.0) as u8;
                        out[idx + 3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        self.cur_frame = Some((64, 64, out));
        let registered = self.item_registry.max_stack("_") > 0;
        if registered {
            self.hud_tag = Some(format!(
                "Char {} | Gear {} | ATK {} DEF {}",
                self.name, self.equipped_count, self.atk, self.def
            ));
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
struct PlayerSkinVertexDoc {
    rest_pos: [f32; 2],
    bone_indices: [usize; 2],
    weights: [f32; 2],
    color: [u8; 4],
}

#[derive(Clone, Debug, Deserialize)]
struct PlayerSkinMeshDoc {
    vertices: Vec<PlayerSkinVertexDoc>,
    triangles: Vec<[usize; 3]>,
}

#[derive(Clone, Debug, Deserialize)]
struct PlayerRigKeyframeDoc {
    time_sec: f32,
    bone_angles: Vec<f32>,
}

#[derive(Clone, Debug, Deserialize)]
struct PlayerRigDoc {
    skeleton: Skeleton2d,
    skin_mesh: PlayerSkinMeshDoc,
    #[serde(default)]
    keyframes: Vec<PlayerRigKeyframeDoc>,
}

pub(crate) struct ColdRig2d {
    pub skeleton: Skeleton2d,
    pub bind_poses: Vec<BoneWorldPose>,
    pub deformer: SkeletonMeshDeformer2d,
    pub colors: Vec<[u8; 4]>,
    pub triangles: Vec<[usize; 3]>,
    pub keyframes: Vec<PlayerRigKeyframeDoc>,
    pub elapsed: f32,
    pub cur_frame: Option<(u32, u32, Vec<u8>)>,
    pub hud_tag: Option<String>,
}

fn load_cold_rig_2d(bundle_dir: &Path) -> Option<ColdRig2d> {
    let cfg = fs::read_to_string(bundle_dir.join("bundle-manifest.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<StandaloneBundleManifest>(&s).ok())
        .and_then(|bm| bm.rig_2d)?;
    let raw = fs::read_to_string(bundle_dir.join(&cfg.rig_path)).ok()?;
    let doc: PlayerRigDoc = serde_json::from_str(&raw).ok()?;
    let mut rest_skel = doc.skeleton.clone();
    for b in &mut rest_skel.bones {
        b.local_angle_rad = b.rest_angle_rad;
    }
    let bind_poses = rest_skel.world_poses();
    let colors: Vec<[u8; 4]> = doc.skin_mesh.vertices.iter().map(|v| v.color).collect();
    let vertices: Vec<SkinVertex2d> = doc
        .skin_mesh
        .vertices
        .iter()
        .map(|v| SkinVertex2d {
            rest_pos: v.rest_pos,
            bone_indices: v.bone_indices,
            weights: v.weights,
        })
        .collect();
    let deformer = SkeletonMeshDeformer2d {
        vertices,
        bind_poses: bind_poses.clone(),
    };
    let mut rig = ColdRig2d {
        skeleton: doc.skeleton,
        bind_poses,
        deformer,
        colors,
        triangles: doc.skin_mesh.triangles,
        keyframes: doc.keyframes,
        elapsed: 0.0,
        cur_frame: None,
        hud_tag: None,
    };
    rig.step(0.0, 0.0, 0.0);
    Some(rig)
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ColdFxPointLight {
    pub position: [f32; 2],
    pub radius: f32,
    pub color: [f32; 3],
    pub intensity: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ColdFxLightingDoc {
    pub preset: String,
    pub emission_rate: f32,
    pub time_of_day: f32,
    pub ambient_enabled: bool,
    #[serde(default)]
    pub day_night_auto: bool,
    #[serde(default)]
    pub lights: Vec<ColdFxPointLight>,
}

#[derive(Clone, Debug)]
pub(crate) struct ColdFxParticleDot {
    pub pos: [f32; 2],
    pub rgba: [f32; 4],
    pub radius: f32,
    pub streak: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ColdFxDrawState {
    pub ambient_enabled: bool,
    pub ambient_rgb: [f32; 3],
    pub lights: Vec<ColdFxPointLight>,
    pub particles: Vec<ColdFxParticleDot>,
    pub time_of_day: f32,
    pub particle_count: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ColdDebugDrawState {
    pub enabled: bool,
    pub collider_boxes: Vec<[f32; 4]>,
    pub hud_line: String,
}

pub(crate) struct ColdFxRuntime {
    pub fx_doc: Option<ColdFxLightingDoc>,
    pub emitter: Option<ParticleEmitter2d>,
    pub input_state: InputState2D,
}

fn parse_cold_preset(name: &str) -> Option<ParticlePreset> {
    match name {
        "fireflies" => Some(ParticlePreset::Fireflies),
        "rain" => Some(ParticlePreset::Rain),
        "snow" => Some(ParticlePreset::Snow),
        "petals" => Some(ParticlePreset::Petals),
        "soil_burst" => Some(ParticlePreset::SoilBurst),
        "water_splash" => Some(ParticlePreset::WaterSplash),
        _ => None,
    }
}

impl ColdFxRuntime {
    pub fn step(&mut self, dt: f32) {
        if let Some(doc) = self.fx_doc.as_mut() {
            if doc.day_night_auto {
                doc.time_of_day = (doc.time_of_day + dt * 0.04).rem_euclid(1.0);
            }
        }
        if let Some(em) = self.emitter.as_mut() {
            em.step(dt.clamp(0.001, 0.05));
        }
    }

    pub fn eval_move_axes(
        &mut self,
        keys: &std::collections::HashSet<String>,
        dt: f32,
    ) -> [f32; 2] {
        // Rebuild from the complete frame snapshot. A released custom binding
        // (e.g. KeyK) must disappear even when no default key changed.
        self.input_state.clear_held();
        for code in [
            "KeyW",
            "KeyA",
            "KeyS",
            "KeyD",
            "ArrowUp",
            "ArrowDown",
            "ArrowLeft",
            "ArrowRight",
            "Space",
        ] {
            let token = match code {
                "KeyW" => "w",
                "KeyA" => "a",
                "KeyS" => "s",
                "KeyD" => "d",
                "ArrowUp" => "arrowup",
                "ArrowDown" => "arrowdown",
                "ArrowLeft" => "arrowleft",
                "ArrowRight" => "arrowright",
                "Space" => "space",
                _ => "",
            };
            self.input_state.set_key(code, keys.contains(token));
        }
        for raw in keys {
            if raw.len() == 1 && raw.chars().all(|c| c.is_ascii_alphabetic()) {
                let code = format!("Key{}", raw.to_ascii_uppercase());
                self.input_state.set_key(&code, true);
            } else if raw.len() == 1 && raw.chars().all(|c| c.is_ascii_digit()) {
                self.input_state.set_key(&format!("Digit{raw}"), true);
            }
        }
        self.input_state.step(dt.clamp(0.001, 0.05));
        let mv = self
            .input_state
            .get_vector("move_left", "move_right", "move_up", "move_down");
        [mv[0], -mv[1]]
    }

    pub fn draw_state(&self) -> Option<ColdFxDrawState> {
        let doc = self.fx_doc.as_ref()?;
        let sample = DayNightCurve2D::stardew_default().sample(doc.time_of_day);
        let particles = self
            .emitter
            .as_ref()
            .map(|em| {
                em.particles()
                    .iter()
                    .map(|p| {
                        let u = (p.age / p.max_age.max(0.01)).clamp(0.0, 1.0);
                        let c0 = em.config.color_start;
                        let c1 = em.config.color_end;
                        ColdFxParticleDot {
                            pos: [p.pos[0] * 48.0, p.pos[1] * 48.0],
                            rgba: [
                                c0[0] + (c1[0] - c0[0]) * u,
                                c0[1] + (c1[1] - c0[1]) * u,
                                c0[2] + (c1[2] - c0[2]) * u,
                                (c0[3] + (c1[3] - c0[3]) * u).clamp(0.1, 0.98),
                            ],
                            radius: (2.2 + (1.0 - u) * 2.2).clamp(1.6, 5.0),
                            streak: doc.preset == "rain",
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let particle_count = self.emitter.as_ref().map(|e| e.active_count()).unwrap_or(0);
        Some(ColdFxDrawState {
            ambient_enabled: doc.ambient_enabled,
            ambient_rgb: sample.ambient,
            lights: doc.lights.clone(),
            particles,
            time_of_day: doc.time_of_day,
            particle_count,
        })
    }
}

fn load_cold_fx_runtime(bundle_dir: &Path) -> Option<ColdFxRuntime> {
    let cfg = fs::read_to_string(bundle_dir.join("bundle-manifest.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<StandaloneBundleManifest>(&s).ok())
        .and_then(|bm| bm.fx_config)?;
    let fx_doc = cfg
        .fx_path
        .as_deref()
        .and_then(|rel| fs::read_to_string(bundle_dir.join(rel)).ok())
        .and_then(|raw| serde_json::from_str::<ColdFxLightingDoc>(&raw).ok());
    let mut emitter = fx_doc.as_ref().and_then(|doc| {
        let preset = parse_cold_preset(&doc.preset)?;
        let mut pcfg =
            ParticleEmitterConfig::preset(preset, "fx_particles", [0, 0, 16, 16], [0.0, 0.0]);
        pcfg.box_extents = [4.5, 2.8];
        pcfg.rate = doc.emission_rate.clamp(1.0, 120.0);
        if matches!(
            preset,
            ParticlePreset::Rain | ParticlePreset::Snow | ParticlePreset::Petals
        ) {
            pcfg.vel_min[1] = -pcfg.vel_min[1].abs().max(0.4);
            pcfg.vel_max[1] = -pcfg.vel_max[1].abs().max(0.6);
            pcfg.gravity[1] = -pcfg.gravity[1].abs();
        }
        let mut em = ParticleEmitter2d::new(pcfg);
        for _ in 0..16 {
            em.step(1.0 / 30.0);
        }
        Some(em)
    });
    if let Some(em) = emitter.as_mut() {
        em.step(1.0 / 60.0);
    }
    let input_doc = cfg
        .inputmap_path
        .as_deref()
        .and_then(|rel| InputMapDoc::load_file(&bundle_dir.join(rel)).ok())
        .unwrap_or_default();
    Some(ColdFxRuntime {
        fx_doc,
        emitter,
        input_state: InputState2D::new(input_doc),
    })
}

fn rig_edge(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0])
}

impl ColdRig2d {
    fn step(&mut self, dx: f32, dy: f32, dt: f32) {
        let moving = dx.abs() > 0.01 || dy.abs() > 0.01;
        if moving && dt > 0.0 {
            self.elapsed += dt.min(0.1);
        } else if !moving {
            self.elapsed = 0.0;
        }
        if !self.keyframes.is_empty() {
            let n = self.keyframes.len();
            if n == 1 {
                for (b, &a) in self
                    .skeleton
                    .bones
                    .iter_mut()
                    .zip(&self.keyframes[0].bone_angles)
                {
                    b.local_angle_rad = a;
                }
            } else {
                let dur = self
                    .keyframes
                    .last()
                    .map(|k| k.time_sec + 0.35)
                    .unwrap_or(0.7)
                    .max(0.1);
                let phase = self.elapsed.rem_euclid(dur);
                let mut idx_a = 0usize;
                for (i, k) in self.keyframes.iter().enumerate() {
                    if phase >= k.time_sec {
                        idx_a = i;
                    }
                }
                let idx_b = (idx_a + 1) % n;
                let ta = self.keyframes[idx_a].time_sec;
                let tb = if idx_b == 0 {
                    dur
                } else {
                    self.keyframes[idx_b].time_sec
                };
                let alpha = ((phase - ta) / (tb - ta).max(1e-4)).clamp(0.0, 1.0);
                for (bi, b) in self.skeleton.bones.iter_mut().enumerate() {
                    let va = self.keyframes[idx_a]
                        .bone_angles
                        .get(bi)
                        .copied()
                        .unwrap_or(b.local_angle_rad);
                    let vb = self.keyframes[idx_b]
                        .bone_angles
                        .get(bi)
                        .copied()
                        .unwrap_or(va);
                    b.local_angle_rad = va + (vb - va) * alpha;
                }
            }
        }

        let cur_poses = self.skeleton.world_poses();
        let deformed = self.deformer.deform(&cur_poses);
        let flip_x = dx < -0.05;
        let to_px =
            |p: [f32; 2]| -> [f32; 2] { [32.0 + if flip_x { -p[0] } else { p[0] }, 38.0 - p[1]] };
        let mut out = vec![0u8; 64 * 64 * 4];
        for &[i0, i1, i2] in &self.triangles {
            let (Some(&w0), Some(&w1), Some(&w2)) =
                (deformed.get(i0), deformed.get(i1), deformed.get(i2))
            else {
                continue;
            };
            let (p0, p1, p2) = (to_px(w0), to_px(w1), to_px(w2));
            let area = rig_edge(p0, p1, p2);
            if area.abs() < 1e-4 {
                continue;
            }
            let min_x = p0[0].min(p1[0]).min(p2[0]).floor().clamp(0.0, 63.0) as usize;
            let max_x = p0[0].max(p1[0]).max(p2[0]).ceil().clamp(0.0, 63.0) as usize;
            let min_y = p0[1].min(p1[1]).min(p2[1]).floor().clamp(0.0, 63.0) as usize;
            let max_y = p0[1].max(p1[1]).max(p2[1]).ceil().clamp(0.0, 63.0) as usize;
            let (c0, c1, c2) = (self.colors[i0], self.colors[i1], self.colors[i2]);
            for py in min_y..=max_y {
                for px in min_x..=max_x {
                    let pt = [px as f32 + 0.5, py as f32 + 0.5];
                    let e0 = rig_edge(p1, p2, pt) / area;
                    let e1 = rig_edge(p2, p0, pt) / area;
                    let e2 = rig_edge(p0, p1, pt) / area;
                    if e0 >= -0.02 && e1 >= -0.02 && e2 >= -0.02 {
                        let (u, v, w) =
                            (e0.clamp(0.0, 1.0), e1.clamp(0.0, 1.0), e2.clamp(0.0, 1.0));
                        let sum = (u + v + w).max(1e-5);
                        let idx = (py * 64 + px) * 4;
                        out[idx] =
                            ((c0[0] as f32 * u + c1[0] as f32 * v + c2[0] as f32 * w) / sum) as u8;
                        out[idx + 1] =
                            ((c0[1] as f32 * u + c1[1] as f32 * v + c2[1] as f32 * w) / sum) as u8;
                        out[idx + 2] =
                            ((c0[2] as f32 * u + c1[2] as f32 * v + c2[2] as f32 * w) / sum) as u8;
                        out[idx + 3] = 255;
                    }
                }
            }
        }
        self.cur_frame = Some((64, 64, out));
        let _ = self.bind_poses.len();
        self.hud_tag = Some(format!(
            "Rig {} | Bones {} | Keys {}",
            self.skeleton.id,
            self.skeleton.bones.len(),
            self.keyframes.len()
        ));
    }
}

pub(crate) struct TopdownBackend {
    bundle_dir: PathBuf,
    scene_node: String,
    row_names: Vec<String>,
    host_rows: Vec<HostRow>,
    initial_host_rows: Vec<HostRow>,
    initial_hero_pos: [f32; 2],
    initial_hero_half: [f32; 2],
    instances: Vec<CheckedSceneInstance>,
    guest: TopdownGuest,
    tilemap: Option<PlayerTileMapDoc>,
    tileset: Option<TileSetV2>,
    physics: Option<ColdPhysicsWorld>,
    sprite_anim: Option<ColdSpriteAnim>,
    paperdoll: Option<ColdPaperDoll>,
    rig_2d: Option<ColdRig2d>,
    fx_runtime: Option<ColdFxRuntime>,
    gameplay: Option<ColdGameplay2dRuntime>,
}

impl TopdownBackend {
    fn open(bundle_dir: &Path, manifest: &OutputManifest) -> Result<Self, PlayerError> {
        let pairs = topdown_source_pairs(bundle_dir, manifest)?;
        let (desc, discovered) = compile_topdown_desc(&pairs)?;
        let host_rows = extract_host_rows(&desc, &discovered.scene_node)?;
        // Host rows carry only the ordinal. Keep its original scene identity
        // alongside the runtime data for cold rendering after reordering.
        let row_names = desc
            .components
            .iter()
            .find(|component| component.name == discovered.scene_node)
            .into_iter()
            .flat_map(|component| &component.scene)
            .map(|row| row.name.clone())
            .collect();
        let instances =
            checked_scene_instances(&desc, &discovered.scene_module, &discovered.scene_node)
                .unwrap_or_default();
        let has_atlas_hook = pairs
            .iter()
            .any(|(id, src)| id == &discovered.scene_mod_id && src.contains("fn load_atlas"));
        let lantern_stage = bundle_dir.join("lantern");
        let target_pairs: Vec<(String, String)> = match discovered.target_mod_id.as_deref() {
            Some(t_mod) if lantern_stage.exists() => {
                let filtered: Vec<(String, String)> = pairs
                    .iter()
                    .filter(|(id, _)| id == t_mod)
                    .cloned()
                    .collect();
                if filtered.is_empty() {
                    pairs.clone()
                } else {
                    filtered
                }
            }
            _ => Vec::new(),
        };

        let guest = match manifest.backend {
            OutputBackend::Ac => {
                let scout_mod = AcAssetModule::load_topdown(
                    pairs,
                    &discovered.scene_mod_id,
                    &bundle_dir.join("scout"),
                )
                .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                let lantern = if let (Some(t_mod), true) = (
                    discovered.target_mod_id.as_deref(),
                    !target_pairs.is_empty(),
                ) {
                    Some(
                        AcAssetModule::load_topdown(target_pairs, t_mod, &lantern_stage)
                            .map_err(|e| PlayerError::Runtime(e.to_string()))?,
                    )
                } else {
                    None
                };
                let mut g = AcAssetGuest::open_topdown(scout_mod, bundle_dir, &desc)
                    .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                if has_atlas_hook {
                    let host = NeutralGfxHost::new(host_rows.clone(), bundle_dir);
                    let _atlas = g
                        .run_graphics_hook_i32(Some(Box::new(host)))
                        .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                }
                TopdownGuest::Ac {
                    guest: g,
                    _lantern: lantern,
                }
            }
            OutputBackend::A2r => {
                let scout_mod = A2rAssetModule::load_topdown(
                    pairs,
                    &discovered.scene_mod_id,
                    &bundle_dir.join("scout"),
                )
                .map_err(PlayerError::Runtime)?;
                let lantern = if let (Some(t_mod), true) = (
                    discovered.target_mod_id.as_deref(),
                    !target_pairs.is_empty(),
                ) {
                    Some(
                        A2rAssetModule::load_topdown(target_pairs, t_mod, &lantern_stage)
                            .map_err(PlayerError::Runtime)?,
                    )
                } else {
                    None
                };
                let g = A2rAssetGuest::open_topdown(scout_mod, bundle_dir)
                    .map_err(PlayerError::Runtime)?;
                if has_atlas_hook {
                    let host = NeutralGfxHost::new(host_rows.clone(), bundle_dir);
                    let _atlas = g
                        .run_graphics_hook_i32(Some(Box::new(host)))
                        .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                }
                TopdownGuest::A2r {
                    guest: g,
                    _lantern: lantern,
                }
            }
            OutputBackend::Av => unreachable!(),
        };

        let (tilemap, tileset) = load_bundle_tilemap_and_tileset(bundle_dir);
        let start_row = host_rows.get(1).or_else(|| host_rows.first());
        let (initial_hero_pos, initial_hero_half) = match start_row {
            Some(r) => (r.world, [r.half[0] * 0.9, r.half[1] * 0.9]),
            None => ([16.0, 16.0], [10.0, 10.0]),
        };
        let physics = match &tilemap {
            Some(doc) => Some(ColdPhysicsWorld::from_tilemap(
                doc,
                tileset.as_ref(),
                initial_hero_pos,
                initial_hero_half,
            )?),
            None => None,
        };

        let sprite_anim = load_cold_sprite_anim(bundle_dir);
        let paperdoll = load_cold_paperdoll(bundle_dir);
        let rig_2d = load_cold_rig_2d(bundle_dir);
        let fx_runtime = load_cold_fx_runtime(bundle_dir);
        let gameplay = load_cold_gameplay2d(bundle_dir);
        let initial_host_rows = host_rows.clone();

        Ok(Self {
            bundle_dir: bundle_dir.to_path_buf(),
            scene_node: discovered.scene_node,
            row_names,
            host_rows,
            initial_host_rows,
            initial_hero_pos,
            initial_hero_half,
            instances,
            guest,
            tilemap,
            tileset,
            physics,
            sprite_anim,
            paperdoll,
            rig_2d,
            fx_runtime,
            gameplay,
        })
    }

    pub fn tick(&mut self, dx: f32, dy: f32, dt: f32) -> Result<(), PlayerError> {
        let gameplay_active = self
            .gameplay
            .as_ref()
            .map(|g| g.outcome == ColdGameplay2dOutcome::Playing)
            .unwrap_or(true);
        if gameplay_active {
            let mut tick_host = NeutralGfxHost::new(self.host_rows.clone(), &self.bundle_dir);
            tick_host.set_input(0, dx, dy, false);
            tick_host.set_dt(dt);
            let shared = Arc::new(Mutex::new(tick_host));
            let proxy = SharedNeutralHost {
                inner: Arc::clone(&shared),
                instances: self.instances.clone(),
            };
            match &mut self.guest {
                TopdownGuest::Ac { guest, .. } => guest
                    .tick_with_graphics(Box::new(proxy))
                    .map_err(|e| PlayerError::Runtime(e.to_string()))?,
                TopdownGuest::A2r { guest, .. } => guest
                    .tick_with_graphics(Box::new(proxy))
                    .map_err(|e| PlayerError::Runtime(e.to_string()))?,
            }
            self.host_rows = shared.lock().unwrap().rows().to_vec();
            if let Some(phys) = self.physics.as_mut() {
                phys.step(dx, dy, dt)?;
                let actor_idx = if self.host_rows.len() > 1 { 1 } else { 0 };
                if let Some(actor) = self.host_rows.get_mut(actor_idx) {
                    actor.world = phys.player_pos;
                }
            }
            if let Some(rig) = self.rig_2d.as_mut() {
                rig.step(dx, dy, dt);
            } else if let Some(pd) = self.paperdoll.as_mut() {
                pd.step(dx, dy, dt);
            } else if let Some(anim) = self.sprite_anim.as_mut() {
                anim.step(dx, dy, dt);
            }
        }
        if let Some(fx) = self.fx_runtime.as_mut() {
            fx.step(dt);
        }
        let hero_pos = self.scout_world().unwrap_or(self.initial_hero_pos);
        if let Some(gp) = self.gameplay.as_mut() {
            gp.step(dt, hero_pos);
        }
        Ok(())
    }

    pub fn restart(&mut self) -> Result<(), PlayerError> {
        self.host_rows = self.initial_host_rows.clone();
        if let Some(doc) = &self.tilemap {
            self.physics = Some(ColdPhysicsWorld::from_tilemap(
                doc,
                self.tileset.as_ref(),
                self.initial_hero_pos,
                self.initial_hero_half,
            )?);
        }
        if let Some(gp) = self.gameplay.as_mut() {
            gp.reset();
        }
        Ok(())
    }

    pub fn gameplay_draw(&self) -> Option<ColdGameplay2dDrawState> {
        self.gameplay.as_ref().map(|g| g.draw_snapshot())
    }

    pub fn gameplay_hud(&self) -> Option<String> {
        self.gameplay.as_ref().map(|g| g.hud_summary())
    }

    pub fn gameplay_camera_config(&self) -> (bool, f32) {
        self.gameplay
            .as_ref()
            .map(|g| (g.doc.camera_follow, g.doc.camera_smooth))
            .unwrap_or((false, 8.0))
    }

    pub fn rows(&self) -> &[HostRow] {
        &self.host_rows
    }

    pub fn scout_world(&self) -> Option<[f32; 2]> {
        if let Some(phys) = &self.physics {
            return Some(phys.player_pos);
        }
        self.host_rows
            .get(1)
            .or_else(|| self.host_rows.first())
            .map(|r| r.world)
    }

    pub fn tilemap(&self) -> Option<&PlayerTileMapDoc> {
        self.tilemap.as_ref()
    }

    pub fn tileset(&self) -> Option<&TileSetV2> {
        self.tileset.as_ref()
    }

    pub fn actor_frame_rgba(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.rig_2d
            .as_ref()
            .and_then(|r| r.cur_frame.clone())
            .or_else(|| self.paperdoll.as_ref().and_then(|p| p.cur_frame.clone()))
            .or_else(|| self.sprite_anim.as_ref().and_then(|a| a.cur_frame.clone()))
    }

    pub fn anim_hud(&self) -> Option<String> {
        self.rig_2d
            .as_ref()
            .and_then(|r| r.hud_tag.clone())
            .or_else(|| self.paperdoll.as_ref().and_then(|p| p.hud_tag.clone()))
            .or_else(|| self.sprite_anim.as_ref().and_then(|a| a.hud_tag.clone()))
    }

    pub fn physics_hud(&self) -> Option<String> {
        let phys = self.physics.as_ref()?;
        let state = if phys.on_wall { "WALL" } else { "60Hz" };
        let tiles = self
            .tilemap
            .as_ref()
            .map(|m| m.layers.iter().map(|l| l.cells.len()).sum::<usize>())
            .unwrap_or(0);
        Some(format!(
            "Tiles {tiles} | Pos ({:.1}, {:.1}) | {state} | Hits {}",
            phys.player_pos[0], phys.player_pos[1], phys.wall_hit_count
        ))
    }

    pub fn fx_draw_state(&self) -> Option<ColdFxDrawState> {
        self.fx_runtime.as_ref().and_then(ColdFxRuntime::draw_state)
    }

    pub fn eval_input_axes(
        &mut self,
        keys: &std::collections::HashSet<String>,
        dt: f32,
    ) -> [f32; 2] {
        if let Some(fx) = self.fx_runtime.as_mut() {
            return fx.eval_move_axes(keys, dt);
        }
        let mut ix = 0.0_f32;
        let mut iy = 0.0_f32;
        for k in keys {
            match k.as_str() {
                "a" | "arrowleft" => ix -= 1.0,
                "d" | "arrowright" => ix += 1.0,
                "w" | "arrowup" => iy += 1.0,
                "s" | "arrowdown" => iy -= 1.0,
                _ => {}
            }
        }
        [ix, iy]
    }

    pub fn debug_draw_state(&self, enabled: bool, dt: f32) -> ColdDebugDrawState {
        let pos = self.scout_world().unwrap_or([0.0, 0.0]);
        let mut boxes = vec![[pos[0], pos[1], 18.0, 18.0]];
        if let Some(tilemap) = &self.tilemap {
            let ts = tilemap.tile_size.max(8.0);
            for layer in tilemap.layers.iter().filter(|l| l.visible) {
                for (k, cell) in &layer.cells {
                    if boxes.len() >= 64 {
                        break;
                    }
                    if is_player_cell_solid(self.tileset.as_ref(), cell) {
                        if let Some((cx, cy)) = parse_player_cell_key(k) {
                            boxes.push([(cx as f32 + 0.5) * ts, (cy as f32 + 0.5) * ts, ts, ts]);
                        }
                    }
                }
            }
        }
        let fx = self.fx_draw_state();
        let particle_count = fx.as_ref().map(|d| d.particle_count).unwrap_or(0);
        let time_of_day = fx.as_ref().map(|d| d.time_of_day).unwrap_or(0.5);
        let fps = (1.0 / dt.max(0.001)).clamp(1.0, 240.0);
        ColdDebugDrawState {
            enabled,
            collider_boxes: boxes.clone(),
            hud_line: format!(
                "COLD DEBUG | FPS {:.1} | Pos ({:.1}, {:.1}) | Particles {} | ToD {:.0}% | Boxes {}",
                fps,
                pos[0],
                pos[1],
                particle_count,
                time_of_day * 100.0,
                boxes.len()
            ),
        }
    }

    pub fn scene_node_name(&self) -> &str {
        &self.scene_node
    }
}

fn scene3d_default_vp(pixels: [f32; 2], eye: [f32; 3]) -> Mat4 {
    Camera3d {
        eye: Vec3::from_array(eye),
        target: Vec3::ZERO,
        up: Vec3::Y,
        projection: Projection::Perspective {
            fov_y_deg: 45.0,
            aspect: pixels[0] / pixels[1].max(1.0),
            near: 0.1,
            far: 200.0,
        },
    }
    .view_proj()
}

fn collect_output_at_sources(
    root: &Path,
    cur: &Path,
    out: &mut BTreeMap<String, String>,
) -> Result<(), PlayerError> {
    for entry in fs::read_dir(cur)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            if entry.file_name().to_string_lossy() != "scene3d" {
                collect_output_at_sources(root, &path, out)?;
            }
        } else if path.extension().and_then(|s| s.to_str()) == Some("at") {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if rel != "pac.at" {
                out.insert(rel, fs::read_to_string(&path)?);
            }
        }
    }
    Ok(())
}

fn strip_editor_only_view3d_props(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        if line.trim().starts_with("pickable:") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn scene3d_source_pairs(sources: &BTreeMap<String, String>) -> (Vec<(String, String)>, String) {
    let mut pairs = Vec::new();
    let mut entry = None;
    for (rel, content) in sources {
        if !rel.ends_with(".at") || rel == "pac.at" {
            continue;
        }
        let stem = Path::new(rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("main")
            .to_string();
        if stem == "main" {
            entry = Some("main".to_string());
        } else if entry.is_none() {
            entry = Some(stem.clone());
        }
        pairs.push((stem, strip_editor_only_view3d_props(content)));
    }
    (pairs, entry.unwrap_or_else(|| "main".to_string()))
}

pub(crate) struct Scene3dBackend {
    pub runtime: SurfaceRuntime,
    pub session: LightingEnvSession,
    pub(crate) glb_overrides: Vec<glb_loader::GlbOverrideGroup>,
    pub aspect: f32,
    pub(crate) base_frame: agp::render3d::lighting_env::LightingEnvFrame,
    pub(crate) dynamic_mesh_keys: BTreeMap<gameplay3d_cold::ColdDynamicPrimKind, (String, String)>,
    pub play_world: Option<gameplay3d_cold::ColdPlay3dWorld>,
    pub gameplay: Option<gameplay3d_cold::ColdGameplay3dRuntime>,
    pub audio: AudioEngine,
}

impl Scene3dBackend {
    pub fn has_gameplay(&self) -> bool {
        self.gameplay.is_some()
    }

    pub fn gameplay_hud(&self) -> Option<String> {
        self.gameplay.as_ref().map(|g| g.hud_summary())
    }

    pub fn gameplay_banner(&self) -> Option<(String, bool)> {
        self.gameplay.as_ref().and_then(|g| g.outcome_banner())
    }

    pub fn step_gameplay(
        &mut self,
        keys: &std::collections::HashSet<String>,
        dt: f32,
    ) -> Result<(), PlayerError> {
        let (Some(pw), Some(gp)) = (self.play_world.as_mut(), self.gameplay.as_mut()) else {
            return Ok(());
        };
        let pressed = |key: &str, arrow: &str| u8::from(keys.contains(key) || keys.contains(arrow));
        let move_x = f32::from(pressed("d", "arrowright")) - f32::from(pressed("a", "arrowleft"));
        let move_y = f32::from(pressed("w", "arrowup")) - f32::from(pressed("s", "arrowdown"));
        let ev = pw.step_fixed(dt, [move_x, move_y], keys.contains("space"), gp);
        if !ev.picked_up.is_empty() {
            let _ = self.audio.play_sfx("assets/audio/pickup.wav", 0.85, 1.0);
        }
        if ev.damaged {
            let _ = self.audio.play_sfx("assets/audio/hit.wav", 0.85, 1.0);
        }
        if ev.won || ev.checkpoint_activated.is_some() {
            let _ = self.audio.play_sfx("assets/audio/victory.wav", 0.90, 1.0);
        }
        self.apply_gameplay_frame()
    }

    pub fn restart_gameplay(&mut self) -> Result<(), PlayerError> {
        if let (Some(pw), Some(gp)) = (self.play_world.as_mut(), self.gameplay.as_mut()) {
            pw.reset();
            gp.reset();
            self.apply_gameplay_frame()?;
        }
        Ok(())
    }

    pub fn apply_gameplay_frame(&mut self) -> Result<(), PlayerError> {
        let (Some(pw), Some(gp)) = (self.play_world.as_ref(), self.gameplay.as_ref()) else {
            return self.apply_glb_overrides();
        };
        let mut visuals = pw.hero_visuals();
        visuals.extend(gp.dynamic_visuals());
        let (eye, target) = pw.camera_eye_target();
        let frame = gameplay3d_cold::build_gameplay_frame(
            &self.base_frame,
            &self.glb_overrides,
            &self.dynamic_mesh_keys,
            &visuals,
            gp.doc.atmosphere,
            gp.dynamic_beacon_light(),
            eye,
            target,
            self.aspect,
        )
        .map_err(PlayerError::Runtime)?;

        let surf_id = self.session.surface();
        self.runtime
            .with_scene3d_mut(surf_id, |scene3d, gpu| {
                scene3d
                    .mesh
                    .set_lighting_env_frame(gpu, Some(frame))
                    .map_err(|e| PlayerError::Runtime(e.to_string()))
            })
            .ok_or_else(|| {
                PlayerError::Runtime("Scene3d surface missing content for gameplay frame".into())
            })??;
        self.session
            .set_camera_pose_override(Some((Vec3::from_array(eye), Vec3::from_array(target))));
        Ok(())
    }

    pub(crate) fn apply_glb_overrides(&mut self) -> Result<(), PlayerError> {
        if self.glb_overrides.is_empty() {
            return Ok(());
        }
        let mut frame = self.session.current_frame().clone();
        frame.batches = glb_loader::replace_glb_batches(&frame.batches, &self.glb_overrides)
            .map_err(PlayerError::Runtime)?;
        let surf_id = self.session.surface();
        let overrides = &self.glb_overrides;
        self.runtime
            .with_scene3d_mut(surf_id, |scene3d, gpu| {
                for group in overrides {
                    for (idx, sub) in group.submeshes.iter().enumerate() {
                        if !sub.maps.is_empty() {
                            scene3d
                                .store
                                .get_or_upload_scene_with_uv(gpu, &group.model, idx)
                                .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                        } else {
                            scene3d
                                .store
                                .get_or_upload_scene(gpu, &group.model, idx)
                                .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                        }
                    }
                }
                scene3d
                    .mesh
                    .set_lighting_env_frame(gpu, Some(frame))
                    .map_err(|e| PlayerError::Runtime(e.to_string()))
            })
            .ok_or_else(|| {
                PlayerError::Runtime("Scene3d surface missing content for GLB override".into())
            })??;
        Ok(())
    }

    fn open(
        bundle_dir: &Path,
        manifest: &OutputManifest,
        width: u32,
        height: u32,
    ) -> Result<Self, PlayerError> {
        let backend = manifest.backend;
        let mut sources = BTreeMap::new();
        let scene = scene3d_runtime::Scene::load(bundle_dir, &manifest.entry_module)
            .map_err(PlayerError::Runtime)?;
        let (pairs, entry) = match &scene {
            Some(scene) => (scene.modules(), scene.entry.clone()),
            None => {
                collect_output_at_sources(bundle_dir, bundle_dir, &mut sources)?;
                scene3d_source_pairs(&sources)
            }
        };
        if pairs.is_empty() {
            return Err(PlayerError::Runtime(
                "cold Scene3d bundle is missing module descriptors".into(),
            ));
        }

        let glb_overrides =
            glb_loader::load_bundle_glb_overrides(&sources, scene.as_ref(), bundle_dir)
                .map_err(PlayerError::Runtime)?;

        let pixels = [width.max(160) as f32, height.max(120) as f32];
        let eye = Vec3::from_array(SCENE3D_DEFAULT_EYE);
        let vp = scene3d_default_vp(pixels, SCENE3D_DEFAULT_EYE);

        let gpu =
            GpuDevice::new().map_err(|e| PlayerError::Runtime(format!("GPU init failed: {e}")))?;
        let mut runtime = SurfaceRuntime::new(gpu)
            .map_err(|e| PlayerError::Runtime(format!("SurfaceRuntime init failed: {e}")))?;

        let mod_dir = bundle_dir.join("scene3d");
        let prepared = match backend {
            OutputBackend::Ac => {
                PreparedLightingEnv::load_ac(&pairs, &entry, &mod_dir, pixels, eye, vp)
            }
            OutputBackend::A2r => {
                PreparedLightingEnv::load_a2r(&pairs, &entry, &mod_dir, pixels, eye, vp)
            }
            OutputBackend::Av => {
                return Err(PlayerError::Runtime(
                    "AV is not a compiled cold output backend".into(),
                ));
            }
        }
        .map_err(PlayerError::Runtime)?;

        let session = prepared
            .mount(&mut runtime, pixels, eye, vp)
            .map_err(PlayerError::Runtime)?;

        if !glb_overrides.is_empty() {
            let surf_id = session.surface();
            runtime
                .with_scene3d_mut(surf_id, |scene3d, gpu_dev| {
                    for group in &glb_overrides {
                        for (idx, sub) in group.submeshes.iter().enumerate() {
                            if !sub.maps.is_empty() {
                                scene3d
                                    .store
                                    .get_or_upload_scene_with_uv(gpu_dev, &group.model, idx)
                                    .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                            } else {
                                scene3d
                                    .store
                                    .get_or_upload_scene(gpu_dev, &group.model, idx)
                                    .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                            }
                        }
                    }
                    Ok::<(), PlayerError>(())
                })
                .transpose()?;
        }

        let base_frame = session.current_frame().clone();
        let aspect = (width.max(160) as f32 / height.max(120) as f32).max(0.1);
        let mut audio = AudioEngine::new_default();
        let audio_dir = bundle_dir.join("assets").join("audio");
        if audio_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&audio_dir) {
                for ent in entries.flatten() {
                    let p = ent.path();
                    if p.is_file() {
                        let ext = p
                            .extension()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_ascii_lowercase());
                        if matches!(ext.as_deref(), Some("wav" | "ogg")) {
                            let rel = format!("assets/audio/{}", ent.file_name().to_string_lossy());
                            let _ = audio.load_file(rel, &p);
                        }
                    }
                }
            }
        }

        let loaded_gp = load_cold_gameplay3d(bundle_dir)?;
        let mut dynamic_mesh_keys = BTreeMap::new();
        let (play_world, gameplay) = if let Some((gp, colliders)) = loaded_gp {
            let surf_id = session.surface();
            let uploaded = runtime
                .with_scene3d_mut(surf_id, |scene3d, gpu_dev| {
                    gameplay3d_cold::upload_dynamic_primitive_meshes(gpu_dev, &mut scene3d.store)
                        .map_err(PlayerError::Runtime)
                })
                .ok_or_else(|| {
                    PlayerError::Runtime("Scene3d surface missing for dynamic gameplay".into())
                })??;
            dynamic_mesh_keys = uploaded;
            let cfg = gameplay3d_cold::ColdPlayer3dConfig {
                spawn_pos: gp.doc.spawn_pos,
                ..gameplay3d_cold::ColdPlayer3dConfig::default()
            };
            let pw = gameplay3d_cold::ColdPlay3dWorld::new(cfg, colliders);
            (Some(pw), Some(gp))
        } else {
            (None, None)
        };

        let mut backend_obj = Self {
            runtime,
            session,
            glb_overrides,
            aspect,
            base_frame,
            dynamic_mesh_keys,
            play_world,
            gameplay,
            audio,
        };
        if backend_obj.has_gameplay() {
            backend_obj.apply_gameplay_frame()?;
        } else {
            backend_obj.apply_glb_overrides()?;
        }
        Ok(backend_obj)
    }
}

pub(crate) enum ColdRuntime {
    Widget(WidgetBackend),
    Topdown(Box<TopdownBackend>),
    Scene3d(Box<Scene3dBackend>),
}

impl ColdRuntime {
    pub fn close(self) {
        if let Self::Scene3d(mut scene) = self {
            let _ = scene.session.close(&mut scene.runtime);
        }
    }
}

fn open_cold_runtime(
    bundle_dir: &Path,
    manifest: &OutputManifest,
    data_file: Option<&Path>,
    width: u32,
    height: u32,
) -> Result<(ColdRuntime, PlayerAppData), PlayerError> {
    // Verify, smoke and windowed launches share the same validated snapshot.
    let seed = bundle_dir.join("app_data.json");
    let app_data = if manifest.shape == ProductShape::WidgetApp {
        AppDataCheckpoint::load_for_app(data_file.unwrap_or(&seed), Some(&seed))
            .map_err(PlayerError::Runtime)?
    } else {
        AppDataCheckpoint::load(&seed)
    };
    let runtime = match (manifest.backend, manifest.shape) {
        (OutputBackend::Ac, ProductShape::WidgetApp) => {
            ColdRuntime::Widget(WidgetBackend::open_ac(bundle_dir)?)
        }
        (OutputBackend::A2r, ProductShape::WidgetApp) => {
            ColdRuntime::Widget(WidgetBackend::open_a2r(bundle_dir)?)
        }
        (_, ProductShape::Topdown2d) => {
            ColdRuntime::Topdown(Box::new(TopdownBackend::open(bundle_dir, manifest)?))
        }
        (_, ProductShape::Scene3d) => ColdRuntime::Scene3d(Box::new(Scene3dBackend::open(
            bundle_dir, manifest, width, height,
        )?)),
        (OutputBackend::Av, _) => {
            return Err(PlayerError::Runtime(
                "standalone player only supports compiled AC or A2R artifacts".into(),
            ))
        }
    };
    Ok((runtime, app_data))
}

pub fn check_non_blank_png(label: &str, png: &[u8]) -> Result<(), PlayerError> {
    if png.len() < 32 {
        return Err(PlayerError::Runtime(format!("{label}: PNG too small")));
    }
    let img = image::load_from_memory(png)
        .map_err(|e| PlayerError::Runtime(format!("{label}: decode PNG failed: {e}")))?
        .to_rgba8();
    runtime_ui::check_non_blank_rgba(label, img.as_raw())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ColdAppListItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub tag: String,
}

#[path = "../../app_timer.rs"]
mod app_timer;
use app_timer::{AppDataCheckpoint, AppTimerState as ColdAppTimerState};
use ColdAppDataStore as AppDataStore;

const COLD_TAG_CYCLE: &[&str] = &["Focus", "Work", "Study", "Personal", "UI", "App"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ColdAppDataStore {
    pub schema: String,
    #[serde(default)]
    pub kv: BTreeMap<String, String>,
    #[serde(default)]
    pub lists: BTreeMap<String, Vec<ColdAppListItem>>,
    #[serde(default)]
    pub timers: BTreeMap<String, ColdAppTimerState>,
}

impl Default for ColdAppDataStore {
    fn default() -> Self {
        let mut kv = BTreeMap::new();
        kv.insert("active_page".to_string(), "tasks".to_string());
        kv.insert("filter".to_string(), "All".to_string());
        kv.insert("tag_filter".to_string(), "All".to_string());
        kv.insert("new_tag".to_string(), "Focus".to_string());
        kv.insert("search".to_string(), String::new());
        kv.insert("sessions_done".to_string(), "0".to_string());
        kv.insert("compact_mode".to_string(), "false".to_string());
        kv.insert("notify_enabled".to_string(), "true".to_string());
        kv.insert("font_scale".to_string(), "16".to_string());
        let mut lists = BTreeMap::new();
        lists.insert(
            "todos".to_string(),
            vec![
                ColdAppListItem {
                    id: "1".to_string(),
                    title: "Design AutoUI theme tokens".to_string(),
                    done: true,
                    tag: "UI".to_string(),
                },
                ColdAppListItem {
                    id: "2".to_string(),
                    title: "Wire dynamic scrollable list".to_string(),
                    done: false,
                    tag: "App".to_string(),
                },
            ],
        );
        let mut timers = BTreeMap::new();
        timers.insert("pomodoro".to_string(), ColdAppTimerState::default());
        Self {
            schema: "forge.app_data.v1".to_string(),
            kv,
            lists,
            timers,
        }
    }
}

type PlayerAppData = (ColdAppDataStore, AppDataCheckpoint);

impl ColdAppDataStore {
    /// Keep --verify and offscreen smoke scripts on the same single-save path.
    fn apply_app_script(
        &mut self,
        checkpoint: &mut AppDataCheckpoint,
        drafts: &mut BTreeMap<String, String>,
        actions: &[String],
        tick_secs: f32,
        dispatched: &mut Vec<String>,
    ) -> Result<(), PlayerError> {
        let mut changed = false;
        for action in actions {
            if let Some((k, v)) = action
                .strip_prefix("@kv:set:")
                .and_then(|s| s.split_once('='))
            {
                self.set_str(k.trim(), v.trim());
            } else if !self.dispatch_action(action, drafts) {
                continue;
            }
            dispatched.push(action.clone());
            changed = true;
        }
        if tick_secs.is_finite() && tick_secs > 0.0 && self.has_running_timers() {
            if !self.tick_timers(tick_secs).is_empty() {
                dispatched.push("timer_done".into());
            }
            changed = true;
        }
        if changed {
            checkpoint
                .save_changes(self)
                .map_err(PlayerError::Runtime)?;
        }
        Ok(())
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.kv.get(key).map(String::as_str)
    }

    pub fn set_str(&mut self, key: impl Into<String>, val: impl Into<String>) {
        self.kv.insert(key.into(), val.into());
    }

    pub fn get_bool(&self, key: &str, default_val: bool) -> bool {
        self.kv
            .get(key)
            .map(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "true" | "1" | "yes" | "on"
                )
            })
            .unwrap_or(default_val)
    }

    pub fn set_bool(&mut self, key: impl Into<String>, value: bool) {
        self.kv
            .insert(key.into(), if value { "true" } else { "false" }.to_string());
    }

    pub fn get_f32(&self, key: &str, default_val: f32) -> f32 {
        self.kv
            .get(key)
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(default_val)
    }

    pub fn set_f32(&mut self, key: impl Into<String>, value: f32) {
        let formatted = if (value.fract()).abs() < 0.05 {
            format!("{:.0}", value)
        } else {
            format!("{:.2}", value)
        };
        self.kv.insert(key.into(), formatted);
    }

    pub fn filtered_list_items(&self, list_name: &str) -> Vec<&ColdAppListItem> {
        let filter = self
            .kv
            .get("filter")
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| "all".to_string());
        let tag_filter = self
            .kv
            .get("tag_filter")
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "all".to_string());
        let search = self
            .kv
            .get("search")
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        self.lists
            .get(list_name)
            .map(|v| {
                v.iter()
                    .filter(|it| match filter.as_str() {
                        "active" => !it.done,
                        "done" => it.done,
                        _ => true,
                    })
                    .filter(|it| {
                        tag_filter.is_empty()
                            || tag_filter == "all"
                            || it.tag.eq_ignore_ascii_case(&tag_filter)
                    })
                    .filter(|it| {
                        search.is_empty()
                            || it.title.to_ascii_lowercase().contains(&search)
                            || it.tag.to_ascii_lowercase().contains(&search)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn summary_line(&self) -> String {
        let vis = self.filtered_list_items("todos").len();
        let total = self.lists.get("todos").map(|v| v.len()).unwrap_or(0);
        let completed = self
            .timers
            .get("pomodoro")
            .map(|t| t.completed_count)
            .unwrap_or(0);
        format!(
            "Timer {} ({}) | Sessions {} | Visible {}/{}",
            self.timer_mmss("pomodoro"),
            if self.has_running_timers() {
                "Running"
            } else {
                "Paused"
            },
            completed,
            vis,
            total
        )
    }

    pub fn completion_ratio(&self, list_name: &str) -> f32 {
        let items = self.lists.get(list_name).map(Vec::as_slice).unwrap_or(&[]);
        if items.is_empty() {
            return 0.0;
        }
        let done = items.iter().filter(|it| it.done).count();
        done as f32 / items.len() as f32
    }

    pub fn eval_condition(&self, cond: &str) -> bool {
        let expr = cond.trim();
        if expr.is_empty() {
            return true;
        }
        let lookup = |k: &str| -> String {
            let clean = k.trim().trim_start_matches("kv.").trim_start_matches('.');
            self.kv.get(clean).cloned().unwrap_or_default()
        };
        if let Some((lhs, rhs)) = expr.split_once("==") {
            return lookup(lhs)
                .eq_ignore_ascii_case(rhs.trim().trim_matches('"').trim_matches('\''));
        }
        if let Some((lhs, rhs)) = expr.split_once("!=") {
            return !lookup(lhs)
                .eq_ignore_ascii_case(rhs.trim().trim_matches('"').trim_matches('\''));
        }
        if let Some(rest) = expr.strip_prefix('!') {
            return matches!(
                lookup(rest).trim().to_ascii_lowercase().as_str(),
                "" | "false" | "0" | "no" | "off"
            );
        }
        !matches!(
            lookup(expr).trim().to_ascii_lowercase().as_str(),
            "" | "false" | "0" | "no" | "off"
        )
    }

    pub fn interpolate_template(&self, input: &str) -> String {
        let mut out = input.to_string();
        for (k, v) in &self.kv {
            for pat in [format!("${{kv.{k}}}"), format!("#{{kv.{k}}}")] {
                if out.contains(&pat) {
                    out = out.replace(&pat, v);
                }
            }
        }
        for (list_name, items) in &self.lists {
            let done = items.iter().filter(|it| it.done).count();
            let total = items.len();
            let pct = ((done * 100) + total / 2).checked_div(total).unwrap_or(0);
            for prefix in ["${@", "#{", "${"] {
                out = out
                    .replace(&format!("{prefix}{list_name}.done}}"), &done.to_string())
                    .replace(&format!("{prefix}{list_name}.total}}"), &total.to_string())
                    .replace(&format!("{prefix}{list_name}.pct}}"), &format!("{pct}%"));
            }
        }
        for (timer_id, timer) in &self.timers {
            let mmss = self.timer_mmss(timer_id);
            let state = if timer.running { "Running" } else { "Paused" };
            let pct = (self.timer_ratio(timer_id) * 100.0).round() as u32;
            let ratio_str = format!("{:.2}", self.timer_ratio(timer_id));
            let completed = timer.completed_count.to_string();
            for prefix in ["#{", "${"] {
                out = out
                    .replace(&format!("{prefix}timer.{timer_id}.mmss}}"), &mmss)
                    .replace(&format!("{prefix}timer.{timer_id}.state}}"), state)
                    .replace(&format!("{prefix}timer.{timer_id}.completed}}"), &completed)
                    .replace(
                        &format!("{prefix}timer.{timer_id}.pct}}"),
                        &format!("{pct}%"),
                    )
                    .replace(&format!("{prefix}timer.{timer_id}.ratio}}"), &ratio_str);
            }
        }
        out
    }

    pub fn dispatch_action(&mut self, action: &str, drafts: &mut BTreeMap<String, String>) -> bool {
        let act = action.trim();
        if let Some(page) = act.strip_prefix("@page:") {
            self.set_str("active_page", page.trim());
            return true;
        }
        if let Some(rest) = act.strip_prefix("@list:add:") {
            let mut parts = rest.splitn(3, ':');
            let list_name = parts.next().unwrap_or("todos");
            let source = parts.next().unwrap_or("new_task");
            let tag_source = parts.next();
            let title = drafts
                .get(source)
                .cloned()
                .or_else(|| self.kv.get(source).cloned())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    source
                        .strip_prefix('=')
                        .map(str::to_string)
                        .unwrap_or_default()
                });
            let clean = title.trim();
            if clean.is_empty() {
                return false;
            }
            let tag = tag_source
                .and_then(|ts| {
                    drafts
                        .get(ts)
                        .cloned()
                        .or_else(|| self.kv.get(ts).cloned())
                        .or_else(|| {
                            ts.strip_prefix('=')
                                .map(str::to_string)
                                .or_else(|| (!ts.trim().is_empty()).then(|| ts.trim().to_string()))
                        })
                })
                .filter(|t| !t.trim().is_empty() && !t.eq_ignore_ascii_case("all"))
                .unwrap_or_else(|| "Task".to_string());
            let entries = self.lists.entry(list_name.to_string()).or_default();
            let next_num = entries
                .iter()
                .filter_map(|it| it.id.parse::<u64>().ok())
                .max()
                .unwrap_or(entries.len() as u64)
                + 1;
            entries.push(ColdAppListItem {
                id: next_num.to_string(),
                title: clean.to_string(),
                done: false,
                tag,
            });
            drafts.insert(source.to_string(), String::new());
            self.set_str(source, "");
            return true;
        }
        if let Some(rest) = act.strip_prefix("@list:cycle_tag:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            if parts.len() == 2 {
                if let Some(entries) = self.lists.get_mut(parts[0]) {
                    if let Some(it) = entries.iter_mut().find(|i| i.id == parts[1]) {
                        let cur_idx = COLD_TAG_CYCLE
                            .iter()
                            .position(|t| t.eq_ignore_ascii_case(&it.tag));
                        let next_idx = cur_idx.map(|i| (i + 1) % COLD_TAG_CYCLE.len()).unwrap_or(0);
                        it.tag = COLD_TAG_CYCLE[next_idx].to_string();
                        return true;
                    }
                }
            }
            return false;
        }
        if let Some(rest) = act.strip_prefix("@timer:start:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            let id = parts.first().copied().unwrap_or("pomodoro").trim();
            let custom_secs = parts
                .get(1)
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v > 0.0);
            let entry = self.timers.entry(id.to_string()).or_default();
            if let Some(secs) = custom_secs {
                if !entry.running
                    && ((entry.duration_secs - secs).abs() > 0.1
                        || entry.remaining_secs <= 0.001
                        || (entry.remaining_secs - entry.duration_secs).abs() < 0.1)
                {
                    entry.duration_secs = secs;
                    entry.remaining_secs = secs;
                }
            }
            if entry.remaining_secs <= 0.001 {
                entry.remaining_secs = entry.duration_secs.max(1.0);
            }
            entry.running = true;
            return true;
        }
        if let Some(id) = act.strip_prefix("@timer:pause:") {
            if let Some(t) = self.timers.get_mut(id.trim()) {
                t.running = false;
                return true;
            }
            return false;
        }
        if let Some(rest) = act.strip_prefix("@timer:reset:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            let id = parts.first().copied().unwrap_or("pomodoro").trim();
            let custom_secs = parts
                .get(1)
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v > 0.0);
            let entry = self.timers.entry(id.to_string()).or_default();
            if let Some(secs) = custom_secs {
                entry.duration_secs = secs;
            }
            entry.running = false;
            entry.remaining_secs = entry.duration_secs.max(1.0);
            return true;
        }
        if let Some(rest) = act.strip_prefix("@kv:inc:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            if parts.len() == 2 {
                let key = parts[0].trim();
                let delta = parts[1].trim().parse::<i64>().unwrap_or(1);
                let cur = self
                    .kv
                    .get(key)
                    .and_then(|v| v.trim().parse::<i64>().ok())
                    .unwrap_or(0);
                self.set_str(key, (cur + delta).to_string());
                return true;
            }
            return false;
        }
        if let Some(rest) = act.strip_prefix("@list:toggle:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            if parts.len() == 2 {
                if let Some(entries) = self.lists.get_mut(parts[0]) {
                    if let Some(it) = entries.iter_mut().find(|i| i.id == parts[1]) {
                        it.done = !it.done;
                        return true;
                    }
                }
            }
            return false;
        }
        if let Some(rest) = act.strip_prefix("@list:delete:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            if parts.len() == 2 {
                if let Some(entries) = self.lists.get_mut(parts[0]) {
                    let before = entries.len();
                    entries.retain(|i| i.id != parts[1]);
                    return entries.len() < before;
                }
            }
            return false;
        }
        if let Some(list_name) = act.strip_prefix("@list:clear_done:") {
            if let Some(entries) = self.lists.get_mut(list_name.trim()) {
                let before = entries.len();
                entries.retain(|i| !i.done);
                return entries.len() < before;
            }
            return false;
        }
        if let Some(rest) = act.strip_prefix("@kv:set:") {
            if let Some((k, v)) = rest.split_once('=') {
                self.set_str(k.trim(), v.trim());
                return true;
            }
            return false;
        }
        if let Some(k) = act.strip_prefix("@kv:toggle:") {
            let cur = self.get_bool(k.trim(), false);
            self.set_bool(k.trim(), !cur);
            return true;
        }
        false
    }
}

fn run_verify_bundle(
    bundle_dir: &Path,
    send_messages: &[String],
    data_file: Option<&Path>,
    app_actions: &[String],
    tick_secs: f32,
) -> Result<PlayerSmokeReport, PlayerError> {
    let (product_name, manifest, _ui_presentation) = load_bundle_metadata(bundle_dir)?;
    let (mut rt, (mut store, mut checkpoint)) = open_cold_runtime(
        bundle_dir,
        &manifest,
        data_file,
        SCENE3D_DEFAULT_PIXELS[0] as u32,
        SCENE3D_DEFAULT_PIXELS[1] as u32,
    )?;

    let (texts, events_dispatched, tick_world) = match &mut rt {
        ColdRuntime::Widget(widget) => {
            let mut dispatched = Vec::new();
            if send_messages.is_empty() && app_actions.is_empty() && tick_secs <= 0.0 {
                if let Some(first) = widget.handlers().into_iter().next() {
                    widget.dispatch(&first)?;
                    dispatched.push(first);
                }
            } else {
                for msg in send_messages {
                    widget.dispatch(msg)?;
                    dispatched.push(msg.clone());
                }
            }
            if !app_actions.is_empty() || tick_secs > 0.0 {
                store.apply_app_script(
                    &mut checkpoint,
                    &mut BTreeMap::new(),
                    app_actions,
                    tick_secs,
                    &mut dispatched,
                )?;
            }
            let texts = widget.read_texts()?;
            (texts, dispatched, None)
        }
        ColdRuntime::Topdown(topdown) => {
            topdown.tick(1.0, 0.0, 0.016)?;
            (
                vec![format!("Topdown2D {:?} live tick ok", manifest.backend)],
                vec!["tick".into()],
                topdown.scout_world(),
            )
        }
        ColdRuntime::Scene3d(scene) => {
            let mut dispatched = vec!["render".into()];
            if scene.has_gameplay() {
                scene.apply_gameplay_frame()?;
            } else {
                for msg in send_messages {
                    scene
                        .session
                        .send(&mut scene.runtime, msg)
                        .map_err(PlayerError::Runtime)?;
                    scene
                        .session
                        .advance(&mut scene.runtime, 0.016)
                        .map_err(PlayerError::Runtime)?;
                    scene.apply_glb_overrides()?;
                    dispatched.push(msg.clone());
                }
                scene.apply_glb_overrides()?;
            }
            scene
                .runtime
                .frame(None, &Default::default())
                .map_err(|e| PlayerError::Runtime(e.to_string()))?;
            let (_digest, png, _w, _h) = scene
                .runtime
                .capture(scene.session.surface(), "verify")
                .ok_or_else(|| {
                PlayerError::Runtime("Scene3d verify capture missing frame".into())
            })?;
            check_non_blank_png("verify-scene3d", &png)?;
            (
                vec![format!("Scene3d {:?} cold GPU verify ok", manifest.backend)],
                dispatched,
                None,
            )
        }
    };
    let gameplay_summary = match &rt {
        ColdRuntime::Topdown(td) => td.gameplay_hud(),
        ColdRuntime::Scene3d(scene) => scene.gameplay_hud(),
        _ => None,
    };
    let app_summary = matches!(&rt, ColdRuntime::Widget(_)).then(|| store.summary_line());
    rt.close();

    Ok(PlayerSmokeReport {
        format: "forge.player-report/1".into(),
        product_name,
        backend: manifest.backend,
        shape: manifest.shape,
        uses_av_fallback: false,
        asset_licenses: manifest.asset_licenses,
        texts,
        events_dispatched,
        tick_world,
        gameplay_summary,
        app_summary,
        passed: true,
    })
}

#[allow(clippy::too_many_arguments)]
fn run_smoke_frames_on_dir(
    bundle_dir: &Path,
    frames: u32,
    width: u32,
    height: u32,
    send_messages: Vec<String>,
    debug_overlay: bool,
    data_file: Option<PathBuf>,
    app_actions: Vec<String>,
    input_script: Vec<(u32, u32, String)>,
    tick_secs: f32,
    smoke_out: &Path,
) -> Result<PlayerSmokeReport, PlayerError> {
    let (product_name, manifest, ui_presentation) = load_bundle_metadata(bundle_dir)?;
    let (rt, app_data) =
        open_cold_runtime(bundle_dir, &manifest, data_file.as_deref(), width, height)?;
    runtime_ui::run_offscreen_smoke_frames(
        runtime_ui::OffscreenSmokeSpec {
            product_name,
            backend: manifest.backend,
            shape: manifest.shape,
            asset_licenses: manifest.asset_licenses,
            ui_presentation,
            bundle_dir: bundle_dir.to_path_buf(),
            app_data,
            send_messages,
            app_actions,
            input_script,
            tick_secs,
            debug_overlay,
            frames,
            width,
            height,
        },
        rt,
        smoke_out,
    )
}

fn write_report_if_requested(
    report_path: Option<&Path>,
    rep: &PlayerSmokeReport,
) -> Result<(), PlayerError> {
    if let Some(path) = report_path {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(path, serde_json::to_string_pretty(rep).unwrap_or_default())?;
    }
    Ok(())
}

#[test]
fn plan047_verify_and_smoke_reject_invalid_app_data_without_actions() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("forge-player-{}-{stamp}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let manifest = root.join("output-manifest.json");
    fs::write(
        &manifest,
        serde_json::json!({
            "format": "forge.output-product/1", "project_id": "app", "revision_seq": 1,
            "backend": "ac", "shape": "widget_app", "abi": "ac.mod/1",
            "uses_av_fallback": false, "sdk_version": "", "runtime_precondition": "",
            "source_hashes": {}, "asset_licenses": {}, "entry_module": "src/main.at"
        })
        .to_string(),
    )
    .unwrap();
    let data = root.join("app_data.json");
    fs::write(&data, b"broken").unwrap();
    let png = root.join("smoke.png");
    let verify = run_verify_bundle(&root, &[], None, &[], 0.0);
    let smoke = run_smoke_frames_on_dir(
        &root,
        1,
        320,
        240,
        vec![],
        false,
        None,
        vec![],
        vec![],
        0.0,
        &png,
    );
    for error in [verify.unwrap_err(), smoke.unwrap_err()] {
        assert!(error.to_string().contains("app_data.json"), "{error}");
    }
    assert_eq!(fs::read(&data).unwrap(), b"broken");
    assert!(!png.exists());
    fs::remove_file(data).unwrap();
    fs::remove_file(manifest).unwrap();
    fs::remove_dir(root).unwrap();
}

fn run_spawned<T, F>(name: &str, f: F) -> Result<T, PlayerError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, PlayerError> + Send + 'static,
{
    let handle = std::thread::Builder::new()
        .name(name.into())
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .map_err(|e| PlayerError::Runtime(format!("spawn `{name}` failed: {e}")))?;
    handle
        .join()
        .map_err(|_| PlayerError::Runtime(format!("thread `{name}` panicked")))?
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("forge-player error: {e}");
            return ExitCode::from(2);
        }
    };

    let dir = match resolve_bundle_dir(args.bundle_dir) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("forge-player bundle resolution failed: {e}");
            return ExitCode::from(1);
        }
    };

    if let (Some(frames), Some(smoke_out)) = (args.smoke_frames, args.smoke_out) {
        let send_msgs = args.send_messages.clone();
        let app_acts = args.app_actions.clone();
        let input_script = args.input_script.clone();
        let tick_secs = args.tick_secs;
        let data_f = args.data_file.clone();
        let dbg_on = args.debug_overlay;
        let res = run_spawned("player-smoke-frames", move || {
            run_smoke_frames_on_dir(
                &dir,
                frames,
                args.width,
                args.height,
                send_msgs,
                dbg_on,
                data_f,
                app_acts,
                input_script,
                tick_secs,
                &smoke_out,
            )
        });
        return match res {
            Ok(rep) => {
                if let Err(e) = write_report_if_requested(args.report.as_deref(), &rep) {
                    eprintln!("forge-player failed writing report: {e}");
                    return ExitCode::from(1);
                }
                println!(
                    "forge-player smoke ok: frames={frames} product={} backend={:?} shape={:?}",
                    rep.product_name, rep.backend, rep.shape
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("forge-player failed: {e}");
                ExitCode::from(1)
            }
        };
    }

    if args.verify {
        let send_msgs = args.send_messages.clone();
        let app_acts = args.app_actions.clone();
        let data_f = args.data_file.clone();
        let tick_secs = args.tick_secs;
        let res = run_spawned("player-verify", move || {
            run_verify_bundle(&dir, &send_msgs, data_f.as_deref(), &app_acts, tick_secs)
        });
        return match res {
            Ok(rep) => {
                if let Err(e) = write_report_if_requested(args.report.as_deref(), &rep) {
                    eprintln!("forge-player failed writing report: {e}");
                    return ExitCode::from(1);
                }
                println!(
                    "forge-player smoke ok: product={} backend={:?} shape={:?}",
                    rep.product_name, rep.backend, rep.shape
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("forge-player failed: {e}");
                ExitCode::from(1)
            }
        };
    }

    let (product_name, manifest, ui_presentation) = match load_bundle_metadata(&dir) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("forge-player failed loading bundle: {e}");
            return ExitCode::from(1);
        }
    };
    let (rt, app_data) = match open_cold_runtime(
        &dir,
        &manifest,
        args.data_file.as_deref(),
        args.width,
        args.height,
    ) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("forge-player failed opening cold runtime: {e}");
            return ExitCode::from(1);
        }
    };

    if let Err(e) = runtime_ui::run_windowed(
        product_name,
        manifest.backend,
        ui_presentation,
        dir,
        app_data,
        rt,
        args.width,
        args.height,
        args.debug_overlay,
    ) {
        eprintln!("forge-player window failed: {e}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
