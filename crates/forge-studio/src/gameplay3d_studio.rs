//! PLAN-040: Menu-driven 3D Gameplay & Atmosphere Studio state and persistence.

use forge_runtime::{
    load_gameplay3d_doc, project_has_gameplay3d_doc, save_gameplay3d_doc, Atmosphere3dPreset,
    Collectible3dDef, Collectible3dKind, ForgeGameplay3dDoc, DEFAULT_GAMEPLAY3D_REL,
};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Gameplay3dStudioState {
    pub modal_open: bool,
    pub doc: ForgeGameplay3dDoc,
    pub has_persisted_doc: bool,
    pub status: String,
}

impl Default for Gameplay3dStudioState {
    fn default() -> Self {
        Self {
            modal_open: false,
            doc: ForgeGameplay3dDoc::skybeacon_preset(),
            has_persisted_doc: false,
            status: "Preset ready (save to persist default.gameplay3d.json)".into(),
        }
    }
}

impl Gameplay3dStudioState {
    pub fn load_for_project(project_root: &Path) -> Self {
        if let Some(doc) = load_gameplay3d_doc(project_root) {
            Self {
                modal_open: false,
                doc,
                has_persisted_doc: project_has_gameplay3d_doc(project_root),
                status: format!("Loaded {}", DEFAULT_GAMEPLAY3D_REL),
            }
        } else {
            Self::default()
        }
    }

    pub fn add_crystal(&mut self) {
        let idx = self.doc.collectibles.len() + 1;
        let offset_x = match idx % 3 {
            0 => -2.2,
            1 => 2.2,
            _ => 0.0,
        };
        let offset_z = -0.6 - (idx as f32) * 0.7;
        self.doc.collectibles.push(Collectible3dDef {
            id: format!("crystal_custom_{idx}"),
            kind: Collectible3dKind::Crystal,
            pos: [offset_x, 0.75, offset_z],
            radius: 1.15,
            points: 250,
        });
        self.status = format!("Crystals: {} (unsaved)", self.doc.collectibles.len());
    }

    pub fn remove_last_crystal(&mut self) {
        if self.doc.collectibles.len() > 1 {
            self.doc.collectibles.pop();
            self.status = format!("Crystals: {} (unsaved)", self.doc.collectibles.len());
        } else {
            self.status = "At least 1 crystal is required".into();
        }
    }

    pub fn adjust_hazard_speed(&mut self, delta: f32) {
        for h in &mut self.doc.hazards {
            h.speed = (h.speed + delta).clamp(0.5, 8.0);
        }
        let spd = self.doc.hazards.first().map(|h| h.speed).unwrap_or(0.0);
        self.status = format!("Patrol speed: {:.1} m/s", spd);
    }

    pub fn cycle_max_hp(&mut self) {
        self.doc.max_hp = match self.doc.max_hp {
            ..=2 => 3,
            3 => 5,
            _ => 2,
        };
        self.status = format!("Max HP: {}", self.doc.max_hp);
    }

    pub fn set_atmosphere(&mut self, preset: Atmosphere3dPreset) {
        self.doc.atmosphere = preset;
        self.status = format!("Atmosphere: {}", preset.label());
    }

    pub fn save_to_project(&mut self, project_root: &Path) -> Result<String, String> {
        save_gameplay3d_doc(project_root, &self.doc)?;
        self.has_persisted_doc = true;
        self.status = format!("Saved {}", DEFAULT_GAMEPLAY3D_REL);
        Ok(DEFAULT_GAMEPLAY3D_REL.to_string())
    }
}
