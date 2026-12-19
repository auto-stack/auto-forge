//! PLAN-039: Real-time 3D character controller, axis-aligned AABB platform/wall
//! collision, follow camera, and dynamic per-frame visual specs for `view-3d`.

use ace_av::age_package::{ObservedLightingEnvScene, ObservedPrimitive3d};
use glam::{EulerRot, Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};

#[path = "../../forge-player/src/play3d_clock.rs"]
mod play3d_clock;
use crate::gameplay3d::{Gameplay3dOutcome, Gameplay3dRuntime, Gameplay3dStepEvents};
use play3d_clock::Play3dClock;
pub use play3d_clock::FIXED_DT as FIXED_PLAY3D_DT;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DynamicPrimitiveKind {
    Box,
    Sphere,
    Cylinder,
    Capsule,
    Torus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DynamicVisual3d {
    pub kind: DynamicPrimitiveKind,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
    pub color: [f32; 4],
    pub emissive: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColliderBox3d {
    pub name: String,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub is_solid: bool,
}

impl ColliderBox3d {
    pub fn from_observed_primitive(prim: &ObservedPrimitive3d) -> Option<Self> {
        if prim.view_space {
            return None;
        }
        let sx = prim.scale[0].abs().max(0.01);
        let sy = prim.scale[1].abs().max(0.01);
        let sz = prim.scale[2].abs().max(0.01);
        let spec = &prim.spec;
        let (lhx, lhy, lhz) = match spec.kind.as_str() {
            "box" => (
                spec.width.unwrap_or(1.0) * 0.5 * sx,
                spec.height.unwrap_or(1.0) * 0.5 * sy,
                spec.depth.unwrap_or(1.0) * 0.5 * sz,
            ),
            "plane" => (
                spec.width.unwrap_or(1.0) * 0.5 * sx,
                0.05 * sy,
                spec.depth.or(spec.height).unwrap_or(1.0) * 0.5 * sz,
            ),
            "cylinder" | "cone" => {
                let r = spec
                    .radius
                    .or(spec.radius_bottom)
                    .or(spec.radius_top)
                    .unwrap_or(0.5);
                (r * sx, spec.height.unwrap_or(1.0) * 0.5 * sy, r * sz)
            }
            "sphere" => {
                let r = spec.radius.unwrap_or(0.5);
                (r * sx, r * sy, r * sz)
            }
            "capsule" => {
                let r = spec.radius.unwrap_or(0.25);
                let len = spec.height.unwrap_or(0.5);
                (r * sx, (len * 0.5 + r) * sy, r * sz)
            }
            "torus" => {
                let tube = spec.tube.unwrap_or(0.2);
                let r = spec.radius.unwrap_or(0.5) + tube;
                (r * sx, tube * sy, r * sz)
            }
            _ => return None,
        };

        let rot = Mat3::from_quat(Quat::from_euler(
            EulerRot::XYZ,
            prim.rotation[0],
            prim.rotation[1],
            prim.rotation[2],
        ));
        let col0 = rot.x_axis.abs();
        let col1 = rot.y_axis.abs();
        let col2 = rot.z_axis.abs();
        let hx = (col0.x * lhx + col1.x * lhy + col2.x * lhz).max(0.02);
        let hy = (col0.y * lhx + col1.y * lhy + col2.y * lhz).max(0.02);
        let hz = (col0.z * lhx + col1.z * lhy + col2.z * lhz).max(0.02);

        Some(Self {
            name: prim.name.clone(),
            min: [
                prim.position[0] - hx,
                prim.position[1] - hy,
                prim.position[2] - hz,
            ],
            max: [
                prim.position[0] + hx,
                prim.position[1] + hy,
                prim.position[2] + hz,
            ],
            is_solid: !prim.transparent,
        })
    }

    pub fn area_xz(&self) -> f32 {
        (self.max[0] - self.min[0]).max(0.0) * (self.max[2] - self.min[2]).max(0.0)
    }

    pub fn contains_xz(&self, x: f32, z: f32, margin: f32) -> bool {
        x >= self.min[0] + margin
            && x <= self.max[0] - margin
            && z >= self.min[2] + margin
            && z <= self.max[2] - margin
    }
}

pub fn extract_colliders_from_scene(obs: &ObservedLightingEnvScene) -> Vec<ColliderBox3d> {
    obs.procedural
        .as_ref()
        .map(|p| {
            p.primitives
                .iter()
                .filter_map(ColliderBox3d::from_observed_primitive)
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Player3dConfig {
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

impl Default for Player3dConfig {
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

#[derive(Clone, Debug, PartialEq)]
pub struct Play3dStepResult {
    pub pos: [f32; 3],
    pub velocity: [f32; 3],
    pub facing_yaw: f32,
    pub grounded: bool,
    pub jumped_just_now: bool,
    pub landed_just_now: bool,
    pub hit_wall_just_now: bool,
    pub respawned_just_now: bool,
    pub steps_this_frame: u32,
}

#[derive(Clone, Debug)]
pub struct Play3dWorld {
    pub config: Player3dConfig,
    pub colliders: Vec<ColliderBox3d>,
    pub pos: [f32; 3],
    pub velocity: [f32; 3],
    pub facing_yaw: f32,
    pub grounded: bool,
    pub on_wall: bool,
    pub steps_total: u64,
    pub jump_count: u64,
    pub wall_hit_count: u64,
    pub camera_yaw: f32,
    pub camera_pitch: f32,
    pub camera_distance: f32,
    pub camera_target: [f32; 3],
    pub camera_eye: [f32; 3],
    coyote_timer: f32,
    clock: Play3dClock,
    walk_phase: f32,
}

impl Play3dWorld {
    pub fn new(config: Player3dConfig, colliders: Vec<ColliderBox3d>) -> Self {
        let mut world = Self {
            pos: config.spawn_pos,
            config,
            colliders,
            velocity: [0.0, 0.0, 0.0],
            facing_yaw: std::f32::consts::PI,
            grounded: false,
            on_wall: false,
            steps_total: 0,
            jump_count: 0,
            wall_hit_count: 0,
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

    pub fn from_observed_scene(obs: &ObservedLightingEnvScene) -> Self {
        let colliders = extract_colliders_from_scene(obs);
        let spawn = choose_safe_spawn(&colliders);
        let cfg = Player3dConfig {
            spawn_pos: spawn,
            ..Player3dConfig::default()
        };
        Self::new(cfg, colliders)
    }

    pub fn reset(&mut self) {
        self.clock = Play3dClock::default();
        self.steps_total = 0;
        self.jump_count = 0;
        self.wall_hit_count = 0;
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

    pub fn set_spawn(&mut self, spawn: [f32; 3]) {
        self.config.spawn_pos = spawn;
        self.respawn_at(spawn);
    }

    pub fn orbit_camera(&mut self, delta_yaw: f32, delta_pitch: f32) {
        self.camera_yaw += delta_yaw;
        self.camera_pitch = (self.camera_pitch + delta_pitch).clamp(0.12, 1.32);
        self.update_camera_follow(1.0);
    }

    pub fn zoom_camera(&mut self, wheel_delta: f32) {
        self.camera_distance = (self.camera_distance - wheel_delta * 0.65).clamp(3.2, 22.0);
        self.update_camera_follow(1.0);
    }

    pub fn step_fixed(
        &mut self,
        dt: f32,
        move_input: [f32; 2],
        jump_pressed: bool,
    ) -> Play3dStepResult {
        self.step_fixed_with_gameplay(dt, move_input, jump_pressed, None)
            .0
    }

    /// Evaluate gameplay at each intermediate position, including the respawn tick.
    pub fn step_fixed_with_gameplay(
        &mut self,
        dt: f32,
        move_input: [f32; 2],
        jump_pressed: bool,
        mut gameplay: Option<&mut Gameplay3dRuntime>,
    ) -> (Play3dStepResult, Gameplay3dStepEvents) {
        let mut events = Gameplay3dStepEvents::default();
        let mut steps_this_frame = 0u32;
        let mut jumped_any = false;
        let mut landed_any = false;
        let mut hit_wall_any = false;
        let mut respawned_any = false;

        for _ in 0..self.clock.advance(dt, jump_pressed) {
            let mut respawn_pos = self.config.spawn_pos;
            if let Some(gp) = gameplay.as_deref_mut() {
                if gp.outcome != Gameplay3dOutcome::Playing {
                    // Keep visual effects alive after the player stops moving.
                    gp.step(FIXED_PLAY3D_DT, self.pos);
                    continue;
                }
                respawn_pos = gp.active_checkpoint;
            }
            let (j, l, w, r) =
                self.step_one_tick(FIXED_PLAY3D_DT, move_input, jump_pressed, respawn_pos);
            jumped_any |= j;
            landed_any |= l;
            hit_wall_any |= w;
            respawned_any |= r;
            steps_this_frame += 1;
            self.steps_total += 1;
            self.update_camera_follow(0.18);
            if let Some(gp) = gameplay.as_deref_mut() {
                let ev = gp.step(FIXED_PLAY3D_DT, self.pos);
                events.picked_up.extend(ev.picked_up);
                events.damaged |= ev.damaged;
                events.won |= ev.won;
                events.lost |= ev.lost;
                events.checkpoint_activated =
                    ev.checkpoint_activated.or(events.checkpoint_activated);
            }
        }

        let result = Play3dStepResult {
            pos: self.pos,
            velocity: self.velocity,
            facing_yaw: self.facing_yaw,
            grounded: self.grounded,
            jumped_just_now: jumped_any,
            landed_just_now: landed_any,
            hit_wall_just_now: hit_wall_any,
            respawned_just_now: respawned_any,
            steps_this_frame,
        };
        (result, events)
    }

    pub fn hero_visuals(&self) -> Vec<DynamicVisual3d> {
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
            // Contact shadow disc
            DynamicVisual3d {
                kind: DynamicPrimitiveKind::Cylinder,
                position: [self.pos[0], ground_y + 0.02, self.pos[2]],
                rotation: [0.0, 0.0, 0.0],
                scale: [r * 2.1 * shadow_scale, 0.03, r * 2.1 * shadow_scale],
                color: [0.04, 0.05, 0.08, 0.85],
                emissive: [0.0, 0.0, 0.0],
                metallic: 0.0,
                roughness: 0.95,
            },
            // Hero torso (capsule)
            DynamicVisual3d {
                kind: DynamicPrimitiveKind::Capsule,
                position: [self.pos[0], torso_y, self.pos[2]],
                rotation: [0.0, self.facing_yaw, 0.0],
                scale: [r * 1.9, h * 0.52, r * 1.6],
                color: [0.16, 0.72, 0.88, 1.0],
                emissive: [0.04, 0.22, 0.30],
                metallic: 0.22,
                roughness: 0.38,
            },
            // Hero head (sphere)
            DynamicVisual3d {
                kind: DynamicPrimitiveKind::Sphere,
                position: [self.pos[0], head_y, self.pos[2]],
                rotation: [0.0, self.facing_yaw, 0.0],
                scale: [r * 1.28, r * 1.28, r * 1.28],
                color: [0.94, 0.96, 1.0, 1.0],
                emissive: [0.10, 0.14, 0.20],
                metallic: 0.1,
                roughness: 0.3,
            },
            // Forward visor so hero orientation reads crisply from behind/side
            DynamicVisual3d {
                kind: DynamicPrimitiveKind::Box,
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
        let t = cur_target.lerp(desired_target, alpha);
        let e = cur_eye.lerp(desired_eye, alpha);
        self.camera_target = t.to_array();
        self.camera_eye = e.to_array();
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

    fn step_one_tick(
        &mut self,
        dt: f32,
        move_input: [f32; 2],
        jump_pressed: bool,
        respawn_pos: [f32; 3],
    ) -> (bool, bool, bool, bool) {
        let mut in_len = (move_input[0] * move_input[0] + move_input[1] * move_input[1]).sqrt();
        let (mx, my) = if in_len > 1e-4 {
            if in_len < 1.0 {
                in_len = 1.0;
            }
            (move_input[0] / in_len, move_input[1] / in_len)
        } else {
            (0.0, 0.0)
        };

        // Camera-relative planar basis matching View3dGpuSession::recompute_eye_from_orbit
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
        let mut jumped_just_now = false;
        if (jump_trigger || (jump_pressed && self.grounded)) && self.coyote_timer > 0.0 {
            self.velocity[1] = self.config.jump_speed;
            self.grounded = false;
            self.coyote_timer = 0.0;
            self.jump_count += 1;
            jumped_just_now = true;
        }

        self.velocity[1] = (self.velocity[1] - self.config.gravity * dt).max(-30.0);

        let r = self.config.radius;
        let h = self.config.height;
        let prev_wall = self.on_wall;
        let mut hit_x = false;
        let mut hit_z = false;

        // Horizontal X sweep + step-up support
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

        // Horizontal Z sweep + step-up support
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
        let hit_wall_just_now = self.on_wall && !prev_wall;
        if hit_wall_just_now {
            self.wall_hit_count += 1;
        }

        // Vertical Y sweep
        let was_grounded = self.grounded;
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
        let landed_just_now = self.grounded && !was_grounded;

        let mut respawned_just_now = false;
        if self.pos[1] < self.config.fall_y_limit {
            self.respawn_at(respawn_pos);
            respawned_just_now = true;
        }

        (
            jumped_just_now,
            landed_just_now,
            hit_wall_just_now,
            respawned_just_now,
        )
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
}

fn aabb_overlap(a_min: [f32; 3], a_max: [f32; 3], b_min: [f32; 3], b_max: [f32; 3]) -> bool {
    a_min[0] < b_max[0]
        && a_max[0] > b_min[0]
        && a_min[1] < b_max[1]
        && a_max[1] > b_min[1]
        && a_min[2] < b_max[2]
        && a_max[2] > b_min[2]
}

fn choose_safe_spawn(colliders: &[ColliderBox3d]) -> [f32; 3] {
    let Some(ground) = colliders
        .iter()
        .filter(|c| c.is_solid)
        .max_by(|a, b| a.area_xz().total_cmp(&b.area_xz()))
    else {
        return Player3dConfig::default().spawn_pos;
    };
    let top_y = ground.max[1] + 0.01;
    let cx = (ground.min[0] + ground.max[0]) * 0.5;
    let cz = (ground.min[2] + ground.max[2]) * 0.5;
    let r = 0.42;
    let h = 1.5;

    let candidates = [
        [cx, top_y, cz + 3.2],
        [cx, top_y, cz + 2.2],
        [cx - 2.2, top_y, cz + 2.2],
        [cx + 2.2, top_y, cz + 2.2],
        [cx, top_y, cz - 2.2],
        [cx, top_y, cz],
    ];
    for cand in candidates {
        if !ground.contains_xz(cand[0], cand[2], r) {
            continue;
        }
        let blocked = colliders.iter().any(|c| {
            c.is_solid
                && aabb_overlap(
                    [cand[0] - r, cand[1] + 0.02, cand[2] - r],
                    [cand[0] + r, cand[1] + h, cand[2] + r],
                    c.min,
                    c.max,
                )
        });
        if !blocked {
            return cand;
        }
    }
    [cx, ground.max[1] + 0.05, cz + 1.5]
}

#[cfg(test)]
mod replay_tests {
    use super::{ColliderBox3d as Collider, Play3dWorld as World, Player3dConfig as Config};
    use crate::gameplay3d::{
        ForgeGameplay3dDoc as Doc, Gameplay3dRuntime as Game, Gameplay3dStepEvents,
    };

    fn advance(
        w: &mut World,
        gp: &mut Game,
        dt: f32,
        direction: [f32; 2],
        jump: bool,
    ) -> Gameplay3dStepEvents {
        w.step_fixed_with_gameplay(dt, direction, jump, Some(gp)).1
    }

    include!("../../forge-player/src/play3d_replay_tests.rs");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_colliders() -> Vec<ColliderBox3d> {
        vec![
            ColliderBox3d {
                name: "ground".into(),
                min: [-6.0, -0.4, -6.0],
                max: [6.0, 0.0, 6.0],
                is_solid: true,
            },
            ColliderBox3d {
                name: "platform".into(),
                min: [-1.5, 0.0, -3.5],
                max: [1.5, 1.0, -0.5],
                is_solid: true,
            },
            ColliderBox3d {
                name: "wall".into(),
                min: [2.2, 0.0, -2.0],
                max: [3.2, 3.0, 2.0],
                is_solid: true,
            },
        ]
    }

    #[test]
    fn play3d_world_ground_landing_and_jump_onto_platform() {
        let mut world = Play3dWorld::new(
            Player3dConfig {
                spawn_pos: [0.0, 1.5, 1.8],
                ..Player3dConfig::default()
            },
            test_colliders(),
        );
        for _ in 0..45 {
            world.step_fixed(FIXED_PLAY3D_DT, [0.0, 0.0], false);
        }
        assert!(world.grounded, "player should land solidly on ground");
        assert!(world.pos[1].abs() < 0.02);

        // Jump + run forward (-Z) toward platform at [-1.5..1.5, 1.0, -3.5..-0.5]
        for f in 0..55 {
            let jump = f < 10;
            world.step_fixed(FIXED_PLAY3D_DT, [0.0, 1.0], jump);
        }
        assert!(world.jump_count >= 1);
        assert!(
            world.pos[1] >= 0.95 && world.grounded,
            "player should jump onto 1.0m platform, pos={:?}",
            world.pos
        );
    }

    #[test]
    fn play3d_world_wall_sliding_and_fall_respawn() {
        let mut world = Play3dWorld::new(
            Player3dConfig {
                spawn_pos: [2.0, 0.0, 0.5],
                ..Player3dConfig::default()
            },
            vec![
                ColliderBox3d {
                    name: "ground".into(),
                    min: [-6.0, -0.4, -6.0],
                    max: [6.0, 0.0, 6.0],
                    is_solid: true,
                },
                ColliderBox3d {
                    name: "wall".into(),
                    min: [2.6, 0.0, -3.0],
                    max: [3.6, 3.0, 2.0],
                    is_solid: true,
                },
            ],
        );
        // Move right (+X) and forward (+Y input -> -Z) into wall at x=2.6
        for _ in 0..40 {
            world.step_fixed(FIXED_PLAY3D_DT, [1.0, 1.0], false);
        }
        assert!(
            world.pos[0] <= 2.6 - world.config.radius + 0.02,
            "wall should block +X penetration, got x={}",
            world.pos[0]
        );
        assert!(world.wall_hit_count >= 1);
        assert!(
            world.pos[2] < -0.5,
            "player should slide along -Z wall, z={}",
            world.pos[2]
        );

        // Walk off edge past ground (z < -6) and verify fall respawn
        world.pos = [0.0, 0.0, -6.5];
        let mut respawned = false;
        for _ in 0..90 {
            let res = world.step_fixed(FIXED_PLAY3D_DT, [0.0, 0.0], false);
            if res.respawned_just_now {
                respawned = true;
                break;
            }
        }
        assert!(respawned, "falling below fall_y_limit should respawn hero");
        assert!((world.pos[0] - 2.0).abs() < 0.02);
    }
}
