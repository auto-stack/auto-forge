//! Character Foundry & Wardrobe/Gear Studio state and canvas preview (`PLAN-031`).

use forge_runtime::character_gear::{
    composite_paperdoll_frame, synthesize_paperdoll_atlas, ForgeCharacterDoc, ForgeItemRegistryDoc,
    GearItemDef, GearSlot, GearStats, ItemQuality, DEFAULT_CHAR_REL, DEFAULT_PAPERDOLL_ATLAS_REL,
    GEAR_TINT_PALETTE, PAPERDOLL_CELL_SIZE,
};
use forge_runtime::sprite_anim2d::FacingDir;
use iced::widget::canvas::{self, Frame, Geometry, Path as CanvasPath, Stroke};
use iced::widget::image::Handle as ImageHandle;
use iced::{mouse, Color, Point, Rectangle, Size};
use image::RgbaImage;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct CharacterStudioState {
    pub foundry_open: bool,
    pub wardrobe_open: bool,
    pub has_persisted_character: bool,
    pub char_doc: ForgeCharacterDoc,
    pub registry: ForgeItemRegistryDoc,
    pub npcs: Vec<ForgeCharacterDoc>,
    pub active_char_id: String,
    pub preview_facing: FacingDir,
    pub preview_frame: usize,
    pub selected_slot: GearSlot,
    pub gear_prompt: String,
    pub layers_atlas: RgbaImage,
    pub status: String,
    gen_counter: u64,
}

impl Default for CharacterStudioState {
    fn default() -> Self {
        let registry = ForgeItemRegistryDoc::default_starter();
        let char_doc =
            ForgeCharacterDoc::from_seed(42, "hero", Some("Aria".to_string()), &registry);
        let layers_atlas = synthesize_paperdoll_atlas(&char_doc, &registry);
        Self {
            foundry_open: false,
            wardrobe_open: false,
            has_persisted_character: false,
            char_doc,
            registry,
            npcs: Vec::new(),
            active_char_id: "hero".to_string(),
            preview_facing: FacingDir::South,
            preview_frame: 0,
            selected_slot: GearSlot::Head,
            gear_prompt: "Frost Knight Helm".to_string(),
            layers_atlas,
            status: "Ready".to_string(),
            gen_counter: 100,
        }
    }
}

impl CharacterStudioState {
    pub fn load_for_project(project_root: &Path) -> Self {
        let registry = ForgeItemRegistryDoc::load_or_default(project_root);
        let persisted_hero = ForgeCharacterDoc::load_if_exists(project_root, DEFAULT_CHAR_REL);
        let has_persisted = persisted_hero.is_some();
        let mut char_doc = persisted_hero.unwrap_or_else(|| {
            ForgeCharacterDoc::from_seed(42, "hero", Some("Aria".to_string()), &registry)
        });
        char_doc.rebuild_rig(&registry);

        let mut npcs = Vec::new();
        for idx in 1..=8 {
            let rel = format!("assets/characters/npc_{idx:02}.char.json");
            if let Some(mut npc) = ForgeCharacterDoc::load_if_exists(project_root, &rel) {
                npc.rebuild_rig(&registry);
                npcs.push(npc);
            }
        }

        let atlas_disk = project_root.join(DEFAULT_PAPERDOLL_ATLAS_REL);
        let layers_atlas = if let Ok(bytes) = fs::read(&atlas_disk) {
            if let Ok(img) = image::load_from_memory(&bytes) {
                img.to_rgba8()
            } else {
                synthesize_paperdoll_atlas(&char_doc, &registry)
            }
        } else {
            synthesize_paperdoll_atlas(&char_doc, &registry)
        };

        Self {
            foundry_open: false,
            wardrobe_open: false,
            has_persisted_character: has_persisted,
            char_doc,
            registry,
            npcs,
            active_char_id: "hero".to_string(),
            preview_facing: FacingDir::South,
            preview_frame: 0,
            selected_slot: GearSlot::Head,
            gear_prompt: "Frost Knight Helm".to_string(),
            layers_atlas,
            status: if has_persisted {
                "Loaded hero character".to_string()
            } else {
                "Ready".to_string()
            },
            gen_counter: 100,
        }
    }

    pub fn refresh_atlas(&mut self) {
        self.char_doc.rebuild_rig(&self.registry);
        self.layers_atlas = synthesize_paperdoll_atlas(&self.char_doc, &self.registry);
    }

    pub fn randomize_seed(&mut self, seed: u64) {
        let id = self.char_doc.id.clone();
        self.char_doc = ForgeCharacterDoc::from_seed(seed, &id, None, &self.registry);
        self.refresh_atlas();
        self.status = format!(
            "Seed #{} ({}, {})",
            seed,
            self.char_doc.appearance.name,
            self.char_doc.appearance.hair_label()
        );
    }

    pub fn randomize_next(&mut self) {
        let next = self.char_doc.appearance.seed.wrapping_add(137).max(1);
        self.randomize_seed(next);
    }

    pub fn step_seed(&mut self, delta: i64) {
        let cur = self.char_doc.appearance.seed as i64;
        let next = (cur + delta).max(1) as u64;
        self.randomize_seed(next);
    }

    pub fn cycle_face(&mut self, delta: i32) {
        let n = (self.char_doc.appearance.face_style as i32 + delta).rem_euclid(4) as u8;
        self.char_doc.appearance.face_style = n;
        self.refresh_atlas();
        self.status = format!("Face: {}", self.char_doc.appearance.face_label());
    }

    pub fn cycle_hair(&mut self, delta: i32) {
        let n = (self.char_doc.appearance.hair_style as i32 + delta).rem_euclid(5) as u8;
        self.char_doc.appearance.hair_style = n;
        self.refresh_atlas();
        self.status = format!("Hair: {}", self.char_doc.appearance.hair_label());
    }

    pub fn set_skin(&mut self, idx: u8) {
        self.char_doc.appearance.skin_tone = idx % 5;
        self.refresh_atlas();
        self.status = format!("Skin tone #{}", self.char_doc.appearance.skin_tone + 1);
    }

    pub fn set_hair_color(&mut self, idx: u8) {
        self.char_doc.appearance.hair_color = idx % 6;
        self.refresh_atlas();
        self.status = format!("Hair color #{}", self.char_doc.appearance.hair_color + 1);
    }

    pub fn set_eye_color(&mut self, idx: u8) {
        self.char_doc.appearance.eye_color = idx % 5;
        self.refresh_atlas();
        self.status = format!("Eye color #{}", self.char_doc.appearance.eye_color + 1);
    }

    pub fn set_body_build(&mut self, idx: u8) {
        self.char_doc.appearance.body_build = idx % 3;
        self.refresh_atlas();
        self.status = format!("Build: {}", self.char_doc.appearance.build_label());
    }

    pub fn adjust_height(&mut self, delta: f32) {
        let h = (self.char_doc.appearance.height_scale + delta).clamp(0.85, 1.15);
        self.char_doc.appearance.height_scale = (h * 100.0).round() / 100.0;
        self.refresh_atlas();
        self.status = format!("Height: {:.2}x", self.char_doc.appearance.height_scale);
    }

    pub fn cycle_facing(&mut self) {
        self.preview_facing = match self.preview_facing {
            FacingDir::South => FacingDir::East,
            FacingDir::East => FacingDir::North,
            FacingDir::North => FacingDir::West,
            _ => FacingDir::South,
        };
    }

    pub fn step_preview_frame(&mut self) {
        self.preview_frame = (self.preview_frame + 1) % 4;
    }

    pub fn generate_batch_npcs(
        &mut self,
        project_root: &Path,
        count: usize,
    ) -> Result<usize, String> {
        let base = self.char_doc.appearance.seed.wrapping_add(1000);
        let batch = ForgeCharacterDoc::batch_generate_npcs(base, count, &self.registry);
        for npc in &batch {
            let rel = format!("assets/characters/{}.char.json", npc.id);
            npc.save_to(project_root, &rel)?;
        }
        let n = batch.len();
        self.npcs = batch;
        self.status = format!("Generated & saved {n} NPCs");
        Ok(n)
    }

    pub fn select_character(&mut self, project_root: &Path, id: &str) {
        if id == "hero" {
            self.active_char_id = "hero".to_string();
            self.char_doc =
                ForgeCharacterDoc::load_or_default(project_root, DEFAULT_CHAR_REL, &self.registry);
            self.refresh_atlas();
            self.status = format!("Selected hero: {}", self.char_doc.appearance.name);
        } else if let Some(npc) = self.npcs.iter().find(|n| n.id == id).cloned() {
            self.active_char_id = npc.id.clone();
            self.char_doc = npc;
            self.refresh_atlas();
            self.status = format!(
                "Selected {}: {}",
                self.char_doc.id, self.char_doc.appearance.name
            );
        }
    }

    pub fn select_slot(&mut self, slot: GearSlot) {
        self.selected_slot = slot;
        self.status = format!("Slot: {}", slot.label());
    }

    pub fn equipped_for_selected(&self) -> Option<&GearItemDef> {
        let id = self.char_doc.equipped.get(&self.selected_slot)?;
        self.registry.get(id)
    }

    pub fn equip_item(&mut self, item_id: &str) {
        if let Some(item) = self.registry.get(item_id).cloned() {
            self.char_doc
                .equipped
                .insert(item.slot, item.item.id.clone());
            self.selected_slot = item.slot;
            self.refresh_atlas();
            self.status = format!("Equipped {}", item.item.name);
        }
    }

    pub fn unequip_slot(&mut self, slot: GearSlot) {
        self.char_doc.equipped.remove(&slot);
        self.refresh_atlas();
        self.status = format!("Unequipped {}", slot.label());
    }

    pub fn generate_gear_for_slot(&mut self) {
        self.gen_counter = self.gen_counter.wrapping_add(17);
        let seed = self.char_doc.appearance.seed.wrapping_add(self.gen_counter);
        let item =
            ForgeItemRegistryDoc::generate_for_style(self.selected_slot, &self.gear_prompt, seed);
        let name = item.item.name.clone();
        let id = item.item.id.clone();
        self.registry.upsert(item);
        self.char_doc.equipped.insert(self.selected_slot, id);
        self.refresh_atlas();
        self.status = format!("Forged & equipped {name}");
    }

    pub fn set_equipped_tint(&mut self, preset_idx: usize) {
        let (label, rgba) = GEAR_TINT_PALETTE[preset_idx % GEAR_TINT_PALETTE.len()];
        let Some(id) = self.char_doc.equipped.get(&self.selected_slot).cloned() else {
            self.status = format!("No item equipped in {}", self.selected_slot.label());
            return;
        };
        if let Some(item) = self.registry.get_mut(&id) {
            item.tint = rgba;
        }
        self.char_doc.rebuild_rig(&self.registry);
        self.status = format!("{} tint -> {}", self.selected_slot.label(), label);
    }

    pub fn adjust_equipped_stat(&mut self, stat: &str, delta: i32) {
        let Some(id) = self.char_doc.equipped.get(&self.selected_slot).cloned() else {
            self.status = format!("No item in {}", self.selected_slot.label());
            return;
        };
        if let Some(item) = self.registry.get_mut(&id) {
            match stat {
                "atk" => item.stats.atk = (item.stats.atk + delta).clamp(0, 999),
                "def" => item.stats.def = (item.stats.def + delta).clamp(0, 999),
                "spd" => item.stats.spd = (item.stats.spd + delta).clamp(-20, 99),
                "hp" => item.stats.hp = (item.stats.hp + delta).clamp(0, 2000),
                _ => {}
            }
            self.status = format!(
                "{}: ATK {} DEF {} SPD {} HP {}",
                item.item.name, item.stats.atk, item.stats.def, item.stats.spd, item.stats.hp
            );
        }
    }

    pub fn cycle_equipped_quality(&mut self) {
        let Some(id) = self.char_doc.equipped.get(&self.selected_slot).cloned() else {
            return;
        };
        if let Some(item) = self.registry.get_mut(&id) {
            item.quality = match item.quality {
                ItemQuality::Normal => ItemQuality::Silver,
                ItemQuality::Silver => ItemQuality::Gold,
                ItemQuality::Gold => ItemQuality::Iridium,
                ItemQuality::Iridium => ItemQuality::Normal,
            };
            self.status = format!("{} quality: {:?}", item.item.name, item.quality);
        }
    }

    pub fn total_stats(&self) -> GearStats {
        self.char_doc.total_stats(&self.registry)
    }

    pub fn composite_handle(&self, frame_idx: usize, facing: FacingDir) -> ImageHandle {
        let frame =
            composite_paperdoll_frame(&self.char_doc.rig, &self.layers_atlas, frame_idx, facing);
        ImageHandle::from_rgba(PAPERDOLL_CELL_SIZE, PAPERDOLL_CELL_SIZE, frame.into_raw())
    }

    pub fn save_all(&mut self, project_root: &Path) -> Result<(), String> {
        self.refresh_atlas();
        self.registry.save(project_root)?;
        let rel = if self.active_char_id == "hero" {
            DEFAULT_CHAR_REL.to_string()
        } else {
            format!("assets/characters/{}.char.json", self.active_char_id)
        };
        self.char_doc.save_to(project_root, &rel)?;
        if self.active_char_id != "hero" && !project_root.join(DEFAULT_CHAR_REL).is_file() {
            let mut hero_copy = self.char_doc.clone();
            hero_copy.id = "hero".to_string();
            hero_copy.save_to(project_root, DEFAULT_CHAR_REL)?;
        }

        let atlas_path = project_root.join(DEFAULT_PAPERDOLL_ATLAS_REL);
        if let Some(parent) = atlas_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create sprites dir: {e}"))?;
        }
        self.layers_atlas
            .save(&atlas_path)
            .map_err(|e| format!("save paperdoll atlas: {e}"))?;
        self.has_persisted_character = true;
        self.status = format!(
            "Saved {} + {} gear items",
            self.char_doc.appearance.name,
            self.char_doc.equipped.len()
        );
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct PaperDollPreviewCanvas {
    pub frame_handle: ImageHandle,
}

impl PaperDollPreviewCanvas {
    pub fn from_state(state: &CharacterStudioState) -> Self {
        Self {
            frame_handle: state.composite_handle(state.preview_frame, state.preview_facing),
        }
    }
}

impl<Message> canvas::Program<Message, iced::Theme, iced_wgpu::Renderer>
    for PaperDollPreviewCanvas
{
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced_wgpu::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry<iced_wgpu::Renderer>> {
        let mut frame = Frame::new(renderer, bounds.size());
        frame.fill_rectangle(
            Point::ORIGIN,
            bounds.size(),
            Color::from_rgb(0.08, 0.10, 0.14),
        );

        let cell = 16.0;
        let cols = (bounds.width / cell).ceil() as i32;
        let rows = (bounds.height / cell).ceil() as i32;
        for r in 0..rows {
            for c in 0..cols {
                if (r + c) % 2 == 1 {
                    frame.fill_rectangle(
                        Point::new(c as f32 * cell, r as f32 * cell),
                        Size::new(cell, cell),
                        Color::from_rgb(0.11, 0.14, 0.19),
                    );
                }
            }
        }

        let draw_size = (bounds.width.min(bounds.height) * 0.78).max(48.0);
        let left = (bounds.width - draw_size) * 0.5;
        let top = (bounds.height - draw_size) * 0.5;
        let rect = Rectangle::new(Point::new(left, top), Size::new(draw_size, draw_size));

        // Ground shadow ellipse
        frame.fill(
            &CanvasPath::circle(
                Point::new(bounds.width * 0.5, top + draw_size * 0.87),
                draw_size * 0.16,
            ),
            Color::from_rgba(0.0, 0.0, 0.0, 0.35),
        );

        frame.draw_image(rect, &self.frame_handle);

        // Foot anchor crosshair
        let ax = bounds.width * 0.5;
        let ay = top + draw_size * 0.88;
        let cross = Stroke::default()
            .with_color(Color::from_rgb(0.98, 0.82, 0.24))
            .with_width(1.5);
        frame.stroke(
            &CanvasPath::line(Point::new(ax - 7.0, ay), Point::new(ax + 7.0, ay)),
            cross,
        );
        frame.stroke(
            &CanvasPath::line(Point::new(ax, ay - 7.0), Point::new(ax, ay + 7.0)),
            cross,
        );

        vec![frame.into_geometry()]
    }
}
