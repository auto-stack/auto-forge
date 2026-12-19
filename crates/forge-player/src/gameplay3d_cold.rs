//! PLAN-042: Zero-`forge-*` cold 3D physics, third-person follow camera,
//! gameplay loop (crystals, patrol hazards, checkpoints, Sky Beacon, R reset),
//! dynamic primitive batch injection, and sky/fog atmosphere overrides.

use crate::glb_loader;
use agp::render3d::lighting_env::{
    BlendMode, DirLightDef, FogDef, HemisphereLightDef, InstancedLitBatch, InstancedLitItem,
    LightingEnvFrame, MaterialMaps, PointLightDef, SkyDef,
};
use agp::render3d::pipeline::MeshStore;
use agp::render3d::procedural::{generate_primitive, PrimitiveKind, PrimitiveSpec};
use agp::render3d::{Camera3d, Projection};
use agp::renderer::device::GpuDevice;
use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[path = "play3d_clock.rs"]
mod play3d_clock;
use play3d_clock::Play3dClock;
pub use play3d_clock::FIXED_DT as COLD_FIXED_PLAY3D_DT;
pub const COLD_GAMEPLAY3D_SCHEMA: &str = "forge.gameplay3d.v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ColdDynamicPrimKind {
    Box,
    Sphere,
    Cylinder,
    Capsule,
    Torus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColdDynamicVisual3d {
    pub kind: ColdDynamicPrimKind,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
    pub color: [f32; 4],
    pub emissive: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColdColliderBox3d {
    pub name: String,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub is_solid: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColdPlayer3dConfig {
    pub spawn_pos: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub move_speed: f32,
    pub jump_speed: f32,
    pub gravity: f32,
    pub step_height: f32,
    pub coyote_secs: f32,
    pub fall_y_limit: f32,
}

impl Default for ColdPlayer3dConfig {
    fn default() -> Self {
        Self {
            spawn_pos: [0.0, 0.02, 3.2],
            radius: 0.38,
            height: 1.5,
            move_speed: 6.0,
            jump_speed: 8.2,
            gravity: 22.0,
            step_height: 0.42,
            coyote_secs: 0.12,
            fall_y_limit: -10.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ColdPlay3dWorld {
    pub config: ColdPlayer3dConfig,
    pub colliders: Vec<ColdColliderBox3d>,
    pub pos: [f32; 3],
    pub velocity: [f32; 3],
    pub facing_yaw: f32,
    pub grounded: bool,
    pub on_wall: bool,
    pub steps_total: u64,
    pub camera_yaw: f32,
    pub camera_pitch: f32,
    pub camera_distance: f32,
    pub camera_target: [f32; 3],
    pub camera_eye: [f32; 3],
    coyote_timer: f32,
    clock: Play3dClock,
    walk_phase: f32,
}

impl ColdPlay3dWorld {
    pub fn new(config: ColdPlayer3dConfig, colliders: Vec<ColdColliderBox3d>) -> Self {
        let mut world = Self {
            pos: config.spawn_pos,
            config,
            colliders,
            velocity: [0.0, 0.0, 0.0],
            facing_yaw: std::f32::consts::PI,
            grounded: false,
            on_wall: false,
            steps_total: 0,
            camera_yaw: 0.0,
            camera_pitch: 0.42,
            camera_distance: 8.5,
            camera_target: [0.0, 1.15, 0.0],
            camera_eye: [0.0, 4.4, 8.5],
            coyote_timer: 0.0,
            clock: Play3dClock::default(),
            walk_phase: 0.0,
        };
        world.grounded = world.check_grounded_probe();
        world.snap_camera_to_player();
        world
    }

    pub fn reset(&mut self) {
        self.clock = Play3dClock::default();
        self.steps_total = 0;
        self.respawn_at(self.config.spawn_pos);
    }

    // A fall only resets the character. Keep the original spawn and unspent frame time.
    fn respawn_at(&mut self, pos: [f32; 3]) {
        self.pos = pos;
        self.facing_yaw = std::f32::consts::PI;
        self.velocity = [0.0, 0.0, 0.0];
        self.grounded = self.check_grounded_probe();
        self.on_wall = false;
        self.coyote_timer = 0.0;
        self.walk_phase = 0.0;
        self.snap_camera_to_player();
    }

    pub fn orbit_camera(&mut self, delta_yaw: f32, delta_pitch: f32) {
        self.camera_yaw += delta_yaw;
        self.camera_pitch = (self.camera_pitch + delta_pitch).clamp(0.12, 1.32);
        self.update_camera_follow(1.0);
    }

    pub fn camera_eye_target(&self) -> ([f32; 3], [f32; 3]) {
        (self.camera_eye, self.camera_target)
    }

    pub fn step_fixed(
        &mut self,
        dt: f32,
        move_input: [f32; 2],
        jump_pressed: bool,
        gp: &mut ColdGameplay3dRuntime,
    ) -> ColdGameplay3dStepEvents {
        let mut events = ColdGameplay3dStepEvents::default();
        for _ in 0..self.clock.advance(dt, jump_pressed) {
            if gp.outcome != ColdGameplay3dOutcome::Playing {
                gp.step(COLD_FIXED_PLAY3D_DT, self.pos);
                continue;
            }
            self.step_one_tick(
                COLD_FIXED_PLAY3D_DT,
                move_input,
                jump_pressed,
                gp.active_checkpoint,
            );
            self.steps_total += 1;
            self.update_camera_follow(0.18);
            let ev = gp.step(COLD_FIXED_PLAY3D_DT, self.pos);
            events.picked_up.extend(ev.picked_up);
            events.damaged |= ev.damaged;
            events.won |= ev.won;
            events.lost |= ev.lost;
            events.checkpoint_activated = ev.checkpoint_activated.or(events.checkpoint_activated);
        }
        events
    }

    pub fn hero_visuals(&self) -> Vec<ColdDynamicVisual3d> {
        let r = self.config.radius;
        let h = self.config.height;
        let bob = if self.grounded {
            self.walk_phase.sin().abs() * 0.06
        } else {
            0.05
        };
        let ground_y = self.highest_floor_under_feet().unwrap_or(self.pos[1]);
        let shadow_scale = (1.0 - (self.pos[1] - ground_y).max(0.0) * 0.14).clamp(0.45, 1.0);

        let fwd_x = self.facing_yaw.sin();
        let fwd_z = self.facing_yaw.cos();
        let torso_y = self.pos[1] + h * 0.42 + bob;
        let head_y = self.pos[1] + h * 0.84 + bob;
        let visor_dist = r * 0.82;

        vec![
            ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Cylinder,
                position: [self.pos[0], ground_y + 0.02, self.pos[2]],
                rotation: [0.0, 0.0, 0.0],
                scale: [r * 2.1 * shadow_scale, 0.03, r * 2.1 * shadow_scale],
                color: [0.04, 0.05, 0.08, 0.85],
                emissive: [0.0, 0.0, 0.0],
                metallic: 0.0,
                roughness: 0.95,
            },
            ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Capsule,
                position: [self.pos[0], torso_y, self.pos[2]],
                rotation: [0.0, self.facing_yaw, 0.0],
                scale: [r * 1.9, h * 0.52, r * 1.6],
                color: [0.16, 0.72, 0.88, 1.0],
                emissive: [0.04, 0.22, 0.30],
                metallic: 0.22,
                roughness: 0.38,
            },
            ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Sphere,
                position: [self.pos[0], head_y, self.pos[2]],
                rotation: [0.0, self.facing_yaw, 0.0],
                scale: [r * 1.28, r * 1.28, r * 1.28],
                color: [0.94, 0.96, 1.0, 1.0],
                emissive: [0.10, 0.14, 0.20],
                metallic: 0.1,
                roughness: 0.3,
            },
            ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Box,
                position: [
                    self.pos[0] + fwd_x * visor_dist,
                    head_y + 0.02,
                    self.pos[2] + fwd_z * visor_dist,
                ],
                rotation: [0.0, self.facing_yaw, 0.0],
                scale: [r * 0.92, r * 0.36, r * 0.42],
                color: [0.98, 0.78, 0.20, 1.0],
                emissive: [0.75, 0.52, 0.10],
                metallic: 0.2,
                roughness: 0.25,
            },
        ]
    }

    fn snap_camera_to_player(&mut self) {
        self.camera_target = [self.pos[0], self.pos[1] + 1.15, self.pos[2]];
        let offset = self.camera_offset_vec();
        self.camera_eye = (Vec3::from_array(self.camera_target) + offset).to_array();
    }

    fn update_camera_follow(&mut self, alpha: f32) {
        let desired_target = Vec3::new(self.pos[0], self.pos[1] + 1.15, self.pos[2]);
        let desired_eye = desired_target + self.camera_offset_vec();
        let cur_target = Vec3::from_array(self.camera_target);
        let cur_eye = Vec3::from_array(self.camera_eye);
        self.camera_target = cur_target.lerp(desired_target, alpha).to_array();
        self.camera_eye = cur_eye.lerp(desired_eye, alpha).to_array();
    }

    fn camera_offset_vec(&self) -> Vec3 {
        let cp = self.camera_pitch.cos();
        Vec3::new(
            self.camera_distance * cp * self.camera_yaw.sin(),
            self.camera_distance * self.camera_pitch.sin(),
            self.camera_distance * cp * self.camera_yaw.cos(),
        )
    }

    fn check_grounded_probe(&self) -> bool {
        let r = self.config.radius;
        let eps = 0.04;
        self.colliders.iter().any(|c| {
            c.is_solid
                && self.pos[0] + r > c.min[0] + 0.005
                && self.pos[0] - r < c.max[0] - 0.005
                && self.pos[2] + r > c.min[2] + 0.005
                && self.pos[2] - r < c.max[2] - 0.005
                && (self.pos[1] - c.max[1]).abs() <= eps
        })
    }

    fn highest_floor_under_feet(&self) -> Option<f32> {
        let r = self.config.radius;
        let mut best: Option<f32> = None;
        for c in &self.colliders {
            if !c.is_solid {
                continue;
            }
            if self.pos[0] + r > c.min[0]
                && self.pos[0] - r < c.max[0]
                && self.pos[2] + r > c.min[2]
                && self.pos[2] - r < c.max[2]
                && c.max[1] <= self.pos[1] + 0.08
            {
                best = Some(best.map_or(c.max[1], |b| b.max(c.max[1])));
            }
        }
        best
    }

    fn blocked_at_height(&self, foot_y: f32) -> bool {
        let r = self.config.radius;
        let h = self.config.height;
        self.colliders.iter().any(|c| {
            c.is_solid
                && aabb_overlap(
                    [self.pos[0] - r, foot_y + 0.02, self.pos[2] - r],
                    [self.pos[0] + r, foot_y + h, self.pos[2] + r],
                    c.min,
                    c.max,
                )
        })
    }

    fn step_one_tick(
        &mut self,
        dt: f32,
        move_input: [f32; 2],
        jump_pressed: bool,
        respawn_pos: [f32; 3],
    ) {
        let mut in_len = (move_input[0] * move_input[0] + move_input[1] * move_input[1]).sqrt();
        let (mx, my) = if in_len > 1e-4 {
            if in_len < 1.0 {
                in_len = 1.0;
            }
            (move_input[0] / in_len, move_input[1] / in_len)
        } else {
            (0.0, 0.0)
        };

        let forward_x = -self.camera_yaw.sin();
        let forward_z = -self.camera_yaw.cos();
        let right_x = self.camera_yaw.cos();
        let right_z = -self.camera_yaw.sin();

        let wish_x = right_x * mx + forward_x * my;
        let wish_z = right_z * mx + forward_z * my;
        let wish_len = (wish_x * wish_x + wish_z * wish_z).sqrt();
        if wish_len > 1e-4 {
            self.velocity[0] = (wish_x / wish_len) * self.config.move_speed;
            self.velocity[2] = (wish_z / wish_len) * self.config.move_speed;
            self.facing_yaw = (wish_x / wish_len).atan2(wish_z / wish_len);
            self.walk_phase += dt * 11.0;
        } else {
            self.velocity[0] = 0.0;
            self.velocity[2] = 0.0;
        }

        if self.grounded {
            self.coyote_timer = self.config.coyote_secs;
        } else {
            self.coyote_timer = (self.coyote_timer - dt).max(0.0);
        }

        let jump_trigger = self.clock.take_jump();
        if (jump_trigger || (jump_pressed && self.grounded)) && self.coyote_timer > 0.0 {
            self.velocity[1] = self.config.jump_speed;
            self.grounded = false;
            self.coyote_timer = 0.0;
        }

        self.velocity[1] = (self.velocity[1] - self.config.gravity * dt).max(-30.0);

        let r = self.config.radius;
        let h = self.config.height;
        let mut hit_x = false;
        let mut hit_z = false;

        self.pos[0] += self.velocity[0] * dt;
        for c in &self.colliders {
            if !c.is_solid {
                continue;
            }
            if aabb_overlap(
                [self.pos[0] - r, self.pos[1], self.pos[2] - r],
                [self.pos[0] + r, self.pos[1] + h, self.pos[2] + r],
                c.min,
                c.max,
            ) {
                let step_delta = c.max[1] - self.pos[1];
                if self.grounded
                    && step_delta > 0.0
                    && step_delta <= self.config.step_height
                    && !self.blocked_at_height(c.max[1])
                {
                    self.pos[1] = c.max[1];
                } else {
                    if self.velocity[0] > 0.0 {
                        self.pos[0] = c.min[0] - r - 1e-4;
                    } else if self.velocity[0] < 0.0 {
                        self.pos[0] = c.max[0] + r + 1e-4;
                    }
                    self.velocity[0] = 0.0;
                    hit_x = true;
                }
            }
        }

        self.pos[2] += self.velocity[2] * dt;
        for c in &self.colliders {
            if !c.is_solid {
                continue;
            }
            if aabb_overlap(
                [self.pos[0] - r, self.pos[1], self.pos[2] - r],
                [self.pos[0] + r, self.pos[1] + h, self.pos[2] + r],
                c.min,
                c.max,
            ) {
                let step_delta = c.max[1] - self.pos[1];
                if self.grounded
                    && step_delta > 0.0
                    && step_delta <= self.config.step_height
                    && !self.blocked_at_height(c.max[1])
                {
                    self.pos[1] = c.max[1];
                } else {
                    if self.velocity[2] > 0.0 {
                        self.pos[2] = c.min[2] - r - 1e-4;
                    } else if self.velocity[2] < 0.0 {
                        self.pos[2] = c.max[2] + r + 1e-4;
                    }
                    self.velocity[2] = 0.0;
                    hit_z = true;
                }
            }
        }

        self.on_wall = hit_x || hit_z;

        self.pos[1] += self.velocity[1] * dt;
        let mut landed_now = false;
        for c in &self.colliders {
            if !c.is_solid {
                continue;
            }
            if aabb_overlap(
                [self.pos[0] - r, self.pos[1], self.pos[2] - r],
                [self.pos[0] + r, self.pos[1] + h, self.pos[2] + r],
                c.min,
                c.max,
            ) {
                if self.velocity[1] <= 0.0 {
                    self.pos[1] = c.max[1];
                    self.velocity[1] = 0.0;
                    landed_now = true;
                } else {
                    self.pos[1] = c.min[1] - h - 1e-4;
                    self.velocity[1] = 0.0;
                }
            }
        }
        self.grounded = landed_now || self.check_grounded_probe();

        if self.pos[1] < self.config.fall_y_limit {
            self.respawn_at(respawn_pos);
        }
    }
}

#[cfg(test)]
mod replay_tests {
    use super::{
        ColdColliderBox3d as Collider, ColdGameplay3dDoc as Doc, ColdGameplay3dRuntime as Game,
        ColdGameplay3dStepEvents, ColdPlay3dWorld as World, ColdPlayer3dConfig as Config,
    };

    fn advance(
        w: &mut World,
        gp: &mut Game,
        dt: f32,
        direction: [f32; 2],
        jump: bool,
    ) -> ColdGameplay3dStepEvents {
        w.step_fixed(dt, direction, jump, gp)
    }

    include!("play3d_replay_tests.rs");
}

fn aabb_overlap(a_min: [f32; 3], a_max: [f32; 3], b_min: [f32; 3], b_max: [f32; 3]) -> bool {
    a_min[0] < b_max[0]
        && a_max[0] > b_min[0]
        && a_min[1] < b_max[1]
        && a_max[1] > b_min[1]
        && a_min[2] < b_max[2]
        && a_max[2] > b_min[2]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColdAtmosphere3dPreset {
    Day,
    #[default]
    Dusk,
    Night,
}

impl ColdAtmosphere3dPreset {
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
                [0.54, 0.78, 1.0],
                [0.26, 0.24, 0.20],
                0.95,
                [0.45, 0.78, 0.42],
                [1.0, 0.96, 0.88],
                2.3,
                3.2,
                1.4,
                0.85,
                [0.62, 0.76, 0.92],
                0.008,
            ),
            Self::Dusk => (
                [0.45, 0.56, 0.85],
                [0.22, 0.16, 0.14],
                0.85,
                [0.45, 0.42, 0.55],
                [1.0, 0.72, 0.42],
                1.9,
                5.5,
                2.2,
                0.65,
                [0.48, 0.42, 0.54],
                0.014,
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
pub enum ColdCollectible3dKind {
    Crystal,
    Relic,
    Key,
    EnergyOrb,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColdCollectible3dDef {
    pub id: String,
    pub kind: ColdCollectible3dKind,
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
pub struct ColdHazardPatrol3dDef {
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
pub struct ColdCheckpoint3dDef {
    pub id: String,
    pub pos: [f32; 3],
    #[serde(default = "default_checkpoint_radius")]
    pub radius: f32,
}

fn default_checkpoint_radius() -> f32 {
    1.25
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColdGoalBeacon3dDef {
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
pub struct ColdGameplay3dDoc {
    pub schema: String,
    pub title: String,
    pub objective: String,
    #[serde(default = "default_max_hp")]
    pub max_hp: i32,
    #[serde(default = "default_spawn_pos")]
    pub spawn_pos: [f32; 3],
    #[serde(default)]
    pub atmosphere: ColdAtmosphere3dPreset,
    #[serde(default)]
    pub collectibles: Vec<ColdCollectible3dDef>,
    #[serde(default)]
    pub hazards: Vec<ColdHazardPatrol3dDef>,
    #[serde(default)]
    pub checkpoints: Vec<ColdCheckpoint3dDef>,
    #[serde(default)]
    pub goal_beacon: Option<ColdGoalBeacon3dDef>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColdGameplay3dOutcome {
    Playing,
    Victory,
    GameOver,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColdBurstDot {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub color: [f32; 4],
    pub age: f32,
    pub max_age: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColdGameplay3dStepEvents {
    pub picked_up: Vec<String>,
    pub checkpoint_activated: Option<String>,
    pub damaged: bool,
    pub won: bool,
    pub lost: bool,
}

#[derive(Clone, Debug)]
pub struct ColdGameplay3dRuntime {
    pub doc: ColdGameplay3dDoc,
    pub hp: i32,
    pub score: i32,
    pub collected_ids: BTreeSet<String>,
    pub activated_checkpoints: BTreeSet<String>,
    pub active_checkpoint: [f32; 3],
    pub hazard_positions: Vec<[f32; 3]>,
    pub hazard_dirs: Vec<f32>,
    pub invuln_secs: f32,
    pub elapsed_secs: f32,
    pub outcome: ColdGameplay3dOutcome,
    pub bursts: Vec<ColdBurstDot>,
}

impl ColdGameplay3dRuntime {
    pub fn from_doc(doc: ColdGameplay3dDoc) -> Self {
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
            outcome: ColdGameplay3dOutcome::Playing,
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
        self.outcome = ColdGameplay3dOutcome::Playing;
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

    pub fn step(&mut self, dt: f32, player_pos: [f32; 3]) -> ColdGameplay3dStepEvents {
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

        let mut ev = ColdGameplay3dStepEvents::default();
        if self.outcome != ColdGameplay3dOutcome::Playing {
            return ev;
        }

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

        if self.invuln_secs <= 0.0 {
            for (i, h) in self.doc.hazards.iter().enumerate() {
                if let Some(&hpos) = self.hazard_positions.get(i) {
                    if dist3(hero_center, hpos) <= h.radius + 0.35 {
                        self.hp = (self.hp - h.damage.max(1)).max(0);
                        self.invuln_secs = 1.1;
                        ev.damaged = true;
                        self.spawn_burst(hero_center, [1.0, 0.28, 0.22, 1.0], 10);
                        if self.hp == 0 {
                            self.outcome = ColdGameplay3dOutcome::GameOver;
                            ev.lost = true;
                        }
                        break;
                    }
                }
            }
        }

        if self.outcome == ColdGameplay3dOutcome::Playing && self.portal_unlocked() {
            if let Some(goal) = &self.doc.goal_beacon {
                let d_xz = ((player_pos[0] - goal.pos[0]).powi(2)
                    + (player_pos[2] - goal.pos[2]).powi(2))
                .sqrt();
                if d_xz <= goal.radius + 0.4 && (player_pos[1] - goal.pos[1]).abs() <= 2.4 {
                    self.outcome = ColdGameplay3dOutcome::Victory;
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
            self.bursts.push(ColdBurstDot {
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
            ColdGameplay3dOutcome::Playing => {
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
            ColdGameplay3dOutcome::Victory => format!(
                "{} | HP {}/{} | Relics {}/{} | Score {} | VICTORY! Press R to Restart",
                self.doc.title, self.hp, self.doc.max_hp, got, total, self.score
            ),
            ColdGameplay3dOutcome::GameOver => format!(
                "{} | HP 0/{} | Relics {}/{} | Score {} | GAME OVER! Press R to Restart",
                self.doc.title, self.doc.max_hp, got, total, self.score
            ),
        }
    }

    pub fn outcome_banner(&self) -> Option<(String, bool)> {
        match self.outcome {
            ColdGameplay3dOutcome::Playing => None,
            ColdGameplay3dOutcome::Victory => Some((
                format!(
                    "VICTORY!  Score {} · Relics {}/{} · Press R to Restart",
                    self.score,
                    self.collected_ids.len(),
                    self.doc.collectibles.len()
                ),
                true,
            )),
            ColdGameplay3dOutcome::GameOver => Some((
                format!(
                    "GAME OVER  Score {} · Relics {}/{} · Press R to Restart",
                    self.score,
                    self.collected_ids.len(),
                    self.doc.collectibles.len()
                ),
                false,
            )),
        }
    }

    pub fn dynamic_visuals(&self) -> Vec<ColdDynamicVisual3d> {
        let mut visuals = Vec::new();
        let t = self.elapsed_secs;

        for (idx, c) in self.doc.collectibles.iter().enumerate() {
            if self.collected_ids.contains(&c.id) {
                continue;
            }
            let phase = t * 2.6 + idx as f32 * 1.1;
            let bob_y = phase.sin() * 0.14;
            let (col, emi) = match c.kind {
                ColdCollectible3dKind::Crystal => ([0.30, 0.92, 1.0, 1.0], [0.22, 0.78, 0.95]),
                ColdCollectible3dKind::Relic => ([1.0, 0.84, 0.28, 1.0], [0.85, 0.62, 0.12]),
                ColdCollectible3dKind::Key => ([0.45, 0.98, 0.68, 1.0], [0.20, 0.85, 0.45]),
                ColdCollectible3dKind::EnergyOrb => ([0.88, 0.54, 1.0, 1.0], [0.70, 0.28, 0.95]),
            };
            visuals.push(ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Box,
                position: [c.pos[0], c.pos[1] + bob_y, c.pos[2]],
                rotation: [0.65, phase * 0.9, 0.65],
                scale: [0.48, 0.68, 0.48],
                color: col,
                emissive: emi,
                metallic: 0.35,
                roughness: 0.18,
            });
            visuals.push(ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Torus,
                position: [c.pos[0], c.pos[1] - 0.35, c.pos[2]],
                rotation: [std::f32::consts::FRAC_PI_2, 0.0, phase],
                scale: [0.85, 0.85, 0.85],
                color: [col[0], col[1], col[2], 0.85],
                emissive: [emi[0] * 0.6, emi[1] * 0.6, emi[2] * 0.6],
                metallic: 0.1,
                roughness: 0.3,
            });
        }

        for cp in &self.doc.checkpoints {
            let active = self.activated_checkpoints.contains(&cp.id);
            let (col, emi) = if active {
                ([0.28, 0.96, 0.58, 1.0], [0.18, 0.82, 0.42])
            } else {
                ([0.52, 0.58, 0.72, 1.0], [0.12, 0.15, 0.22])
            };
            visuals.push(ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Torus,
                position: [cp.pos[0], cp.pos[1] + 0.06, cp.pos[2]],
                rotation: [std::f32::consts::FRAC_PI_2, 0.0, t * 0.7],
                scale: [1.35, 1.35, 0.55],
                color: col,
                emissive: emi,
                metallic: 0.25,
                roughness: 0.35,
            });
        }

        for (i, pos) in self.hazard_positions.iter().enumerate() {
            let pulse = (t * 5.0 + i as f32).sin() * 0.08 + 1.0;
            visuals.push(ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Sphere,
                position: *pos,
                rotation: [0.0, t * 2.0, 0.0],
                scale: [0.78 * pulse, 0.78 * pulse, 0.78 * pulse],
                color: [0.98, 0.24, 0.22, 1.0],
                emissive: [0.85, 0.18, 0.12],
                metallic: 0.3,
                roughness: 0.25,
            });
            visuals.push(ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Torus,
                position: *pos,
                rotation: [0.45, t * 3.2, 0.3],
                scale: [1.15, 1.15, 1.15],
                color: [1.0, 0.48, 0.20, 0.9],
                emissive: [0.75, 0.28, 0.08],
                metallic: 0.2,
                roughness: 0.3,
            });
        }

        if let Some(goal) = &self.doc.goal_beacon {
            let unlocked = self.portal_unlocked();
            let won = self.outcome == ColdGameplay3dOutcome::Victory;
            let (col, emi, beam_h) = if won {
                ([0.32, 1.0, 0.68, 1.0], [0.28, 0.98, 0.58], 4.8)
            } else if unlocked {
                ([0.35, 0.96, 0.75, 1.0], [0.20, 0.88, 0.62], 3.8)
            } else {
                ([0.96, 0.62, 0.24, 1.0], [0.55, 0.32, 0.10], 2.0)
            };
            visuals.push(ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Torus,
                position: [goal.pos[0], goal.pos[1] + 0.14, goal.pos[2]],
                rotation: [std::f32::consts::FRAC_PI_2, 0.0, t * 1.4],
                scale: [1.9, 1.9, 0.8],
                color: col,
                emissive: emi,
                metallic: 0.4,
                roughness: 0.2,
            });
            visuals.push(ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Cylinder,
                position: [goal.pos[0], goal.pos[1] + beam_h * 0.5, goal.pos[2]],
                rotation: [0.0, t * 1.8, 0.0],
                scale: [0.72, beam_h, 0.72],
                color: [col[0], col[1], col[2], if unlocked { 0.85 } else { 0.65 }],
                emissive: emi,
                metallic: 0.2,
                roughness: 0.15,
            });
            visuals.push(ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Box,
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

        for b in &self.bursts {
            let life = (1.0 - b.age / b.max_age.max(0.01)).clamp(0.1, 1.0);
            let s = 0.22 * life;
            visuals.push(ColdDynamicVisual3d {
                kind: ColdDynamicPrimKind::Box,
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
        let won = self.outcome == ColdGameplay3dOutcome::Victory;
        let pulse = 0.85 + 0.25 * (self.elapsed_secs * 3.5).sin();
        if won {
            Some((
                [goal.pos[0], goal.pos[1] + 2.8, goal.pos[2]],
                [0.35, 1.0, 0.72],
                6.5 * pulse,
            ))
        } else if unlocked {
            Some((
                [goal.pos[0], goal.pos[1] + 2.4, goal.pos[2]],
                [0.35, 0.95, 0.75],
                4.8 * pulse,
            ))
        } else {
            Some((
                [goal.pos[0], goal.pos[1] + 2.0, goal.pos[2]],
                [0.98, 0.65, 0.28],
                3.0 * pulse,
            ))
        }
    }
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub fn upload_dynamic_primitive_meshes(
    gpu: &GpuDevice,
    store: &mut MeshStore,
) -> Result<BTreeMap<ColdDynamicPrimKind, (String, String)>, String> {
    let specs = [
        (
            ColdDynamicPrimKind::Box,
            PrimitiveKind::Box {
                width: 1.0,
                height: 1.0,
                depth: 1.0,
            },
        ),
        (
            ColdDynamicPrimKind::Sphere,
            PrimitiveKind::Sphere {
                radius: 0.5,
                width_segments: 20,
                height_segments: 14,
            },
        ),
        (
            ColdDynamicPrimKind::Cylinder,
            PrimitiveKind::Cylinder {
                radius_top: 0.5,
                radius_bottom: 0.5,
                height: 1.0,
                radial_segments: 20,
            },
        ),
        (
            ColdDynamicPrimKind::Capsule,
            PrimitiveKind::Capsule {
                radius: 0.25,
                length: 0.5,
                cap_segments: 6,
                radial_segments: 16,
            },
        ),
        (
            ColdDynamicPrimKind::Torus,
            PrimitiveKind::Torus {
                radius: 0.4,
                tube: 0.1,
                radial_segments: 14,
                tubular_segments: 22,
            },
        ),
    ];
    let mut keys = BTreeMap::new();
    for (dyn_kind, prim_kind) in specs {
        let mut spec = PrimitiveSpec::new(prim_kind);
        spec.color = [1.0, 1.0, 1.0];
        let model = generate_primitive(&spec).map_err(|e| e.to_string())?;
        let key = (model.source_sha256.clone(), model.meshes[0].name.clone());
        store
            .get_or_upload_scene(gpu, &model, 0)
            .map_err(|e| e.to_string())?;
        keys.insert(dyn_kind, key);
    }
    Ok(keys)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_gameplay_frame(
    base_frame: &LightingEnvFrame,
    glb_overrides: &[glb_loader::GlbOverrideGroup],
    dynamic_keys: &BTreeMap<ColdDynamicPrimKind, (String, String)>,
    visuals: &[ColdDynamicVisual3d],
    atmosphere: ColdAtmosphere3dPreset,
    dynamic_point_light: Option<([f32; 3], [f32; 3], f32)>,
    eye: [f32; 3],
    target: [f32; 3],
    aspect: f32,
) -> Result<LightingEnvFrame, String> {
    let mut frame = base_frame.clone();
    let mut batches = if glb_overrides.is_empty() {
        frame.batches.clone()
    } else {
        glb_loader::replace_glb_batches(&frame.batches, glb_overrides)?
    };

    for vis in visuals {
        let Some(key) = dynamic_keys.get(&vis.kind) else {
            continue;
        };
        let rot = Quat::from_euler(
            EulerRot::XYZ,
            vis.rotation[0],
            vis.rotation[1],
            vis.rotation[2],
        );
        let mat = Mat4::from_scale_rotation_translation(
            Vec3::from_array(vis.scale),
            rot,
            Vec3::from_array(vis.position),
        );
        let item = InstancedLitItem::admit(
            mat,
            vis.color,
            vis.metallic,
            vis.roughness.clamp(0.05, 1.0),
            vis.emissive,
        )
        .map_err(|e| e.to_string())?;
        let mut batch =
            InstancedLitBatch::admit(key.clone(), vec![item]).map_err(|e| e.to_string())?;
        if vis.color[3] < 0.99 {
            batch = batch.with_material(true, BlendMode::Normal, MaterialMaps::default());
        }
        batches.push(batch);
    }
    frame.batches = batches;

    let (
        hemi_sky,
        hemi_ground,
        hemi_energy,
        sun_dir,
        sun_color,
        sun_energy,
        turbidity,
        rayleigh,
        sky_exposure,
        fog_color,
        fog_density,
    ) = atmosphere.atmosphere_params();
    frame.hemisphere = Some(
        HemisphereLightDef::admit(hemi_sky, hemi_ground, hemi_energy).map_err(|e| e.to_string())?,
    );
    frame.directionals =
        vec![DirLightDef::admit(sun_dir, sun_color, sun_energy).map_err(|e| e.to_string())?];
    frame.sky = Some(
        SkyDef::admit(sun_dir, turbidity, rayleigh, 0.006, 0.8, sky_exposure)
            .map_err(|e| e.to_string())?,
    );
    frame.fog = Some(
        FogDef::admit("exp2", fog_color, 8.0, 90.0, fog_density, 0.0, 20.0)
            .map_err(|e| e.to_string())?,
    );

    if let Some((pos, color, energy)) = dynamic_point_light {
        let pt = PointLightDef::admit(pos, color, energy.clamp(0.0, 8.0), 18.0, 2.0)
            .map_err(|e| e.to_string())?;
        frame.points.push(pt);
    }

    let cam = Camera3d {
        eye: Vec3::from_array(eye),
        target: Vec3::from_array(target),
        up: Vec3::Y,
        projection: Projection::Perspective {
            fov_y_deg: 48.0,
            aspect: aspect.max(0.1),
            near: 0.1,
            far: 200.0,
        },
    };
    frame.eye_pos = cam.eye;
    frame.camera_vp = Some(cam.view_proj());
    Ok(frame)
}
