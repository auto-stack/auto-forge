//! Sync editor-owned files after explicit saves. Never overwrite the committed
//! revision digests, which also establish the provenance of licensed assets.
use super::*;

impl StudioRuntime {
    pub(super) fn cache_saved_asset(&mut self, rel: String, bytes: Vec<u8>) {
        let project = &mut self.session.project;
        if project.asset_files.get(&rel) == Some(&bytes) {
            return;
        }
        self.workbench
            .note_asset_write(&project.revision, &rel, &bytes);
        if rel.to_ascii_lowercase().ends_with(".png") {
            self.product_ui.sprite_cache_rev = u64::MAX;
        }
        project.asset_files.insert(rel, bytes);
    }

    pub(super) fn sync_tilemap_project_assets(&mut self) {
        let root = self.session.project.roots.root.clone();
        for rel in [
            forge_runtime::tilemap2d::DEFAULT_TILESET_REL,
            forge_runtime::tilemap2d::DEFAULT_TILEMAP_REL,
        ] {
            if let Ok(bytes) = std::fs::read(root.join(rel)) {
                self.cache_saved_asset(rel.to_string(), bytes);
            }
        }
    }

    pub(super) fn sync_anim_project_assets(&mut self) {
        let root = self.session.project.roots.root.clone();
        let sheet_rel = self.anim_studio.doc.spritesheet_path.clone();
        for rel in [
            DEFAULT_ANIM_REL,
            DEFAULT_GENERATED_SHEET_REL,
            sheet_rel.as_str(),
        ] {
            if let Ok(bytes) = std::fs::read(root.join(rel)) {
                self.cache_saved_asset(rel.to_string(), bytes);
            }
        }
    }

    pub(super) fn sync_char_project_assets(&mut self) {
        let root = self.session.project.roots.root.clone();
        for rel in [
            DEFAULT_CHAR_REL,
            DEFAULT_ITEM_REGISTRY_REL,
            DEFAULT_PAPERDOLL_ATLAS_REL,
        ] {
            if let Ok(bytes) = std::fs::read(root.join(rel)) {
                self.cache_saved_asset(rel.to_string(), bytes);
            }
        }
        let npc_paths = self
            .char_studio
            .npcs
            .iter()
            .map(|npc| format!("assets/characters/{}.char.json", npc.id))
            .collect::<Vec<_>>();
        for rel in npc_paths {
            if let Ok(bytes) = std::fs::read(root.join(&rel)) {
                self.cache_saved_asset(rel, bytes);
            }
        }
    }

    pub(super) fn sync_rig_project_assets(&mut self) {
        let root = self.session.project.roots.root.clone();
        for rel in [DEFAULT_RIG_REL, DEFAULT_BAKED_RIG_SHEET_REL] {
            if let Ok(bytes) = std::fs::read(root.join(rel)) {
                self.cache_saved_asset(rel.to_string(), bytes);
            }
        }
    }

    pub(super) fn sync_fx_input_assets(&mut self) {
        let root = self.session.project.roots.root.clone();
        for rel in [
            DEFAULT_FX_DOC_REL,
            DEFAULT_INPUT_MAP_REL,
            DEFAULT_AUDIO_MAP_REL,
        ] {
            if let Ok(bytes) = std::fs::read(root.join(rel)) {
                self.cache_saved_asset(rel.to_string(), bytes);
            }
        }
        let paths = self
            .fx_studio
            .audio_doc
            .bindings
            .iter()
            .map(|binding| binding.asset_rel.clone())
            .collect::<Vec<_>>();
        for asset_rel in paths {
            if let Ok(bytes) = std::fs::read(root.join(&asset_rel)) {
                let _ = self.audio.load_bytes(&asset_rel, bytes.clone());
                self.cache_saved_asset(asset_rel, bytes);
            }
        }
        if let Ok(bytes) = std::fs::read(root.join(&self.fx_studio.audio_doc.bgm_asset_rel)) {
            let _ = self
                .audio
                .load_bytes(&self.fx_studio.audio_doc.bgm_asset_rel, bytes.clone());
            self.cache_saved_asset(self.fx_studio.audio_doc.bgm_asset_rel.clone(), bytes);
        }
    }

    /// Never ship a previous on-disk version after a failed product save.
    pub(super) fn prepare_current_product(&mut self) -> Result<(), String> {
        if self.session.live.profile == ProjectProfileKind::Scene2D {
            let root = self.session.project.roots.root.clone();
            if self.tilemap.tilemap.tile_count() > 0 || self.tilemap.dirty {
                self.tilemap.save_all(&root)?;
            }
            self.sync_tilemap_project_assets();
            self.anim_studio.save(&root)?;
            self.sync_anim_project_assets();
            if self.char_studio.has_persisted_character || root.join(DEFAULT_CHAR_REL).is_file() {
                self.char_studio.save_all(&root)?;
                self.sync_char_project_assets();
            }
            if self.rig_studio.has_persisted_rig || root.join(DEFAULT_RIG_REL).is_file() {
                self.rig_studio.save_all(&root)?;
                self.sync_rig_project_assets();
            }
            if self.fx_studio.has_persisted_fx || root.join(DEFAULT_FX_DOC_REL).is_file() {
                self.fx_studio.save_fx(&root)?;
            }
            if self.fx_studio.has_persisted_input
                || self.fx_studio.has_persisted_audio
                || root.join(DEFAULT_INPUT_MAP_REL).is_file()
                || root.join(DEFAULT_AUDIO_MAP_REL).is_file()
            {
                self.fx_studio.save_input_and_audio(&root)?;
            }
            self.sync_fx_input_assets();
            let gp_path = root.join(DEFAULT_GAMEPLAY2D_REL);
            if gp_path.is_file() {
                let bytes = std::fs::read(&gp_path)
                    .map_err(|e| format!("Read {}: {e}", gp_path.display()))?;
                self.cache_saved_asset(DEFAULT_GAMEPLAY2D_REL.to_string(), bytes);
            }
        } else if self.session.live.profile == ProjectProfileKind::View3d {
            let root = self.session.project.roots.root.clone();
            if self.gameplay3d_studio.has_persisted_doc
                || root.join(DEFAULT_GAMEPLAY3D_REL).is_file()
            {
                self.gameplay3d_studio.save_to_project(&root)?;
            }
            let gp3d_path = root.join(DEFAULT_GAMEPLAY3D_REL);
            if gp3d_path.is_file() {
                let bytes = std::fs::read(&gp3d_path)
                    .map_err(|e| format!("Read {}: {e}", gp3d_path.display()))?;
                self.cache_saved_asset(DEFAULT_GAMEPLAY3D_REL.to_string(), bytes);
            }
            let audio_dir = root.join("assets/audio");
            if audio_dir.is_dir() {
                let entries = std::fs::read_dir(&audio_dir).map_err(|e| e.to_string())?;
                for ent in entries {
                    let ent = ent.map_err(|e| e.to_string())?;
                    let p = ent.path();
                    if p.is_file() {
                        let bytes =
                            std::fs::read(&p).map_err(|e| format!("Read {}: {e}", p.display()))?;
                        let rel = format!("assets/audio/{}", ent.file_name().to_string_lossy());
                        self.cache_saved_asset(rel, bytes);
                    }
                }
            }
        } else if self.session.live.profile == ProjectProfileKind::UiWidget {
            let root = self.session.project.roots.root.clone();
            let path = root.join(DEFAULT_APP_DATA_REL);
            self.app_checkpoint.save_changes(&self.app_data)?;
            let bytes =
                std::fs::read(&path).map_err(|e| format!("Read {}: {e}", path.display()))?;
            self.cache_saved_asset(DEFAULT_APP_DATA_REL.to_string(), bytes);
        }
        Ok(())
    }
}
