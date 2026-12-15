//! AutoForge 2D TileMap/AutoTile document model and `agp::physics2d` fixed-step play world.

use agp::physics2d::world::{BodyId2d, BodyKind2d, BodySpec2d, ColliderShape2d, PhysicsWorld2d};
use agp::render2d::autotile::{
    blob47_mask, cardinal_mask, dirty_neighborhood, solve_cell, BLOB47_CANONICAL_MASKS, NEIGHBORS_8,
};
use agp::render2d::tileset::{
    AutoTileMode, AutoTileRule, TerrainDef, TerrainSetDef, TileDef, TileSetAtlas, TileSetV2,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const TILEMAP_SCHEMA_V1: &str = "autoforge.tilemap.v1";
pub const DEFAULT_TILESET_REL: &str = "assets/tilesets/default.tileset.json";
pub const DEFAULT_TILEMAP_REL: &str = "assets/maps/default.tilemap.json";
pub const FIXED_PLAY_DT: f32 = 1.0 / 60.0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeTileCell {
    pub tile_id: u32,
    #[serde(default)]
    pub terrain: Option<u8>,
    #[serde(default)]
    pub mask: u8,
    #[serde(default)]
    pub solid_override: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeTileLayer {
    pub name: String,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub cells: BTreeMap<String, ForgeTileCell>,
}

fn default_true() -> bool {
    true
}

fn default_tile_size() -> f32 {
    32.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForgeTileMapDoc {
    pub schema: String,
    #[serde(default = "default_tileset_rel")]
    pub tileset_path: String,
    #[serde(default = "default_tile_size")]
    pub tile_size: f32,
    #[serde(default)]
    pub layers: Vec<ForgeTileLayer>,
}

fn default_tileset_rel() -> String {
    DEFAULT_TILESET_REL.to_string()
}

impl Default for ForgeTileMapDoc {
    fn default() -> Self {
        Self {
            schema: TILEMAP_SCHEMA_V1.to_string(),
            tileset_path: DEFAULT_TILESET_REL.to_string(),
            tile_size: 32.0,
            layers: vec![
                ForgeTileLayer {
                    name: "Ground".to_string(),
                    z_index: 0,
                    visible: true,
                    cells: BTreeMap::new(),
                },
                ForgeTileLayer {
                    name: "Walls".to_string(),
                    z_index: 1,
                    visible: true,
                    cells: BTreeMap::new(),
                },
            ],
        }
    }
}

pub fn cell_key(cx: i32, cy: i32) -> String {
    format!("{cx},{cy}")
}

pub fn parse_cell_key(key: &str) -> Option<(i32, i32)> {
    let (xs, ys) = key.split_once(',')?;
    let x = xs.trim().parse::<i32>().ok()?;
    let y = ys.trim().parse::<i32>().ok()?;
    Some((x, y))
}

impl ForgeTileMapDoc {
    pub fn load_or_default(project_root: &Path, rel_path: &str) -> Self {
        let p = project_root.join(rel_path);
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(mut doc) = serde_json::from_str::<Self>(&raw) {
                if doc.layers.is_empty() {
                    doc.layers = Self::default().layers;
                }
                return doc;
            }
        }
        Self::default()
    }

    pub fn save(&self, project_root: &Path, rel_path: &str) -> Result<(), String> {
        let p = project_root.join(rel_path);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("tilemap.mkdir: {e}"))?;
        }
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("tilemap.serialize: {e}"))?;
        fs::write(p, json).map_err(|e| format!("tilemap.write: {e}"))
    }

    pub fn get_cell(&self, layer_idx: usize, cx: i32, cy: i32) -> Option<&ForgeTileCell> {
        self.layers
            .get(layer_idx)
            .and_then(|l| l.cells.get(&cell_key(cx, cy)))
    }

    pub fn tile_count(&self) -> usize {
        self.layers.iter().map(|l| l.cells.len()).sum()
    }

    pub fn is_cell_solid(&self, tileset: &TileSetV2, layer_idx: usize, cx: i32, cy: i32) -> bool {
        let Some(cell) = self.get_cell(layer_idx, cx, cy) else {
            return false;
        };
        if let Some(ov) = cell.solid_override {
            return ov;
        }
        tileset.tile(cell.tile_id).map(|t| t.solid).unwrap_or(false)
    }

    /// Paint a single tile directly without changing neighbor autotile rules.
    pub fn paint_tile(
        &mut self,
        layer_idx: usize,
        cx: i32,
        cy: i32,
        tile_id: u32,
        terrain: Option<u8>,
    ) {
        if let Some(layer) = self.layers.get_mut(layer_idx) {
            layer.cells.insert(
                cell_key(cx, cy),
                ForgeTileCell {
                    tile_id,
                    terrain,
                    mask: 0,
                    solid_override: None,
                },
            );
        }
    }

    /// Paint a terrain cell at `(cx, cy)` and re-solve `dirty_neighborhood` using `agp::render2d::autotile`.
    pub fn paint_autotile(
        &mut self,
        tileset: &TileSetV2,
        terrain_set_id: u16,
        layer_idx: usize,
        cx: i32,
        cy: i32,
        terrain: u8,
    ) {
        let Some(set) = tileset.terrain_set(terrain_set_id) else {
            return;
        };
        let default_tile = set
            .terrains
            .iter()
            .find(|t| t.id == terrain)
            .map(|t| t.default_tile)
            .unwrap_or(1);
        if let Some(layer) = self.layers.get_mut(layer_idx) {
            layer.cells.insert(
                cell_key(cx, cy),
                ForgeTileCell {
                    tile_id: default_tile,
                    terrain: Some(terrain),
                    mask: 0,
                    solid_override: None,
                },
            );
        }
        self.resolve_autotile_neighborhood(tileset, terrain_set_id, layer_idx, cx, cy);
    }

    /// Erase a tile at `(cx, cy)` and refresh any autotile neighbors in its 3x3 ring.
    pub fn erase_tile(
        &mut self,
        tileset: &TileSetV2,
        terrain_set_id: u16,
        layer_idx: usize,
        cx: i32,
        cy: i32,
    ) {
        if let Some(layer) = self.layers.get_mut(layer_idx) {
            layer.cells.remove(&cell_key(cx, cy));
        }
        self.resolve_autotile_neighborhood(tileset, terrain_set_id, layer_idx, cx, cy);
    }

    pub fn pick_tile(&self, layer_idx: usize, cx: i32, cy: i32) -> Option<(u32, Option<u8>)> {
        self.get_cell(layer_idx, cx, cy)
            .map(|c| (c.tile_id, c.terrain))
    }

    fn resolve_autotile_neighborhood(
        &mut self,
        tileset: &TileSetV2,
        terrain_set_id: u16,
        layer_idx: usize,
        cx: i32,
        cy: i32,
    ) {
        let mode = tileset
            .terrain_set(terrain_set_id)
            .map(|s| s.mode)
            .unwrap_or(AutoTileMode::Blob47);
        let neighborhood = dirty_neighborhood(cx, cy);
        let mut updates: Vec<(i32, i32, u32, u8)> = Vec::new();
        for [nx, ny] in neighborhood {
            let Some(cell) = self.get_cell(layer_idx, nx, ny) else {
                continue;
            };
            let Some(center_terrain) = cell.terrain else {
                continue;
            };
            let solved_id = solve_cell(
                tileset,
                terrain_set_id,
                |qx, qy| self.get_cell(layer_idx, qx, qy).and_then(|c| c.terrain),
                nx,
                ny,
            )
            .unwrap_or(cell.tile_id);

            let mask = match mode {
                AutoTileMode::Cardinal4 => cardinal_mask(
                    self.get_cell(layer_idx, nx, ny - 1).and_then(|c| c.terrain)
                        == Some(center_terrain),
                    self.get_cell(layer_idx, nx + 1, ny).and_then(|c| c.terrain)
                        == Some(center_terrain),
                    self.get_cell(layer_idx, nx, ny + 1).and_then(|c| c.terrain)
                        == Some(center_terrain),
                    self.get_cell(layer_idx, nx - 1, ny).and_then(|c| c.terrain)
                        == Some(center_terrain),
                ),
                AutoTileMode::Blob47 | AutoTileMode::TerrainPeering => {
                    let mut flags = [false; 8];
                    for (i, [dx, dy]) in NEIGHBORS_8.iter().enumerate() {
                        flags[i] = self
                            .get_cell(layer_idx, nx + dx, ny + dy)
                            .and_then(|c| c.terrain)
                            == Some(center_terrain);
                    }
                    blob47_mask(flags)
                }
            };
            updates.push((nx, ny, solved_id, mask));
        }

        if let Some(layer) = self.layers.get_mut(layer_idx) {
            for (nx, ny, tile_id, mask) in updates {
                if let Some(c) = layer.cells.get_mut(&cell_key(nx, ny)) {
                    c.tile_id = tile_id;
                    c.mask = mask;
                }
            }
        }
    }
}

fn atlas_cell_rect(slot: usize, cols: u32, tile_px: u32) -> [u32; 4] {
    let col = (slot as u32) % cols.max(1);
    let row = ((slot as u32) / cols.max(1)) % cols.max(1);
    [col * tile_px, row * tile_px, tile_px, tile_px]
}

/// Build a validated `TileSetV2` starter catalog with base tiles and Cardinal4/Blob47 rules.
pub fn default_tileset_v2(atlas_rel: &str, tile_px: u32, mode: AutoTileMode) -> TileSetV2 {
    let tile_px = tile_px.clamp(8, 128);
    let cols = 16u32;
    let atlas_edge = tile_px * cols;
    let mut ts = TileSetV2::empty();
    ts.tile_px = Some(tile_px);
    let _ = ts.add_atlas(TileSetAtlas {
        id: "default".to_string(),
        path: atlas_rel.to_string(),
        width: atlas_edge,
        height: atlas_edge,
        sha256: None,
    });

    let base_tiles = [
        (1u32, "Grass", false, 0usize),
        (2u32, "Stone Floor", false, 1usize),
        (3u32, "Water", true, 2usize),
        (4u32, "Stone Wall", true, 3usize),
    ];
    for (id, name, solid, slot) in base_tiles {
        let _ = ts.upsert_tile(TileDef {
            id,
            name: name.to_string(),
            atlas: "default".to_string(),
            rect: atlas_cell_rect(slot, cols, tile_px),
            size_world: None,
            anchor: [0.5, 0.5],
            anim: None,
            variants: Vec::new(),
            solid,
            collider_height: if solid { 1.0 } else { 0.0 },
            bump: None,
            bump_locked: false,
            elevation: 0,
            y_sort_origin: 0.0,
            props: BTreeMap::new(),
        });
    }

    let mut rules = Vec::new();
    match mode {
        AutoTileMode::Cardinal4 => {
            for mask in 0u8..=15 {
                let ground_id = 100 + u32::from(mask);
                let _ = ts.upsert_tile(TileDef {
                    id: ground_id,
                    name: format!("Ground_C4_{mask}"),
                    atlas: "default".to_string(),
                    rect: atlas_cell_rect(16 + usize::from(mask), cols, tile_px),
                    size_world: None,
                    anchor: [0.5, 0.5],
                    anim: None,
                    variants: Vec::new(),
                    solid: false,
                    collider_height: 0.0,
                    bump: None,
                    bump_locked: false,
                    elevation: 0,
                    y_sort_origin: 0.0,
                    props: BTreeMap::new(),
                });
                rules.push(AutoTileRule {
                    terrain: 1,
                    mask: Some(mask),
                    peering: None,
                    tile_id: ground_id,
                });

                let wall_id = 150 + u32::from(mask);
                let _ = ts.upsert_tile(TileDef {
                    id: wall_id,
                    name: format!("Wall_C4_{mask}"),
                    atlas: "default".to_string(),
                    rect: atlas_cell_rect(32 + usize::from(mask), cols, tile_px),
                    size_world: None,
                    anchor: [0.5, 0.5],
                    anim: None,
                    variants: Vec::new(),
                    solid: true,
                    collider_height: 1.0,
                    bump: None,
                    bump_locked: false,
                    elevation: 0,
                    y_sort_origin: 0.0,
                    props: BTreeMap::new(),
                });
                rules.push(AutoTileRule {
                    terrain: 2,
                    mask: Some(mask),
                    peering: None,
                    tile_id: wall_id,
                });
            }
        }
        AutoTileMode::Blob47 | AutoTileMode::TerrainPeering => {
            for (idx, &mask) in BLOB47_CANONICAL_MASKS.iter().enumerate() {
                let ground_id = 200 + idx as u32;
                let _ = ts.upsert_tile(TileDef {
                    id: ground_id,
                    name: format!("Ground_B47_{idx}"),
                    atlas: "default".to_string(),
                    rect: atlas_cell_rect(16 + idx, cols, tile_px),
                    size_world: None,
                    anchor: [0.5, 0.5],
                    anim: None,
                    variants: Vec::new(),
                    solid: false,
                    collider_height: 0.0,
                    bump: None,
                    bump_locked: false,
                    elevation: 0,
                    y_sort_origin: 0.0,
                    props: BTreeMap::new(),
                });
                rules.push(AutoTileRule {
                    terrain: 1,
                    mask: Some(mask),
                    peering: None,
                    tile_id: ground_id,
                });

                let wall_id = 300 + idx as u32;
                let _ = ts.upsert_tile(TileDef {
                    id: wall_id,
                    name: format!("Wall_B47_{idx}"),
                    atlas: "default".to_string(),
                    rect: atlas_cell_rect(64 + idx, cols, tile_px),
                    size_world: None,
                    anchor: [0.5, 0.5],
                    anim: None,
                    variants: Vec::new(),
                    solid: true,
                    collider_height: 1.0,
                    bump: None,
                    bump_locked: false,
                    elevation: 0,
                    y_sort_origin: 0.0,
                    props: BTreeMap::new(),
                });
                rules.push(AutoTileRule {
                    terrain: 2,
                    mask: Some(mask),
                    peering: None,
                    tile_id: wall_id,
                });
            }
        }
    }

    ts.upsert_terrain_set(TerrainSetDef {
        id: 1,
        name: "Default AutoTile".to_string(),
        mode: match mode {
            AutoTileMode::Cardinal4 => AutoTileMode::Cardinal4,
            AutoTileMode::Blob47 | AutoTileMode::TerrainPeering => AutoTileMode::Blob47,
        },
        terrains: vec![
            TerrainDef {
                id: 1,
                name: "Ground".to_string(),
                default_tile: 1,
            },
            TerrainDef {
                id: 2,
                name: "Wall".to_string(),
                default_tile: 4,
            },
        ],
        rules,
    });
    ts
}

pub fn load_tileset_or_default(project_root: &Path, rel_path: &str) -> TileSetV2 {
    if let Ok(ts) = TileSetV2::load(project_root, rel_path) {
        return ts;
    }
    default_tileset_v2("assets/atlas.png", 32, AutoTileMode::Blob47)
}

pub fn rebuild_tileset_for_settings(
    existing: &TileSetV2,
    tile_px: u32,
    mode: AutoTileMode,
) -> TileSetV2 {
    let atlas_path = existing
        .atlases()
        .first()
        .map(|a| a.path.as_str())
        .unwrap_or("assets/atlas.png");
    let mut rebuilt = default_tileset_v2(atlas_path, tile_px, mode);
    for id in 1u32..=4 {
        if let Some(old) = existing.tile(id) {
            if let Some(dst) = rebuilt.tile_mut(id) {
                dst.solid = old.solid;
                dst.collider_height = if old.solid { 1.0 } else { 0.0 };
            }
        }
    }
    rebuilt
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MotionMode2d {
    Floating,
    Grounded,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Play2dStepResult {
    pub pos: [f32; 2],
    pub velocity: [f32; 2],
    pub on_floor: bool,
    pub on_wall: bool,
    pub hit_wall_just_now: bool,
    pub steps_run: u32,
}

/// Real-time fixed-step `agp::physics2d` simulation built from a `ForgeTileMapDoc`.
pub struct Play2dWorld {
    pub physics: PhysicsWorld2d,
    pub player_body: BodyId2d,
    pub player_pos: [f32; 2],
    pub velocity: [f32; 2],
    pub on_floor: bool,
    pub on_wall: bool,
    pub tile_size: f32,
    pub elapsed_secs: f32,
    pub accumulator: f32,
    pub steps_total: u64,
    pub motion_mode: MotionMode2d,
    pub wall_hit_count: u64,
    was_on_wall: bool,
}

impl Play2dWorld {
    pub fn from_tilemap(
        map: &ForgeTileMapDoc,
        tileset: &TileSetV2,
        start_pos: [f32; 2],
        player_half_extents: [f32; 2],
        motion_mode: MotionMode2d,
    ) -> Result<Self, String> {
        let mut physics = PhysicsWorld2d::new([0.0, 0.0]);
        let ts = map.tile_size.max(8.0);
        let half = ts * 0.5;
        for (layer_idx, layer) in map.layers.iter().enumerate() {
            if !layer.visible {
                continue;
            }
            for k in layer.cells.keys() {
                let Some((cx, cy)) = parse_cell_key(k) else {
                    continue;
                };
                if map.is_cell_solid(tileset, layer_idx, cx, cy) {
                    let center = [(cx as f32 + 0.5) * ts, (cy as f32 + 0.5) * ts];
                    physics.add_body(BodySpec2d {
                        kind: BodyKind2d::Static,
                        pos: center,
                        shape: ColliderShape2d::Box {
                            half_extents: [half, half],
                        },
                        is_sensor: false,
                        base_elevation: 0.0,
                        height: 1.0,
                        tag: format!("tile:{layer_idx}:{cx},{cy}"),
                    })?;
                }
            }
        }

        let player_body = physics.add_body(BodySpec2d {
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
        })?;

        Ok(Self {
            physics,
            player_body,
            player_pos: start_pos,
            velocity: [0.0, 0.0],
            on_floor: false,
            on_wall: false,
            tile_size: ts,
            elapsed_secs: 0.0,
            accumulator: 0.0,
            steps_total: 0,
            motion_mode,
            wall_hit_count: 0,
            was_on_wall: false,
        })
    }

    pub fn step_fixed(
        &mut self,
        dt: f32,
        move_axis: [f32; 2],
        jump_pressed: bool,
        speed: f32,
    ) -> Result<Play2dStepResult, String> {
        let clamped_dt = if dt.is_finite() && dt > 0.0 {
            dt.min(0.1)
        } else {
            0.0
        };
        self.accumulator += clamped_dt;
        let mut steps_run = 0u32;
        let mut hit_wall_just_now = false;

        let len = (move_axis[0] * move_axis[0] + move_axis[1] * move_axis[1]).sqrt();
        let norm_axis = if len > 1e-4 {
            [move_axis[0] / len, move_axis[1] / len]
        } else {
            [0.0, 0.0]
        };

        while self.accumulator + 1e-6 >= FIXED_PLAY_DT {
            self.accumulator = (self.accumulator - FIXED_PLAY_DT).max(0.0);
            if self.motion_mode == MotionMode2d::Grounded {
                self.velocity[0] = norm_axis[0] * speed;
                if jump_pressed && self.on_floor {
                    self.velocity[1] = 360.0;
                    self.on_floor = false;
                } else {
                    self.velocity[1] = (self.velocity[1] - 900.0 * FIXED_PLAY_DT).max(-640.0);
                }
            } else {
                self.velocity = [norm_axis[0] * speed, norm_axis[1] * speed];
            }
            let desired = [
                self.velocity[0] * FIXED_PLAY_DT,
                self.velocity[1] * FIXED_PLAY_DT,
            ];
            let mv =
                self.physics
                    .move_character_2d(self.player_body, desired, 0.0, FIXED_PLAY_DT)?;
            self.player_pos = mv.pos;

            let hit_y_floor = self.motion_mode == MotionMode2d::Grounded
                && mv.hit_obstacle
                && desired[1] < -1e-4
                && mv.effective_delta[1].abs() < desired[1].abs() * 0.5;
            if hit_y_floor {
                self.on_floor = true;
                self.velocity[1] = 0.0;
            } else if self.motion_mode == MotionMode2d::Grounded {
                self.on_floor = false;
            }

            self.on_wall = mv.hit_obstacle
                && (self.motion_mode == MotionMode2d::Floating
                    || (desired[0].abs() > 1e-4
                        && mv.effective_delta[0].abs() < desired[0].abs() * 0.8));

            self.elapsed_secs += FIXED_PLAY_DT;
            self.steps_total += 1;
            steps_run += 1;
            if self.on_wall && !self.was_on_wall {
                self.wall_hit_count += 1;
                hit_wall_just_now = true;
            }
            self.was_on_wall = self.on_wall;
        }

        Ok(Play2dStepResult {
            pos: self.player_pos,
            velocity: self.velocity,
            on_floor: self.on_floor,
            on_wall: self.on_wall,
            hit_wall_just_now,
            steps_run,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob47_autotile_updates_neighbor_masks_and_erases() {
        let ts = default_tileset_v2("assets/atlas.png", 32, AutoTileMode::Blob47);
        let mut map = ForgeTileMapDoc::default();
        map.paint_autotile(&ts, 1, 1, 2, 2, 2);
        let isolated = map.get_cell(1, 2, 2).unwrap();
        assert_eq!(isolated.mask, 0);
        assert!(map.is_cell_solid(&ts, 1, 2, 2));

        map.paint_autotile(&ts, 1, 1, 3, 2, 2);
        let left = map.get_cell(1, 2, 2).unwrap();
        let right = map.get_cell(1, 3, 2).unwrap();
        assert_ne!(left.mask, 0, "east neighbor must update mask");
        assert_ne!(right.mask, 0, "west neighbor must update mask");

        map.erase_tile(&ts, 1, 1, 3, 2);
        assert_eq!(map.get_cell(1, 2, 2).unwrap().mask, 0);
    }

    #[test]
    fn play2d_world_stops_player_cleanly_at_solid_wall() {
        let ts = default_tileset_v2("assets/atlas.png", 32, AutoTileMode::Blob47);
        let mut map = ForgeTileMapDoc::default();
        // Solid wall column at cx = 3 -> world X = [96, 128]
        for cy in -2..=2 {
            map.paint_tile(1, 3, cy, 4, Some(2));
        }

        let mut world = Play2dWorld::from_tilemap(
            &map,
            &ts,
            [48.0, 16.0],
            [10.0, 10.0],
            MotionMode2d::Floating,
        )
        .unwrap();
        let mut hit_wall = false;
        for _ in 0..90 {
            let step = world
                .step_fixed(FIXED_PLAY_DT, [1.0, 0.0], false, 140.0)
                .unwrap();
            if step.on_wall {
                hit_wall = true;
            }
        }
        assert!(hit_wall, "player should report wall collision");
        assert!(
            world.player_pos[0] <= 86.2,
            "player X={} must not tunnel into wall starting at X=96",
            world.player_pos[0]
        );
    }
}
