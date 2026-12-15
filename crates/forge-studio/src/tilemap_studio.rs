//! TileSet Studio & In-Canvas TileMap/AutoTile editor state for `forge-studio`.

use agp::render2d::tileset::{AutoTileMode, TileSetV2};
use forge_runtime::{
    default_tileset_v2, load_tileset_or_default, rebuild_tileset_for_settings, ForgeTileMapDoc,
    MotionMode2d, DEFAULT_TILEMAP_REL, DEFAULT_TILESET_REL,
};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileTool {
    Brush,
    AutoTile,
    Erase,
    Eyedrop,
}

#[derive(Clone, Debug)]
pub struct TileMapEditorState {
    pub active_paint: bool,
    pub tileset_modal_open: bool,
    pub tool: TileTool,
    pub selected_tile_id: u32,
    pub selected_terrain: u8,
    pub selected_layer: usize,
    pub tile_px: u32,
    pub autotile_mode: AutoTileMode,
    pub motion_mode: MotionMode2d,
    pub tileset: TileSetV2,
    pub tilemap: ForgeTileMapDoc,
    pub undo_stack: Vec<ForgeTileMapDoc>,
    pub redo_stack: Vec<ForgeTileMapDoc>,
    pub dirty: bool,
    pub status: String,
}

impl Default for TileMapEditorState {
    fn default() -> Self {
        let tile_px = 32;
        let autotile_mode = AutoTileMode::Blob47;
        Self {
            active_paint: false,
            tileset_modal_open: false,
            tool: TileTool::AutoTile,
            selected_tile_id: 4,
            selected_terrain: 2,
            selected_layer: 1,
            tile_px,
            autotile_mode,
            motion_mode: MotionMode2d::Floating,
            tileset: default_tileset_v2("assets/atlas.png", tile_px, autotile_mode),
            tilemap: ForgeTileMapDoc::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            dirty: false,
            status: String::new(),
        }
    }
}

impl TileMapEditorState {
    pub fn load_for_project(project_root: &Path) -> Self {
        let tileset = load_tileset_or_default(project_root, DEFAULT_TILESET_REL);
        let tilemap = ForgeTileMapDoc::load_or_default(project_root, DEFAULT_TILEMAP_REL);
        let tile_px = tileset.tile_px.unwrap_or(32);
        let autotile_mode = tileset
            .terrain_set(1)
            .map(|s| s.mode)
            .unwrap_or(AutoTileMode::Blob47);
        Self {
            active_paint: false,
            tileset_modal_open: false,
            tool: TileTool::AutoTile,
            selected_tile_id: 4,
            selected_terrain: 2,
            selected_layer: if tilemap.layers.len() > 1 { 1 } else { 0 },
            tile_px,
            autotile_mode,
            motion_mode: MotionMode2d::Floating,
            tileset,
            tilemap,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            dirty: false,
            status: String::new(),
        }
    }

    pub fn apply_at(&mut self, cx: i32, cy: i32) {
        if self.tool == TileTool::Eyedrop {
            if let Some((tid, terr)) = self.tilemap.pick_tile(self.selected_layer, cx, cy) {
                self.selected_tile_id = tid;
                if let Some(t) = terr {
                    self.selected_terrain = t;
                }
                self.status = format!("Picked tile #{tid} at ({cx}, {cy})");
            } else {
                self.status = format!("Empty cell at ({cx}, {cy})");
            }
            return;
        }

        self.undo_stack.push(self.tilemap.clone());
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();

        match self.tool {
            TileTool::Brush => {
                self.tilemap
                    .paint_tile(self.selected_layer, cx, cy, self.selected_tile_id, None);
                self.status = format!("Painted tile #{} at ({cx}, {cy})", self.selected_tile_id);
            }
            TileTool::AutoTile => {
                self.tilemap.paint_autotile(
                    &self.tileset,
                    1,
                    self.selected_layer,
                    cx,
                    cy,
                    self.selected_terrain,
                );
                let mask = self
                    .tilemap
                    .get_cell(self.selected_layer, cx, cy)
                    .map(|c| c.mask)
                    .unwrap_or(0);
                self.status = format!(
                    "AutoTile terrain {} at ({cx}, {cy}) mask={mask}",
                    self.selected_terrain
                );
            }
            TileTool::Erase => {
                self.tilemap
                    .erase_tile(&self.tileset, 1, self.selected_layer, cx, cy);
                self.status = format!("Erased cell ({cx}, {cy})");
            }
            TileTool::Eyedrop => {}
        }
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.tilemap.clone());
        self.tilemap = prev;
        self.dirty = true;
        self.status = "Undid tile edit".to_string();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.tilemap.clone());
        self.tilemap = next;
        self.dirty = true;
        self.status = "Redid tile edit".to_string();
        true
    }

    pub fn set_tile_px(&mut self, px: u32) {
        self.tile_px = px.clamp(16, 64);
        self.tilemap.tile_size = self.tile_px as f32;
        self.tileset =
            rebuild_tileset_for_settings(&self.tileset, self.tile_px, self.autotile_mode);
        self.dirty = true;
        self.status = format!("TileSet grid: {}px", self.tile_px);
    }

    pub fn set_autotile_mode(&mut self, mode: AutoTileMode) {
        self.autotile_mode = mode;
        self.tileset =
            rebuild_tileset_for_settings(&self.tileset, self.tile_px, self.autotile_mode);
        self.dirty = true;
        self.status = format!("AutoTile mode updated: {:?}", mode);
    }

    pub fn toggle_selected_tile_solid(&mut self) {
        if let Some(tile) = self.tileset.tile_mut(self.selected_tile_id) {
            tile.solid = !tile.solid;
            tile.collider_height = if tile.solid { 1.0 } else { 0.0 };
            self.status = format!("Tile #{} ({}) solid={}", tile.id, tile.name, tile.solid);
            self.dirty = true;
        }
    }

    pub fn selected_tile_solid(&self) -> bool {
        self.tileset
            .tile(self.selected_tile_id)
            .map(|t| t.solid)
            .unwrap_or(false)
    }

    pub fn save_tileset(&mut self, project_root: &Path) -> Result<(), String> {
        let ts_path = project_root.join(DEFAULT_TILESET_REL);
        self.tileset.save(&ts_path)?;
        self.status = format!("Saved {}", DEFAULT_TILESET_REL);
        Ok(())
    }

    pub fn save_all(&mut self, project_root: &Path) -> Result<(), String> {
        self.tileset.save(&project_root.join(DEFAULT_TILESET_REL))?;
        self.tilemap.save(project_root, DEFAULT_TILEMAP_REL)?;
        self.dirty = false;
        self.status = format!("Saved {} + {}", DEFAULT_TILESET_REL, DEFAULT_TILEMAP_REL);
        Ok(())
    }
}
