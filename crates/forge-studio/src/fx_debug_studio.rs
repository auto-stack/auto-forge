//! FX & Lighting Studio, InputMap/Audio modal state, and Play Debug Overlay types (`PLAN-033`).

use agp::input2d::InputMapDoc;
use agp::render2d::particles2d::ParticleEmitter2d;
use forge_runtime::fx_input_audio::{
    load_audio_map_or_default, load_fx_doc_or_default, load_input_map_or_default,
    project_has_audio_map, project_has_fx_doc, project_has_input_map, rebind_action_primary,
    save_audio_map, save_fx_doc, save_input_map, ForgeAudioEventMapDoc, ForgeFxLightingDoc,
    ForgePointLightDef, Fx2dPresetKind,
};
use iced::widget::canvas::{self, Frame, Geometry, Path as CanvasPath, Stroke};
use iced::{mouse, Color, Point, Rectangle, Size};
use std::path::Path;

/// Live Play-mode telemetry and collider wireframe state toggled via `F3` (`TogglePlayDebug`).
#[derive(Clone, Debug)]
pub struct PlayDebugSnapshot {
    pub enabled: bool,
    pub fps: f32,
    pub frame_ms: f32,
    pub step_count: u64,
    pub world_pos: [f32; 2],
    pub velocity: [f32; 2],
    pub move_vec: [f32; 2],
    pub grounded: bool,
    pub anim_clip: String,
    pub facing: String,
    pub active_particles: usize,
    pub time_of_day: f32,
    pub ambient_rgb: [f32; 3],
    /// `(center_x, center_y, width, height)` in 2D world coordinates.
    pub collider_boxes: Vec<[f32; 4]>,
    pub recent_events: Vec<String>,
}

impl Default for PlayDebugSnapshot {
    fn default() -> Self {
        Self {
            enabled: false,
            fps: 60.0,
            frame_ms: 16.67,
            step_count: 0,
            world_pos: [0.0, 0.0],
            velocity: [0.0, 0.0],
            move_vec: [0.0, 0.0],
            grounded: true,
            anim_clip: "idle".to_string(),
            facing: "Down".to_string(),
            active_particles: 0,
            time_of_day: 0.5,
            ambient_rgb: [1.0, 1.0, 1.0],
            collider_boxes: Vec::new(),
            recent_events: Vec::new(),
        }
    }
}

impl PlayDebugSnapshot {
    pub fn push_event(&mut self, msg: impl Into<String>) {
        self.recent_events.push(msg.into());
        if self.recent_events.len() > 6 {
            let drain = self.recent_events.len() - 6;
            self.recent_events.drain(0..drain);
        }
    }
}

#[derive(Clone, Debug)]
pub struct FxInputStudioState {
    pub fx_modal_open: bool,
    pub input_modal_open: bool,
    pub has_persisted_fx: bool,
    pub has_persisted_input: bool,
    pub has_persisted_audio: bool,
    pub fx_doc: ForgeFxLightingDoc,
    pub input_doc: InputMapDoc,
    pub audio_doc: ForgeAudioEventMapDoc,
    pub emitter: Option<ParticleEmitter2d>,
    pub selected_action: String,
    pub rebind_key_input: String,
    pub status: String,
}

impl Default for FxInputStudioState {
    fn default() -> Self {
        let fx_doc = ForgeFxLightingDoc::default();
        let mut emitter = fx_doc.build_emitter();
        if let Some(em) = emitter.as_mut() {
            for _ in 0..16 {
                em.step(1.0 / 30.0);
            }
        }
        Self {
            fx_modal_open: false,
            input_modal_open: false,
            has_persisted_fx: false,
            has_persisted_input: false,
            has_persisted_audio: false,
            fx_doc,
            input_doc: InputMapDoc::default(),
            audio_doc: ForgeAudioEventMapDoc::default(),
            emitter,
            selected_action: "jump".to_string(),
            rebind_key_input: "Space".to_string(),
            status: "FX & Input ready".to_string(),
        }
    }
}

impl FxInputStudioState {
    pub fn load_for_project(project_root: &Path) -> Self {
        let has_fx = project_has_fx_doc(project_root);
        let has_input = project_has_input_map(project_root);
        let has_audio = project_has_audio_map(project_root);
        let fx_doc = load_fx_doc_or_default(project_root);
        let input_doc = load_input_map_or_default(project_root);
        let audio_doc = load_audio_map_or_default(project_root);
        let mut emitter = fx_doc.build_emitter();
        if let Some(em) = emitter.as_mut() {
            for _ in 0..16 {
                em.step(1.0 / 30.0);
            }
        }
        Self {
            fx_modal_open: false,
            input_modal_open: false,
            has_persisted_fx: has_fx,
            has_persisted_input: has_input,
            has_persisted_audio: has_audio,
            fx_doc,
            input_doc,
            audio_doc,
            emitter,
            selected_action: "jump".to_string(),
            rebind_key_input: "Space".to_string(),
            status: if has_fx || has_input || has_audio {
                "Loaded FX & Input config".to_string()
            } else {
                "FX & Input ready".to_string()
            },
        }
    }

    pub fn step_preview(&mut self, dt: f32) {
        let dt = dt.clamp(1.0 / 240.0, 0.1);
        if self.fx_doc.day_night_auto {
            self.fx_doc.time_of_day = (self.fx_doc.time_of_day + dt * 0.04).rem_euclid(1.0);
        }
        if self.emitter.is_none() && self.fx_doc.preset != Fx2dPresetKind::None {
            self.emitter = self.fx_doc.build_emitter();
        }
        if let Some(em) = self.emitter.as_mut() {
            em.step(dt);
        }
    }

    pub fn set_preset(&mut self, preset: Fx2dPresetKind) {
        self.fx_doc.preset = preset;
        self.emitter = self.fx_doc.build_emitter();
        if let Some(em) = self.emitter.as_mut() {
            for _ in 0..16 {
                em.step(1.0 / 30.0);
            }
        }
        self.status = format!("Preset -> {}", preset.label());
    }

    pub fn set_time_of_day(&mut self, t_01: f32) {
        self.fx_doc.time_of_day = t_01.rem_euclid(1.0);
        self.fx_doc.ambient_enabled = true;
        self.status = format!("Time of day {:.0}%", self.fx_doc.time_of_day * 100.0);
    }

    pub fn add_torch_light(&mut self) {
        let idx = self.fx_doc.lights.len() + 1;
        let offset = ((idx as f32) * 0.7 - 1.4).clamp(-3.2, 3.2);
        self.fx_doc.lights.push(ForgePointLightDef {
            id: format!("torch_{idx}"),
            position: [offset, ((idx % 2) as f32 - 0.5) * 1.2],
            radius: 2.6,
            color: [1.0, 0.70, 0.30],
            intensity: 1.1,
        });
        self.status = format!("Lights: {}", self.fx_doc.lights.len());
    }

    pub fn clear_extra_lights(&mut self) {
        self.fx_doc.lights.truncate(1);
        self.status = format!("Lights: {}", self.fx_doc.lights.len());
    }

    pub fn rebind_selected_action(&mut self, key_text: &str) {
        let trimmed = key_text.trim();
        if trimmed.is_empty() {
            self.status = "Enter key code (e.g. Space, KeyJ, KeyF)".to_string();
            return;
        }
        rebind_action_primary(&mut self.input_doc, &self.selected_action, trimmed);
        self.status = format!("Bound {} -> {}", self.selected_action, trimmed);
    }

    pub fn save_fx(&mut self, project_root: &Path) -> Result<String, String> {
        let path = save_fx_doc(project_root, &self.fx_doc)?;
        self.has_persisted_fx = true;
        self.status = format!(
            "Saved {}",
            path.file_name().and_then(|s| s.to_str()).unwrap_or("fx2d")
        );
        Ok(self.status.clone())
    }

    pub fn save_input_and_audio(&mut self, project_root: &Path) -> Result<String, String> {
        save_input_map(project_root, &self.input_doc)?;
        save_audio_map(project_root, &self.audio_doc)?;
        self.has_persisted_input = true;
        self.has_persisted_audio = true;
        self.status = "Saved inputmap + sfx_events".to_string();
        Ok(self.status.clone())
    }
}

/// Interactive preview canvas inside `FX & Lighting Studio` modal.
#[derive(Clone, Debug)]
pub struct FxPreviewCanvas {
    pub doc: ForgeFxLightingDoc,
    pub emitter: Option<ParticleEmitter2d>,
}

impl<Message> canvas::Program<Message, iced::Theme, iced_wgpu::Renderer> for FxPreviewCanvas {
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
        let mod_sample = self.doc.day_night_sample();
        let ambient = if self.doc.ambient_enabled {
            mod_sample.ambient
        } else {
            [0.85, 0.88, 0.94]
        };

        // Backdrop tinted by `DayNightCurve2D::stardew_default`
        frame.fill_rectangle(
            Point::ORIGIN,
            bounds.size(),
            Color::from_rgb(
                (0.14 * ambient[0]).clamp(0.02, 0.85),
                (0.18 * ambient[1]).clamp(0.03, 0.88),
                (0.24 * ambient[2]).clamp(0.05, 0.94),
            ),
        );

        let cx = bounds.width * 0.5;
        let cy = bounds.height * 0.52;
        let scale = (bounds.width / 10.0).min(bounds.height / 6.5).max(20.0);

        // Floor grid lines
        let grid_stroke = Stroke::default()
            .with_color(Color::from_rgba(0.65, 0.78, 0.95, 0.14))
            .with_width(1.0);
        for i in -4..=4 {
            let x = cx + i as f32 * scale;
            frame.stroke(
                &CanvasPath::line(Point::new(x, 0.0), Point::new(x, bounds.height)),
                grid_stroke,
            );
        }
        for j in -2..=2 {
            let y = cy + j as f32 * scale;
            frame.stroke(
                &CanvasPath::line(Point::new(0.0, y), Point::new(bounds.width, y)),
                grid_stroke,
            );
        }

        // Point lights (layered radial discs)
        for light in &self.doc.lights {
            let lx = cx + light.position[0] * scale;
            let ly = cy - light.position[1] * scale;
            let rad_px = (light.radius * scale * 0.85).max(16.0);
            for (mul, alpha) in [(1.0f32, 0.14f32), (0.62, 0.24), (0.30, 0.42)] {
                frame.fill(
                    &CanvasPath::circle(Point::new(lx, ly), rad_px * mul),
                    Color::from_rgba(
                        light.color[0].clamp(0.0, 1.0),
                        light.color[1].clamp(0.0, 1.0),
                        light.color[2].clamp(0.0, 1.0),
                        (alpha * light.intensity.clamp(0.2, 2.0)).clamp(0.04, 0.65),
                    ),
                );
            }
            frame.fill(
                &CanvasPath::circle(Point::new(lx, ly), 4.0),
                Color::from_rgb(1.0, 0.94, 0.74),
            );
        }

        // Particles from `agp::render2d::particles2d::ParticleEmitter2d`
        if let Some(em) = &self.emitter {
            for p in em.particles() {
                let px = cx + p.pos[0] * scale;
                let py = cy - p.pos[1] * scale;
                let life_u = (p.age / p.max_age.max(0.01)).clamp(0.0, 1.0);
                let c0 = em.config.color_start;
                let c1 = em.config.color_end;
                let col = Color::from_rgba(
                    c0[0] + (c1[0] - c0[0]) * life_u,
                    c0[1] + (c1[1] - c0[1]) * life_u,
                    c0[2] + (c1[2] - c0[2]) * life_u,
                    (c0[3] + (c1[3] - c0[3]) * life_u).clamp(0.1, 0.98),
                );
                match self.doc.preset {
                    Fx2dPresetKind::Rain => {
                        frame.stroke(
                            &CanvasPath::line(Point::new(px, py), Point::new(px + 2.0, py + 11.0)),
                            Stroke::default().with_color(col).with_width(1.6),
                        );
                    }
                    _ => {
                        let r = (2.5 + (1.0 - life_u) * 2.5).clamp(1.6, 5.5);
                        frame.fill(&CanvasPath::circle(Point::new(px, py), r), col);
                    }
                }
            }
        }

        let badge = format!(
            "{} | ToD {:.0}% | Lights {} | Particles {}",
            self.doc.preset.label(),
            self.doc.time_of_day * 100.0,
            self.doc.lights.len(),
            self.emitter.as_ref().map(|e| e.active_count()).unwrap_or(0)
        );
        frame.fill_rectangle(
            Point::new(8.0, 8.0),
            Size::new(
                (badge.len() as f32 * 7.2 + 16.0).min(bounds.width - 16.0),
                22.0,
            ),
            Color::from_rgba(0.04, 0.06, 0.11, 0.78),
        );
        frame.fill_text(canvas::Text {
            content: badge,
            position: Point::new(14.0, 12.0),
            color: Color::from_rgb(0.92, 0.96, 1.0),
            size: 11.5.into(),
            ..Default::default()
        });

        vec![frame.into_geometry()]
    }
}
