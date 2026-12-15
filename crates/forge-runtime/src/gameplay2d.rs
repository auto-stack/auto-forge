//! Real 2D gameplay loop (collectibles, patrolling hazards, invulnerability frames,
//! exit portal win/loss state machine, particle bursts, and smooth camera config)
//! shared by `forge-studio` and mirrored cleanly in cold `forge-player`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const GAMEPLAY2D_SCHEMA: &str = "forge.gameplay2d.v1";
pub const DEFAULT_GAMEPLAY2D_REL: &str = "assets/gameplay/default.gameplay2d.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectibleKind {
    Coin,
    Chest,
    Key,
    Potion,
}

impl CollectibleKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Coin => "Coin",
            Self::Chest => "Chest",
            Self::Key => "Key",
            Self::Potion => "Potion",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CollectibleDef {
    pub id: String,
    pub kind: CollectibleKind,
    pub pos: [f32; 2],
    #[serde(default = "default_collectible_radius")]
    pub radius: f32,
    #[serde(default = "default_collectible_points")]
    pub points: i32,
}

fn default_collectible_radius() -> f32 {
    12.0
}

fn default_collectible_points() -> i32 {
    100
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HazardPatrolDef {
    pub id: String,
    pub name: String,
    pub start_pos: [f32; 2],
    pub end_pos: [f32; 2],
    #[serde(default = "default_hazard_speed")]
    pub speed: f32,
    #[serde(default = "default_hazard_radius")]
    pub radius: f32,
    #[serde(default = "default_hazard_damage")]
    pub damage: i32,
}

fn default_hazard_speed() -> f32 {
    48.0
}

fn default_hazard_radius() -> f32 {
    12.0
}

fn default_hazard_damage() -> i32 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoalPortalDef {
    pub id: String,
    pub pos: [f32; 2],
    #[serde(default = "default_portal_radius")]
    pub radius: f32,
    #[serde(default = "default_true")]
    pub requires_all_collectibles: bool,
}

fn default_portal_radius() -> f32 {
    18.0
}

fn default_true() -> bool {
    true
}

fn default_max_hp() -> i32 {
    3
}

fn default_cam_smooth() -> f32 {
    8.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForgeGameplay2dDoc {
    pub schema: String,
    pub title: String,
    pub objective: String,
    #[serde(default = "default_max_hp")]
    pub max_hp: i32,
    #[serde(default = "default_true")]
    pub camera_follow: bool,
    #[serde(default = "default_cam_smooth")]
    pub camera_smooth: f32,
    #[serde(default)]
    pub collectibles: Vec<CollectibleDef>,
    #[serde(default)]
    pub hazards: Vec<HazardPatrolDef>,
    pub portal: GoalPortalDef,
}

impl Default for ForgeGameplay2dDoc {
    fn default() -> Self {
        Self::torchkeep_preset()
    }
}

impl ForgeGameplay2dDoc {
    /// Starter TorchKeep dungeon treasure & portal loop aligned with the 32px grid starter room
    /// (`hero` spawns at `(64, 96)`, interior floor `x in 32..288`, `y in 32..224`).
    pub fn torchkeep_preset() -> Self {
        Self {
            schema: GAMEPLAY2D_SCHEMA.to_string(),
            title: "TorchKeep".to_string(),
            objective: "Collect all 3 dungeon relics and reach Exit Portal".to_string(),
            max_hp: 3,
            camera_follow: true,
            camera_smooth: 8.0,
            collectibles: vec![
                CollectibleDef {
                    id: "coin_1".to_string(),
                    kind: CollectibleKind::Coin,
                    pos: [112.0, 96.0],
                    radius: 12.0,
                    points: 100,
                },
                CollectibleDef {
                    id: "chest_1".to_string(),
                    kind: CollectibleKind::Chest,
                    pos: [176.0, 96.0],
                    radius: 14.0,
                    points: 250,
                },
                CollectibleDef {
                    id: "key_1".to_string(),
                    kind: CollectibleKind::Key,
                    pos: [176.0, 160.0],
                    radius: 12.0,
                    points: 150,
                },
            ],
            hazards: vec![HazardPatrolDef {
                id: "slime_1".to_string(),
                name: "Ember Slime".to_string(),
                start_pos: [128.0, 192.0],
                end_pos: [224.0, 192.0],
                speed: 48.0,
                radius: 12.0,
                damage: 1,
            }],
            portal: GoalPortalDef {
                id: "exit_portal".to_string(),
                pos: [240.0, 160.0],
                radius: 18.0,
                requires_all_collectibles: true,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gameplay2dOutcome {
    Playing,
    Victory,
    GameOver,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameplayBurstDot {
    pub pos: [f32; 2],
    pub vel: [f32; 2],
    pub age: f32,
    pub max_age: f32,
    pub rgba: [f32; 4],
    pub radius: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gameplay2dStepEvents {
    pub picked_up: Vec<String>,
    pub damaged: bool,
    pub won: bool,
    pub lost: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameplayCollectibleDraw {
    pub id: String,
    pub kind: CollectibleKind,
    pub pos: [f32; 2],
    pub radius: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameplayHazardDraw {
    pub id: String,
    pub pos: [f32; 2],
    pub radius: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gameplay2dDrawState {
    pub title: String,
    pub objective: String,
    pub hp: i32,
    pub max_hp: i32,
    pub score: i32,
    pub collected_count: usize,
    pub total_collectibles: usize,
    pub portal_pos: [f32; 2],
    pub portal_radius: f32,
    pub portal_unlocked: bool,
    pub invuln_active: bool,
    pub outcome: Gameplay2dOutcome,
    pub collectibles: Vec<GameplayCollectibleDraw>,
    pub hazards: Vec<GameplayHazardDraw>,
    pub bursts: Vec<GameplayBurstDot>,
}

#[derive(Clone, Debug)]
pub struct Gameplay2dRuntime {
    pub doc: ForgeGameplay2dDoc,
    pub hp: i32,
    pub max_hp: i32,
    pub score: i32,
    pub collected_ids: BTreeSet<String>,
    pub invuln_secs: f32,
    pub elapsed_secs: f32,
    pub hazard_positions: Vec<[f32; 2]>,
    pub hazard_t: Vec<f32>,
    pub hazard_dirs: Vec<f32>,
    pub outcome: Gameplay2dOutcome,
    pub bursts: Vec<GameplayBurstDot>,
}

impl Gameplay2dRuntime {
    pub fn from_doc(doc: ForgeGameplay2dDoc) -> Self {
        let max_hp = doc.max_hp.max(1);
        let hazard_positions = doc.hazards.iter().map(|h| h.start_pos).collect();
        let hazard_t = vec![0.0; doc.hazards.len()];
        let hazard_dirs = vec![1.0; doc.hazards.len()];
        Self {
            doc,
            hp: max_hp,
            max_hp,
            score: 0,
            collected_ids: BTreeSet::new(),
            invuln_secs: 0.0,
            elapsed_secs: 0.0,
            hazard_positions,
            hazard_t,
            hazard_dirs,
            outcome: Gameplay2dOutcome::Playing,
            bursts: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.hp = self.max_hp.max(1);
        self.score = 0;
        self.collected_ids.clear();
        self.invuln_secs = 0.0;
        self.elapsed_secs = 0.0;
        self.hazard_positions = self.doc.hazards.iter().map(|h| h.start_pos).collect();
        self.hazard_t = vec![0.0; self.doc.hazards.len()];
        self.hazard_dirs = vec![1.0; self.doc.hazards.len()];
        self.outcome = Gameplay2dOutcome::Playing;
        self.bursts.clear();
    }

    pub fn portal_unlocked(&self) -> bool {
        !self.doc.portal.requires_all_collectibles
            || self.collected_ids.len() >= self.doc.collectibles.len()
    }

    fn spawn_burst(&mut self, center: [f32; 2], rgba: [f32; 4], count: usize) {
        let total = count.max(4);
        for i in 0..total {
            let ang = (i as f32 / total as f32) * std::f32::consts::TAU;
            let spd = 55.0 + (i % 3) as f32 * 22.0;
            self.bursts.push(GameplayBurstDot {
                pos: center,
                vel: [ang.cos() * spd, ang.sin() * spd],
                age: 0.0,
                max_age: 0.45,
                rgba,
                radius: 3.4,
            });
        }
    }

    pub fn step(&mut self, dt: f32, player_pos: [f32; 2]) -> Gameplay2dStepEvents {
        let clamped_dt = if dt.is_finite() && dt > 0.0 {
            dt.min(0.1)
        } else {
            0.0
        };
        self.elapsed_secs += clamped_dt;
        self.invuln_secs = (self.invuln_secs - clamped_dt).max(0.0);

        for b in &mut self.bursts {
            b.age += clamped_dt;
            b.pos[0] += b.vel[0] * clamped_dt;
            b.pos[1] += b.vel[1] * clamped_dt;
            b.vel[0] *= 0.94;
            b.vel[1] *= 0.94;
        }
        self.bursts.retain(|b| b.age < b.max_age);

        let mut events = Gameplay2dStepEvents::default();
        if self.outcome != Gameplay2dOutcome::Playing {
            return events;
        }

        // Advance patrolling hazards.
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

        // Collectibles pickup.
        let mut collected_bursts = Vec::new();
        for c in &self.doc.collectibles {
            if self.collected_ids.contains(&c.id) {
                continue;
            }
            let d = dist2d(player_pos, c.pos);
            if d <= c.radius.max(6.0) + 16.0 {
                self.collected_ids.insert(c.id.clone());
                if c.kind == CollectibleKind::Potion {
                    self.hp = (self.hp + 1).min(self.max_hp);
                }
                self.score += c.points;
                events.picked_up.push(c.id.clone());
                let col = match c.kind {
                    CollectibleKind::Coin | CollectibleKind::Chest => [1.0, 0.84, 0.22, 0.95],
                    CollectibleKind::Key => [0.34, 0.92, 1.0, 0.95],
                    CollectibleKind::Potion => [0.32, 0.96, 0.56, 0.95],
                };
                collected_bursts.push((c.pos, col));
            }
        }
        for (pos, col) in collected_bursts {
            self.spawn_burst(pos, col, 10);
        }

        // Hazard collisions.
        if self.invuln_secs <= 0.0 {
            let mut hit_info: Option<([f32; 2], i32)> = None;
            for (idx, h) in self.doc.hazards.iter().enumerate() {
                let pos = self.hazard_positions[idx];
                if dist2d(player_pos, pos) <= h.radius.max(6.0) + 14.0 {
                    hit_info = Some((player_pos, h.damage.max(1)));
                    break;
                }
            }
            if let Some((pos, dmg)) = hit_info {
                self.hp = (self.hp - dmg).max(0);
                self.invuln_secs = 1.0;
                events.damaged = true;
                self.spawn_burst(pos, [1.0, 0.28, 0.24, 0.95], 12);
                if self.hp <= 0 {
                    self.outcome = Gameplay2dOutcome::GameOver;
                    events.lost = true;
                    return events;
                }
            }
        }

        // Exit portal victory check.
        if self.portal_unlocked()
            && dist2d(player_pos, self.doc.portal.pos) <= self.doc.portal.radius.max(8.0) + 16.0
        {
            self.outcome = Gameplay2dOutcome::Victory;
            self.score += 500;
            events.won = true;
            self.spawn_burst(self.doc.portal.pos, [0.22, 0.98, 0.62, 0.98], 16);
        }

        events
    }

    pub fn hud_summary(&self) -> String {
        let total = self.doc.collectibles.len();
        let got = self.collected_ids.len();
        let portal_tag = match self.outcome {
            Gameplay2dOutcome::Victory => "VICTORY (R Restart)",
            Gameplay2dOutcome::GameOver => "GAME OVER (R Restart)",
            Gameplay2dOutcome::Playing => {
                if self.portal_unlocked() {
                    "Portal OPEN!"
                } else {
                    "Find Relics"
                }
            }
        };
        format!(
            "{} | HP {}/{} | Relics {}/{} | Score {} | {}",
            self.doc.title, self.hp, self.max_hp, got, total, self.score, portal_tag
        )
    }

    pub fn draw_snapshot(&self) -> Gameplay2dDrawState {
        let collectibles = self
            .doc
            .collectibles
            .iter()
            .filter(|c| !self.collected_ids.contains(&c.id))
            .map(|c| GameplayCollectibleDraw {
                id: c.id.clone(),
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
            .map(|(i, h)| GameplayHazardDraw {
                id: h.id.clone(),
                pos: self.hazard_positions.get(i).copied().unwrap_or(h.start_pos),
                radius: h.radius,
            })
            .collect();
        Gameplay2dDrawState {
            title: self.doc.title.clone(),
            objective: self.doc.objective.clone(),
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

fn dist2d(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    (dx * dx + dy * dy).sqrt()
}

pub fn gameplay2d_file_path(root: &Path) -> PathBuf {
    root.join(DEFAULT_GAMEPLAY2D_REL)
}

pub fn project_has_gameplay2d_doc(root: &Path) -> bool {
    gameplay2d_file_path(root).is_file()
}

pub fn load_gameplay2d_doc(root: &Path) -> Option<ForgeGameplay2dDoc> {
    let path = gameplay2d_file_path(root);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<ForgeGameplay2dDoc>(&raw).ok()
}

pub fn save_gameplay2d_doc(root: &Path, doc: &ForgeGameplay2dDoc) -> Result<(), String> {
    let path = gameplay2d_file_path(root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create gameplay2d dir: {e}"))?;
    }
    let json =
        serde_json::to_string_pretty(doc).map_err(|e| format!("serialize gameplay2d doc: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn torchkeep_pickups_portal_unlock_damage_and_reset() {
        let mut rt = Gameplay2dRuntime::from_doc(ForgeGameplay2dDoc::torchkeep_preset());
        assert!(!rt.portal_unlocked());
        assert_eq!(rt.outcome, Gameplay2dOutcome::Playing);

        // Walking into locked portal early does not trigger victory
        let ev0 = rt.step(0.016, [240.0, 160.0]);
        assert!(!ev0.won);
        assert_eq!(rt.outcome, Gameplay2dOutcome::Playing);

        // Collect all 3 relics
        assert_eq!(rt.step(0.016, [112.0, 96.0]).picked_up, vec!["coin_1"]);
        assert_eq!(rt.step(0.016, [176.0, 96.0]).picked_up, vec!["chest_1"]);
        assert_eq!(rt.step(0.016, [176.0, 160.0]).picked_up, vec!["key_1"]);
        assert!(rt.portal_unlocked());
        assert_eq!(rt.score, 500);

        // Reach exit portal -> Victory
        let ev_win = rt.step(0.016, [240.0, 160.0]);
        assert!(ev_win.won);
        assert_eq!(rt.outcome, Gameplay2dOutcome::Victory);
        assert!(rt.hud_summary().contains("VICTORY"));

        // Reset restores clean Playing state
        rt.reset();
        assert_eq!(rt.outcome, Gameplay2dOutcome::Playing);
        assert_eq!(rt.score, 0);
        assert_eq!(rt.hp, 3);
        assert!(rt.collected_ids.is_empty());

        // Hazard damage with invulnerability frames leads to GameOver after 3 hits
        for _ in 0..3 {
            rt.invuln_secs = 0.0;
            let hpos = rt.hazard_positions[0];
            let _ = rt.step(0.016, hpos);
        }
        assert_eq!(rt.hp, 0);
        assert_eq!(rt.outcome, Gameplay2dOutcome::GameOver);
        assert!(rt.hud_summary().contains("GAME OVER"));
    }
}
