//! PLAN-040: Real-time 3D gameplay loop (collectibles, 3D patrol hazards,
//! invulnerability frames, checkpoints, unlockable Sky Beacon portal, win/loss
//! state machine, dynamic 3D particles & sky atmosphere presets).

use crate::physics3d::{DynamicPrimitiveKind, DynamicVisual3d};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const GAMEPLAY3D_SCHEMA: &str = "forge.gameplay3d.v1";
pub const DEFAULT_GAMEPLAY3D_REL: &str = "assets/gameplay/default.gameplay3d.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Atmosphere3dPreset {
    Day,
    #[default]
    Dusk,
    Night,
}

impl Atmosphere3dPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Dusk => "Dusk",
            Self::Night => "Night",
        }
    }

    /// `(hemi_sky, hemi_ground, hemi_energy, sun_dir, sun_color, sun_energy, turbidity, rayleigh, sky_exposure, fog_color, fog_density)`
    #[allow(clippy::type_complexity)]
    pub fn atmosphere_params(
        self,
    ) -> (
        [f32; 3],
        [f32; 3],
        f32,
        [f32; 3],
        [f32; 3],
        f32,
        f32,
        f32,
        f32,
        [f32; 3],
        f32,
    ) {
        match self {
            Self::Day => (
                [0.62, 0.80, 1.0],
                [0.24, 0.22, 0.18],
                0.95,
                [0.45, 0.82, 0.35],
                [1.0, 0.96, 0.88],
                2.1,
                3.2,
                1.4,
                0.85,
                [0.65, 0.78, 0.94],
                0.008,
            ),
            Self::Dusk => (
                [0.48, 0.42, 0.72],
                [0.22, 0.14, 0.12],
                0.85,
                [0.52, 0.24, -0.78],
                [1.0, 0.62, 0.32],
                1.95,
                7.5,
                3.2,
                0.65,
                [0.42, 0.30, 0.46],
                0.012,
            ),
            Self::Night => (
                [0.14, 0.20, 0.42],
                [0.06, 0.08, 0.14],
                0.55,
                [-0.35, 0.48, -0.72],
                [0.52, 0.68, 1.0],
                0.85,
                2.0,
                0.6,
                0.35,
                [0.07, 0.10, 0.20],
                0.016,
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Collectible3dKind {
    Crystal,
    Relic,
    Key,
    EnergyOrb,
}

impl Collectible3dKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Crystal => "Crystal",
            Self::Relic => "Relic",
            Self::Key => "Key",
            Self::EnergyOrb => "EnergyOrb",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collectible3dDef {
    pub id: String,
    pub kind: Collectible3dKind,
    pub pos: [f32; 3],
    #[serde(default = "default_collectible_radius")]
    pub radius: f32,
    #[serde(default = "default_collectible_points")]
    pub points: i32,
}

fn default_collectible_radius() -> f32 {
    1.15
}

fn default_collectible_points() -> i32 {
    250
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HazardPatrol3dDef {
    pub id: String,
    pub name: String,
    pub start_pos: [f32; 3],
    pub end_pos: [f32; 3],
    #[serde(default = "default_hazard_speed")]
    pub speed: f32,
    #[serde(default = "default_hazard_radius")]
    pub radius: f32,
    #[serde(default = "default_hazard_damage")]
    pub damage: i32,
}

fn default_hazard_speed() -> f32 {
    2.4
}

fn default_hazard_radius() -> f32 {
    0.85
}

fn default_hazard_damage() -> i32 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint3dDef {
    pub id: String,
    pub pos: [f32; 3],
    #[serde(default = "default_checkpoint_radius")]
    pub radius: f32,
}

fn default_checkpoint_radius() -> f32 {
    1.25
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoalBeacon3dDef {
    pub id: String,
    pub pos: [f32; 3],
    #[serde(default = "default_beacon_radius")]
    pub radius: f32,
    #[serde(default = "default_true")]
    pub requires_all_collectibles: bool,
}

fn default_beacon_radius() -> f32 {
    1.55
}

fn default_true() -> bool {
    true
}

fn default_max_hp() -> i32 {
    3
}

fn default_spawn_pos() -> [f32; 3] {
    [0.0, 0.02, 4.2]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForgeGameplay3dDoc {
    pub schema: String,
    pub title: String,
    pub objective: String,
    #[serde(default = "default_max_hp")]
    pub max_hp: i32,
    #[serde(default = "default_spawn_pos")]
    pub spawn_pos: [f32; 3],
    #[serde(default)]
    pub atmosphere: Atmosphere3dPreset,
    #[serde(default)]
    pub collectibles: Vec<Collectible3dDef>,
    #[serde(default)]
    pub hazards: Vec<HazardPatrol3dDef>,
    #[serde(default)]
    pub checkpoints: Vec<Checkpoint3dDef>,
    #[serde(default)]
    pub goal_beacon: Option<GoalBeacon3dDef>,
}

impl Default for ForgeGameplay3dDoc {
    fn default() -> Self {
        Self::skybeacon_preset()
    }
}

impl ForgeGameplay3dDoc {
    pub fn skybeacon_preset() -> Self {
        Self {
            schema: GAMEPLAY3D_SCHEMA.into(),
            title: "SkyBeacon Ruins".into(),
            objective: "Gather all 3 sky crystals & ignite the Sky Beacon!".into(),
            max_hp: 3,
            spawn_pos: [0.0, 0.02, 4.2],
            atmosphere: Atmosphere3dPreset::Dusk,
            collectibles: vec![
                Collectible3dDef {
                    id: "crystal_entry".into(),
                    kind: Collectible3dKind::Crystal,
                    pos: [0.0, 0.65, 1.8],
                    radius: 1.15,
                    points: 250,
                },
                Collectible3dDef {
                    id: "crystal_platform".into(),
                    kind: Collectible3dKind::Relic,
                    pos: [0.0, 1.65, -1.2],
                    radius: 1.20,
                    points: 350,
                },
                Collectible3dDef {
                    id: "crystal_terrace".into(),
                    kind: Collectible3dKind::Key,
                    pos: [2.2, 0.65, -2.0],
                    radius: 1.20,
                    points: 400,
                },
            ],
            hazards: vec![HazardPatrol3dDef {
                id: "sentinel_west".into(),
                name: "Ruin Wisp".into(),
                start_pos: [-3.4, 0.55, 0.8],
                end_pos: [-2.0, 0.55, 0.8],
                speed: 2.2,
                radius: 0.82,
                damage: 1,
            }],
            checkpoints: vec![Checkpoint3dDef {
                id: "cp_bridge".into(),
                pos: [0.0, 1.02, -1.6],
                radius: 1.35,
            }],
            goal_beacon: Some(GoalBeacon3dDef {
                id: "sky_beacon".into(),
                pos: [0.0, 0.05, -4.6],
                radius: 1.55,
                requires_all_collectibles: true,
            }),
        }
    }
}

pub fn load_gameplay3d_doc(project_root: &Path) -> Option<ForgeGameplay3dDoc> {
    let candidates = [
        project_root.join(DEFAULT_GAMEPLAY3D_REL),
        project_root.join("assets/gameplay3d.json"),
    ];
    for p in candidates {
        if p.is_file() {
            if let Ok(text) = fs::read_to_string(&p) {
                if let Ok(doc) = serde_json::from_str::<ForgeGameplay3dDoc>(&text) {
                    return Some(doc);
                }
            }
        }
    }
    None
}

pub fn project_has_gameplay3d_doc(project_root: &Path) -> bool {
    project_root.join(DEFAULT_GAMEPLAY3D_REL).is_file()
}

pub fn save_gameplay3d_doc(
    project_root: &Path,
    doc: &ForgeGameplay3dDoc,
) -> Result<PathBuf, String> {
    let out = project_root.join(DEFAULT_GAMEPLAY3D_REL);
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create gameplay3d dir: {e}"))?;
    }
    let json =
        serde_json::to_string_pretty(doc).map_err(|e| format!("serialize gameplay3d: {e}"))?;
    fs::write(&out, json).map_err(|e| format!("write `{}`: {e}", out.display()))?;
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gameplay3dOutcome {
    Playing,
    Victory,
    GameOver,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gameplay3dBurstDot {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub color: [f32; 4],
    pub age: f32,
    pub max_age: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gameplay3dStepEvents {
    pub picked_up: Vec<String>,
    pub damaged: bool,
    pub checkpoint_activated: Option<String>,
    pub won: bool,
    pub lost: bool,
}

#[derive(Clone, Debug)]
pub struct Gameplay3dRuntime {
    pub doc: ForgeGameplay3dDoc,
    pub hp: i32,
    pub score: i32,
    pub collected_ids: BTreeSet<String>,
    pub activated_checkpoints: BTreeSet<String>,
    pub active_checkpoint: [f32; 3],
    pub hazard_positions: Vec<[f32; 3]>,
    pub hazard_dirs: Vec<f32>,
    pub invuln_secs: f32,
    pub elapsed_secs: f32,
    pub outcome: Gameplay3dOutcome,
    pub bursts: Vec<Gameplay3dBurstDot>,
}

impl Gameplay3dRuntime {
    pub fn from_doc(doc: ForgeGameplay3dDoc) -> Self {
        let hp = doc.max_hp.max(1);
        let active_checkpoint = doc.spawn_pos;
        let hazard_positions = doc.hazards.iter().map(|h| h.start_pos).collect();
        let hazard_dirs = vec![1.0; doc.hazards.len()];
        Self {
            doc,
            hp,
            score: 0,
            collected_ids: BTreeSet::new(),
            activated_checkpoints: BTreeSet::new(),
            active_checkpoint,
            hazard_positions,
            hazard_dirs,
            invuln_secs: 0.0,
            elapsed_secs: 0.0,
            outcome: Gameplay3dOutcome::Playing,
            bursts: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.hp = self.doc.max_hp.max(1);
        self.score = 0;
        self.collected_ids.clear();
        self.activated_checkpoints.clear();
        self.active_checkpoint = self.doc.spawn_pos;
        self.hazard_positions = self.doc.hazards.iter().map(|h| h.start_pos).collect();
        self.hazard_dirs = vec![1.0; self.doc.hazards.len()];
        self.invuln_secs = 0.0;
        self.elapsed_secs = 0.0;
        self.outcome = Gameplay3dOutcome::Playing;
        self.bursts.clear();
    }

    pub fn portal_unlocked(&self) -> bool {
        match &self.doc.goal_beacon {
            Some(goal) if goal.requires_all_collectibles => self
                .doc
                .collectibles
                .iter()
                .all(|c| self.collected_ids.contains(&c.id)),
            Some(_) => true,
            None => false,
        }
    }

    pub fn step(&mut self, dt: f32, player_pos: [f32; 3]) -> Gameplay3dStepEvents {
        let dt = dt.clamp(0.0, 0.1);
        self.elapsed_secs += dt;
        self.invuln_secs = (self.invuln_secs - dt).max(0.0);
        for b in &mut self.bursts {
            b.age += dt;
            b.pos[0] += b.vel[0] * dt;
            b.pos[1] += b.vel[1] * dt;
            b.pos[2] += b.vel[2] * dt;
            b.vel[1] -= 4.5 * dt;
        }
        self.bursts.retain(|b| b.age < b.max_age);

        let mut ev = Gameplay3dStepEvents::default();
        if self.outcome != Gameplay3dOutcome::Playing {
            return ev;
        }

        // Advance 3D patrol hazards
        for (i, h) in self.doc.hazards.iter().enumerate() {
            if let Some(pos) = self.hazard_positions.get_mut(i) {
                let dx = h.end_pos[0] - h.start_pos[0];
                let dy = h.end_pos[1] - h.start_pos[1];
                let dz = h.end_pos[2] - h.start_pos[2];
                let seg_len = (dx * dx + dy * dy + dz * dz).sqrt();
                if seg_len > 0.05 {
                    let dir = self.hazard_dirs.get(i).copied().unwrap_or(1.0);
                    let nx = dx / seg_len;
                    let ny = dy / seg_len;
                    let nz = dz / seg_len;
                    pos[0] += nx * h.speed * dir * dt;
                    pos[1] += ny * h.speed * dir * dt;
                    pos[2] += nz * h.speed * dir * dt;
                    let t = ((pos[0] - h.start_pos[0]) * dx
                        + (pos[1] - h.start_pos[1]) * dy
                        + (pos[2] - h.start_pos[2]) * dz)
                        / (seg_len * seg_len);
                    if t >= 1.0 {
                        *pos = h.end_pos;
                        if let Some(d) = self.hazard_dirs.get_mut(i) {
                            *d = -1.0;
                        }
                    } else if t <= 0.0 {
                        *pos = h.start_pos;
                        if let Some(d) = self.hazard_dirs.get_mut(i) {
                            *d = 1.0;
                        }
                    }
                }
            }
        }

        let hero_center = [player_pos[0], player_pos[1] + 0.65, player_pos[2]];

        // Collectibles
        let mut new_pickups = Vec::new();
        for item in &self.doc.collectibles {
            if self.collected_ids.contains(&item.id) {
                continue;
            }
            if dist3(hero_center, item.pos) <= item.radius + 0.45 {
                self.collected_ids.insert(item.id.clone());
                self.score += item.points;
                new_pickups.push(item.pos);
                ev.picked_up.push(item.id.clone());
            }
        }
        for p in new_pickups {
            self.spawn_burst(p, [0.35, 0.92, 1.0, 1.0], 10);
        }

        // Checkpoints
        let mut new_cp_burst = None;
        for cp in &self.doc.checkpoints {
            if !self.activated_checkpoints.contains(&cp.id)
                && dist3(player_pos, cp.pos) <= cp.radius + 0.45
            {
                self.activated_checkpoints.insert(cp.id.clone());
                self.active_checkpoint = [cp.pos[0], cp.pos[1] + 0.04, cp.pos[2]];
                ev.checkpoint_activated = Some(cp.id.clone());
                new_cp_burst = Some([cp.pos[0], cp.pos[1] + 0.6, cp.pos[2]]);
                break;
            }
        }
        if let Some(bp) = new_cp_burst {
            self.spawn_burst(bp, [0.30, 0.98, 0.58, 1.0], 8);
        }

        // Hazards
        if self.invuln_secs <= 0.0 {
            for (i, h) in self.doc.hazards.iter().enumerate() {
                if let Some(&hpos) = self.hazard_positions.get(i) {
                    if dist3(hero_center, hpos) <= h.radius + 0.35 {
                        self.hp = (self.hp - h.damage.max(1)).max(0);
                        self.invuln_secs = 1.1;
                        ev.damaged = true;
                        self.spawn_burst(hero_center, [1.0, 0.28, 0.22, 1.0], 10);
                        if self.hp == 0 {
                            self.outcome = Gameplay3dOutcome::GameOver;
                            ev.lost = true;
                        }
                        break;
                    }
                }
            }
        }

        // Goal Beacon
        if self.outcome == Gameplay3dOutcome::Playing && self.portal_unlocked() {
            if let Some(goal) = &self.doc.goal_beacon {
                let d_xz = ((player_pos[0] - goal.pos[0]).powi(2)
                    + (player_pos[2] - goal.pos[2]).powi(2))
                .sqrt();
                if d_xz <= goal.radius + 0.4 && (player_pos[1] - goal.pos[1]).abs() <= 2.4 {
                    self.outcome = Gameplay3dOutcome::Victory;
                    self.score += 500;
                    ev.won = true;
                    self.spawn_burst(
                        [goal.pos[0], goal.pos[1] + 1.2, goal.pos[2]],
                        [0.35, 1.0, 0.68, 1.0],
                        16,
                    );
                }
            }
        }

        ev
    }

    fn spawn_burst(&mut self, origin: [f32; 3], color: [f32; 4], count: usize) {
        let n = count.max(1);
        for i in 0..n {
            let ang = (i as f32 / n as f32) * std::f32::consts::TAU;
            let spd = 2.2 + (i % 3) as f32 * 0.85;
            self.bursts.push(Gameplay3dBurstDot {
                pos: origin,
                vel: [ang.cos() * spd, 2.4 + (i % 2) as f32 * 1.1, ang.sin() * spd],
                color,
                age: 0.0,
                max_age: 0.55,
            });
        }
    }

    pub fn hud_summary(&self) -> String {
        let total = self.doc.collectibles.len();
        let got = self.collected_ids.len();
        match self.outcome {
            Gameplay3dOutcome::Playing => {
                let goal_hint = if self.portal_unlocked() {
                    "Beacon UNLOCKED! Enter the Sky Beacon!"
                } else {
                    "Collect all crystals to unlock Beacon"
                };
                format!(
                    "{} | HP {}/{} | Relics {}/{} | Score {} | {}",
                    self.doc.title, self.hp, self.doc.max_hp, got, total, self.score, goal_hint
                )
            }
            Gameplay3dOutcome::Victory => format!(
                "{} | HP {}/{} | Relics {}/{} | Score {} | VICTORY! Press R to Restart",
                self.doc.title, self.hp, self.doc.max_hp, got, total, self.score
            ),
            Gameplay3dOutcome::GameOver => format!(
                "{} | HP 0/{} | Relics {}/{} | Score {} | GAME OVER! Press R to Restart",
                self.doc.title, self.doc.max_hp, got, total, self.score
            ),
        }
    }

    pub fn outcome_banner(&self) -> Option<String> {
        match self.outcome {
            Gameplay3dOutcome::Playing => None,
            Gameplay3dOutcome::Victory => Some(format!(
                "VICTORY!  Score {} · Relics {}/{} · Press R to Restart",
                self.score,
                self.collected_ids.len(),
                self.doc.collectibles.len()
            )),
            Gameplay3dOutcome::GameOver => Some(format!(
                "GAME OVER  Score {} · Relics {}/{} · Press R to Restart",
                self.score,
                self.collected_ids.len(),
                self.doc.collectibles.len()
            )),
        }
    }

    pub fn dynamic_visuals(&self) -> Vec<DynamicVisual3d> {
        let mut visuals = Vec::new();
        let t = self.elapsed_secs;

        // Collectibles: rotating hovering glowing crystal diamond + halo ring
        for (idx, c) in self.doc.collectibles.iter().enumerate() {
            if self.collected_ids.contains(&c.id) {
                continue;
            }
            let phase = t * 2.6 + idx as f32 * 1.1;
            let bob_y = phase.sin() * 0.14;
            let (col, emi) = match c.kind {
                Collectible3dKind::Crystal => ([0.30, 0.92, 1.0, 1.0], [0.22, 0.78, 0.95]),
                Collectible3dKind::Relic => ([1.0, 0.84, 0.28, 1.0], [0.85, 0.62, 0.12]),
                Collectible3dKind::Key => ([0.45, 0.98, 0.68, 1.0], [0.20, 0.85, 0.45]),
                Collectible3dKind::EnergyOrb => ([0.88, 0.54, 1.0, 1.0], [0.70, 0.28, 0.95]),
            };
            visuals.push(DynamicVisual3d {
                kind: DynamicPrimitiveKind::Box,
                position: [c.pos[0], c.pos[1] + bob_y, c.pos[2]],
                rotation: [0.65, phase * 0.9, 0.65],
                scale: [0.48, 0.68, 0.48],
                color: col,
                emissive: emi,
                metallic: 0.35,
                roughness: 0.18,
            });
            visuals.push(DynamicVisual3d {
                kind: DynamicPrimitiveKind::Torus,
                position: [c.pos[0], c.pos[1] - 0.35, c.pos[2]],
                rotation: [std::f32::consts::FRAC_PI_2, 0.0, phase],
                scale: [0.85, 0.85, 0.85],
                color: [col[0], col[1], col[2], 0.85],
                emissive: [emi[0] * 0.6, emi[1] * 0.6, emi[2] * 0.6],
                metallic: 0.1,
                roughness: 0.3,
            });
        }

        // Checkpoints
        for cp in &self.doc.checkpoints {
            let active = self.activated_checkpoints.contains(&cp.id);
            let (col, emi) = if active {
                ([0.28, 0.96, 0.58, 1.0], [0.18, 0.82, 0.42])
            } else {
                ([0.52, 0.58, 0.72, 1.0], [0.12, 0.15, 0.22])
            };
            visuals.push(DynamicVisual3d {
                kind: DynamicPrimitiveKind::Torus,
                position: [cp.pos[0], cp.pos[1] + 0.06, cp.pos[2]],
                rotation: [std::f32::consts::FRAC_PI_2, 0.0, t * 0.7],
                scale: [1.35, 1.35, 0.55],
                color: col,
                emissive: emi,
                metallic: 0.25,
                roughness: 0.35,
            });
        }

        // Patrolling Hazards
        for (i, pos) in self.hazard_positions.iter().enumerate() {
            let pulse = (t * 5.0 + i as f32).sin() * 0.08 + 1.0;
            visuals.push(DynamicVisual3d {
                kind: DynamicPrimitiveKind::Sphere,
                position: *pos,
                rotation: [0.0, t * 2.0, 0.0],
                scale: [0.78 * pulse, 0.78 * pulse, 0.78 * pulse],
                color: [0.98, 0.24, 0.22, 1.0],
                emissive: [0.85, 0.18, 0.12],
                metallic: 0.3,
                roughness: 0.25,
            });
            visuals.push(DynamicVisual3d {
                kind: DynamicPrimitiveKind::Torus,
                position: *pos,
                rotation: [0.45, t * 3.2, 0.3],
                scale: [1.15, 1.15, 1.15],
                color: [1.0, 0.48, 0.20, 0.9],
                emissive: [0.75, 0.28, 0.08],
                metallic: 0.2,
                roughness: 0.3,
            });
        }

        // Goal Beacon
        if let Some(goal) = &self.doc.goal_beacon {
            let unlocked = self.portal_unlocked();
            let won = self.outcome == Gameplay3dOutcome::Victory;
            let (col, emi, beam_h) = if won {
                ([0.32, 1.0, 0.68, 1.0], [0.28, 0.98, 0.58], 4.8)
            } else if unlocked {
                ([0.35, 0.96, 0.75, 1.0], [0.20, 0.88, 0.62], 3.8)
            } else {
                ([0.96, 0.62, 0.24, 1.0], [0.55, 0.32, 0.10], 2.0)
            };
            // Pedestal ring
            visuals.push(DynamicVisual3d {
                kind: DynamicPrimitiveKind::Torus,
                position: [goal.pos[0], goal.pos[1] + 0.14, goal.pos[2]],
                rotation: [std::f32::consts::FRAC_PI_2, 0.0, t * 1.4],
                scale: [1.9, 1.9, 0.8],
                color: col,
                emissive: emi,
                metallic: 0.4,
                roughness: 0.2,
            });
            // Glowing beacon pillar / light beam
            visuals.push(DynamicVisual3d {
                kind: DynamicPrimitiveKind::Cylinder,
                position: [goal.pos[0], goal.pos[1] + beam_h * 0.5, goal.pos[2]],
                rotation: [0.0, t * 1.8, 0.0],
                scale: [0.72, beam_h, 0.72],
                color: [col[0], col[1], col[2], if unlocked { 0.85 } else { 0.65 }],
                emissive: emi,
                metallic: 0.2,
                roughness: 0.15,
            });
            // Floating crown crystal above beacon
            visuals.push(DynamicVisual3d {
                kind: DynamicPrimitiveKind::Box,
                position: [
                    goal.pos[0],
                    goal.pos[1] + beam_h + 0.55 + (t * 2.5).sin() * 0.15,
                    goal.pos[2],
                ],
                rotation: [0.7, t * 2.2, 0.7],
                scale: [0.62, 0.62, 0.62],
                color: [0.98, 0.96, 0.75, 1.0],
                emissive: emi,
                metallic: 0.5,
                roughness: 0.15,
            });
        }

        // Particle burst dots
        for b in &self.bursts {
            let life = (1.0 - b.age / b.max_age.max(0.01)).clamp(0.1, 1.0);
            let s = 0.22 * life;
            visuals.push(DynamicVisual3d {
                kind: DynamicPrimitiveKind::Box,
                position: b.pos,
                rotation: [b.age * 4.0, b.age * 5.0, 0.0],
                scale: [s, s, s],
                color: [b.color[0], b.color[1], b.color[2], b.color[3] * life],
                emissive: [
                    b.color[0] * 0.85 * life,
                    b.color[1] * 0.85 * life,
                    b.color[2] * 0.85 * life,
                ],
                metallic: 0.1,
                roughness: 0.3,
            });
        }

        visuals
    }

    pub fn dynamic_beacon_light(&self) -> Option<([f32; 3], [f32; 3], f32)> {
        let goal = self.doc.goal_beacon.as_ref()?;
        let unlocked = self.portal_unlocked();
        let won = self.outcome == Gameplay3dOutcome::Victory;
        let pulse = 0.85 + 0.15 * (self.elapsed_secs * 4.0).sin();
        let (rgb, energy) = if won {
            ([0.35, 1.0, 0.72], 6.5 * pulse)
        } else if unlocked {
            ([0.30, 0.95, 0.78], 4.8 * pulse)
        } else {
            ([1.0, 0.62, 0.25], 2.4 * pulse)
        };
        Some(([goal.pos[0], goal.pos[1] + 2.2, goal.pos[2]], rgb, energy))
    }
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skybeacon_gameplay3d_pickups_checkpoint_damage_victory_and_reset() {
        let mut gp = Gameplay3dRuntime::from_doc(ForgeGameplay3dDoc::skybeacon_preset());
        assert_eq!(gp.outcome, Gameplay3dOutcome::Playing);
        assert_eq!(gp.hp, 3);
        assert!(!gp.portal_unlocked());

        // Goal stays locked until all 3 crystals are picked up
        let early = gp.step(0.016, [0.0, 0.05, -4.6]);
        assert!(!early.won);
        assert_eq!(gp.outcome, Gameplay3dOutcome::Playing);

        // Pick up crystal_entry, activate cp_bridge, pick up crystal_platform & crystal_terrace
        assert_eq!(
            gp.step(0.016, [0.0, 0.05, 1.8]).picked_up,
            vec!["crystal_entry"]
        );
        let cp_ev = gp.step(0.016, [0.0, 1.0, -1.6]);
        assert_eq!(cp_ev.checkpoint_activated.as_deref(), Some("cp_bridge"));
        assert!(cp_ev.picked_up.contains(&"crystal_platform".to_string()));
        assert!(!gp.portal_unlocked());

        // Test patrol hazard collision + invulnerability window
        let hpos = gp.hazard_positions[0];
        let hit1 = gp.step(0.016, [hpos[0], hpos[1] - 0.5, hpos[2]]);
        assert!(hit1.damaged);
        assert_eq!(gp.hp, 2);
        assert!(gp.invuln_secs > 0.0);
        let hit2 = gp.step(0.016, [hpos[0], hpos[1] - 0.5, hpos[2]]);
        assert!(!hit2.damaged);

        // Collect 3rd crystal -> unlocks Sky Beacon -> win at goal_beacon
        assert_eq!(
            gp.step(0.016, [2.2, 0.05, -2.0]).picked_up,
            vec!["crystal_terrace"]
        );
        assert!(gp.portal_unlocked());
        let win = gp.step(0.016, [0.0, 0.05, -4.6]);
        assert!(win.won);
        assert_eq!(gp.outcome, Gameplay3dOutcome::Victory);
        assert_eq!(gp.score, 1500);
        assert!(!gp.dynamic_visuals().is_empty());
        assert!(gp.hud_summary().contains("VICTORY!"));

        gp.reset();
        assert_eq!(gp.outcome, Gameplay3dOutcome::Playing);
        assert_eq!(gp.hp, 3);
        assert_eq!(gp.score, 0);
        assert!(gp.collected_ids.is_empty());
    }
}
