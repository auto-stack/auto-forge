//! Sprite Animation Previewer (`SpriteAnimGraph` / `AnimClipDef`) &
//! AI Keyframe Sequence Generator (`KeyframeGenPort`) shared by `forge-studio` and `forge-player`.

pub use agp::render2d::anim2d::{
    AnimClipDef, AnimNotifyDef, AnimNotifyEvent, AnimSample, FacingDir, SpriteAnimGraph,
};
use image::{ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

pub const ANIM_DOC_SCHEMA: &str = "autoforge.anim2d.v1";
pub const DEFAULT_ANIM_REL: &str = "assets/anims/default.anim.json";
pub const DEFAULT_GENERATED_SHEET_REL: &str = "assets/sprites/generated_action.png";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForgeSpriteAnimDoc {
    pub schema: String,
    pub actor_name: String,
    pub spritesheet_path: String,
    pub cell_width: u32,
    pub cell_height: u32,
    pub anchor: [f32; 2],
    pub default_state: String,
    #[serde(default)]
    pub clips: BTreeMap<String, AnimClipDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_prompt: Option<String>,
}

impl Default for ForgeSpriteAnimDoc {
    fn default() -> Self {
        Self::default_for_atlas("assets/atlas.png", 128, 64, 4, 2)
    }
}

impl ForgeSpriteAnimDoc {
    /// Slices `count` cells along a single horizontal row inside a grid spritesheet.
    pub fn slice_grid_frames(
        cols: u32,
        row: u32,
        cell_w: u32,
        cell_h: u32,
        count: usize,
    ) -> Vec<[u32; 4]> {
        let cols = cols.max(1);
        let cw = cell_w.max(1);
        let ch = cell_h.max(1);
        let max_count = count.max(1).min(cols as usize);
        (0..max_count)
            .map(|c| [(c as u32) * cw, row * ch, cw, ch])
            .collect()
    }

    pub fn default_for_atlas(
        spritesheet_path: &str,
        img_w: u32,
        img_h: u32,
        cols: u32,
        rows: u32,
    ) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let cw = (img_w.max(cols) / cols).max(8);
        let ch = (img_h.max(rows) / rows).max(8);
        let idle_row = 0;
        let walk_row = if rows > 1 { 1 } else { 0 };

        let mut clips = BTreeMap::new();
        for dir in ["south", "east", "north", "west"] {
            let idle_frames = if dir == "east" || dir == "west" {
                Self::slice_grid_frames(cols, idle_row, cw, ch, 1)
            } else {
                vec![[0, idle_row * ch, cw, ch]]
            };
            clips.insert(
                format!("idle:{dir}"),
                AnimClipDef {
                    fps: 4.0,
                    looping: true,
                    frames: idle_frames,
                    notifies: Vec::new(),
                },
            );
        }

        for dir in ["south", "east", "north", "west"] {
            let mut frames = Self::slice_grid_frames(cols, walk_row, cw, ch, cols as usize);
            if frames.len() < 2 && cols > 1 {
                frames = Self::slice_grid_frames(cols, walk_row, cw, ch, 2);
            }
            clips.insert(
                format!("walk:{dir}"),
                AnimClipDef {
                    fps: 8.0,
                    looping: true,
                    frames,
                    notifies: vec![AnimNotifyDef {
                        frame: 0,
                        event: "footstep".into(),
                    }],
                },
            );
        }

        Self {
            schema: ANIM_DOC_SCHEMA.to_string(),
            actor_name: "scout".to_string(),
            spritesheet_path: spritesheet_path.to_string(),
            cell_width: cw,
            cell_height: ch,
            anchor: [0.5, 0.85],
            default_state: "idle".to_string(),
            clips,
            source_prompt: None,
        }
    }

    pub fn reslice_grid(&mut self, img_w: u32, img_h: u32, cols: u32, rows: u32) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let cw = (img_w.max(cols) / cols).max(8);
        let ch = (img_h.max(rows) / rows).max(8);
        self.cell_width = cw;
        self.cell_height = ch;

        for (idx, (key, clip)) in self.clips.iter_mut().enumerate() {
            let row = if key.starts_with("idle") {
                0
            } else {
                ((idx as u32) % rows).min(rows - 1)
            };
            let target_count = if key.starts_with("idle") {
                1
            } else {
                cols as usize
            };
            clip.frames = Self::slice_grid_frames(cols, row, cw, ch, target_count);
        }
    }

    pub fn to_graph(&self) -> SpriteAnimGraph {
        let mut graph = SpriteAnimGraph::new(self.default_state.clone());
        for (key, clip) in &self.clips {
            graph.add_clip(key.clone(), clip.clone());
        }
        graph
    }

    pub fn clip_keys(&self) -> Vec<String> {
        self.clips.keys().cloned().collect()
    }

    pub fn load_or_default(project_root: &Path, rel_path: &str, fallback_atlas: &str) -> Self {
        let full = project_root.join(rel_path);
        if let Ok(raw) = fs::read_to_string(&full) {
            if let Ok(doc) = serde_json::from_str::<Self>(&raw) {
                return doc;
            }
        }
        let atlas_path = project_root.join(fallback_atlas);
        if let Ok(bytes) = fs::read(&atlas_path) {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let cols = (img.width() / 32).clamp(2, 8);
                let rows = (img.height() / 32).clamp(1, 4);
                return Self::default_for_atlas(
                    fallback_atlas,
                    img.width(),
                    img.height(),
                    cols,
                    rows,
                );
            }
        }
        Self::default_for_atlas(fallback_atlas, 128, 64, 4, 2)
    }

    pub fn save(&self, project_root: &Path, rel_path: &str) -> Result<(), String> {
        let full = project_root.join(rel_path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create anim dir failed: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize anim doc failed: {e}"))?;
        fs::write(&full, json).map_err(|e| format!("write anim doc failed: {e}"))?;
        Ok(())
    }
}

/// Crops `[x, y, w, h]` from `sheet` into tightly packed RGBA bytes, optionally mirrored on X.
pub fn extract_frame_rgba(sheet: &RgbaImage, rect: [u32; 4], flip_x: bool) -> (u32, u32, Vec<u8>) {
    let sw = sheet.width();
    let sh = sheet.height();
    if sw == 0 || sh == 0 || rect[2] == 0 || rect[3] == 0 {
        return (1, 1, vec![0, 0, 0, 0]);
    }
    let rx = rect[0].min(sw - 1);
    let ry = rect[1].min(sh - 1);
    let rw = rect[2].min(sw - rx).max(1);
    let rh = rect[3].min(sh - ry).max(1);
    let mut out = Vec::with_capacity((rw * rh * 4) as usize);
    for dy in 0..rh {
        for dx in 0..rw {
            let sx = if flip_x { rx + (rw - 1 - dx) } else { rx + dx };
            let sy = ry + dy;
            let px = sheet.get_pixel(sx, sy).0;
            out.extend_from_slice(&px);
        }
    }
    (rw, rh, out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionIntent {
    Slash,
    Jump,
    Run,
    Cast,
    Idle,
}

impl ActionIntent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Slash => "slash",
            Self::Jump => "jump",
            Self::Run => "run",
            Self::Cast => "cast",
            Self::Idle => "idle",
        }
    }
}

pub fn infer_action_intent(prompt: &str) -> ActionIntent {
    let lower = prompt.to_ascii_lowercase();
    if lower.contains("slash")
        || lower.contains("attack")
        || lower.contains("sword")
        || lower.contains("katana")
        || prompt.contains("拔刀")
        || prompt.contains("斩")
        || prompt.contains("砍")
        || prompt.contains("攻击")
    {
        ActionIntent::Slash
    } else if lower.contains("jump")
        || lower.contains("leap")
        || prompt.contains("跳")
        || prompt.contains("跃")
    {
        ActionIntent::Jump
    } else if lower.contains("run")
        || lower.contains("dash")
        || lower.contains("walk")
        || prompt.contains("跑")
        || prompt.contains("走")
        || prompt.contains("冲")
    {
        ActionIntent::Run
    } else if lower.contains("cast")
        || lower.contains("magic")
        || lower.contains("spell")
        || prompt.contains("施法")
        || prompt.contains("魔法")
    {
        ActionIntent::Cast
    } else if lower.contains("idle") || prompt.contains("待机") {
        ActionIntent::Idle
    } else {
        ActionIntent::Slash
    }
}

#[derive(Clone, Debug)]
pub struct KeyframeGenRequest {
    pub prompt: String,
    pub state_name: String,
    pub frame_count: usize,
    pub cell_width: u32,
    pub cell_height: u32,
    pub fps: f32,
    pub anchor: [f32; 2],
    pub base_image_rgba: Option<(u32, u32, Vec<u8>)>,
}

#[derive(Clone, Debug)]
pub struct KeyframeGenResult {
    pub sheet_png_bytes: Vec<u8>,
    pub sheet_rgba: RgbaImage,
    pub clip_key: String,
    pub clip: AnimClipDef,
    pub anchor: [f32; 2],
    pub intent_label: String,
}

/// Abstract port for AI keyframe sheet synthesis (offline deterministic & future remote generators).
pub trait KeyframeGenPort: Send + Sync {
    fn generate_keyframes(&self, req: &KeyframeGenRequest) -> Result<KeyframeGenResult, String>;
}

/// Deterministic offline keyframe synthesizer deriving palette/silhouette from an optional base
/// character sprite and generating foot-anchor-aligned pose & VFX frames into one spritesheet PNG.
#[derive(Clone, Debug, Default)]
pub struct DeterministicKeyframeSynthesizer;

fn extract_palette(base: Option<&(u32, u32, Vec<u8>)>) -> ([u8; 4], [u8; 4], [u8; 4]) {
    let default_body = [86u8, 168, 245, 255];
    let default_accent = [250u8, 204, 62, 255];
    let default_trim = [32u8, 42, 68, 255];
    let Some((w, h, rgba)) = base else {
        return (default_body, default_accent, default_trim);
    };
    if *w == 0 || *h == 0 || rgba.len() < 4 {
        return (default_body, default_accent, default_trim);
    }
    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut count = 0u64;
    let mut brightest = default_accent;
    let mut max_lum = 0u32;
    for px in rgba.as_chunks::<4>().0 {
        if px[3] < 48 {
            continue;
        }
        sum_r += u64::from(px[0]);
        sum_g += u64::from(px[1]);
        sum_b += u64::from(px[2]);
        count += 1;
        let lum = u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2]);
        if lum > max_lum && lum < 735 {
            max_lum = lum;
            brightest = [px[0], px[1], px[2], 255];
        }
    }
    if count == 0 {
        return (default_body, default_accent, default_trim);
    }
    let body = [
        (sum_r / count) as u8,
        (sum_g / count) as u8,
        (sum_b / count) as u8,
        255,
    ];
    let trim = [
        (body[0] / 3).max(18),
        (body[1] / 3).max(20),
        (body[2] / 3).max(32),
        255,
    ];
    (body, brightest, trim)
}

fn put_blend(img: &mut RgbaImage, x: i32, y: i32, col: [u8; 4]) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 || col[3] == 0 {
        return;
    }
    let ux = x as u32;
    let uy = y as u32;
    if col[3] == 255 {
        img.put_pixel(ux, uy, Rgba(col));
        return;
    }
    let dst = img.get_pixel(ux, uy).0;
    let a = f32::from(col[3]) / 255.0;
    let inv = 1.0 - a;
    let out = [
        (f32::from(col[0]) * a + f32::from(dst[0]) * inv) as u8,
        (f32::from(col[1]) * a + f32::from(dst[1]) * inv) as u8,
        (f32::from(col[2]) * a + f32::from(dst[2]) * inv) as u8,
        col[3].max(dst[3]),
    ];
    img.put_pixel(ux, uy, Rgba(out));
}

fn fill_rect(img: &mut RgbaImage, x0: i32, y0: i32, w: i32, h: i32, col: [u8; 4]) {
    for dy in 0..h {
        for dx in 0..w {
            put_blend(img, x0 + dx, y0 + dy, col);
        }
    }
}

impl KeyframeGenPort for DeterministicKeyframeSynthesizer {
    fn generate_keyframes(&self, req: &KeyframeGenRequest) -> Result<KeyframeGenResult, String> {
        let count = req.frame_count.clamp(2, 12);
        let cw = req.cell_width.clamp(16, 128);
        let ch = req.cell_height.clamp(16, 128);
        let intent = infer_action_intent(&req.prompt);
        let (body, accent, trim) = extract_palette(req.base_image_rgba.as_ref());

        let total_w = cw * count as u32;
        let mut sheet = RgbaImage::from_pixel(total_w, ch, Rgba([0, 0, 0, 0]));
        let mut frames = Vec::with_capacity(count);
        let peak_frame = count / 2;

        let anchor_y_rel = req.anchor[1].clamp(0.4, 0.96);
        let scale = (cw.min(ch) as f32 / 32.0).max(0.6);

        for i in 0..count {
            // Clip all drawing, including the blade and trail, at the cell edges.
            let mut cell = RgbaImage::new(cw, ch);
            let foot_x = (cw as f32 * req.anchor[0].clamp(0.2, 0.8)) as i32;
            let foot_y = (ch as f32 * anchor_y_rel) as i32;
            let t = i as f32 / (count.saturating_sub(1).max(1)) as f32;

            // Ground shadow oval stays fixed on anchor baseline.
            let sh_w = (12.0 * scale) as i32;
            fill_rect(
                &mut cell,
                foot_x - sh_w / 2,
                foot_y - 1,
                sh_w,
                (3.0 * scale).max(2.0) as i32,
                [10, 14, 24, 150],
            );

            // Pose offset derived from action intent + normalized timeline t.
            let (lean_x, lift_y, stride) = match intent {
                ActionIntent::Slash => {
                    let lunge = ((t * std::f32::consts::PI).sin() * 4.5 * scale) as i32
                        - if i == 0 { (2.0 * scale) as i32 } else { 0 };
                    let crouch = if i == peak_frame {
                        (2.0 * scale) as i32
                    } else {
                        0
                    };
                    (lunge, crouch, ((i % 2) as i32) * 2)
                }
                ActionIntent::Jump => {
                    let arc = -((t * std::f32::consts::PI).sin() * 9.0 * scale) as i32;
                    (0, arc, 0)
                }
                ActionIntent::Run => {
                    let bob = (((t * std::f32::consts::TAU).sin()).abs() * -2.5 * scale) as i32;
                    let step = ((t * std::f32::consts::TAU).sin() * 3.5 * scale) as i32;
                    ((2.0 * scale) as i32, bob, step)
                }
                ActionIntent::Cast => {
                    let hover = -((t * std::f32::consts::PI).sin() * 2.5 * scale) as i32;
                    (0, hover, 0)
                }
                ActionIntent::Idle => {
                    let bob = if i % 2 == 1 { -1 } else { 0 };
                    (0, bob, 0)
                }
            };

            let cx = foot_x + lean_x;
            let cy = foot_y + lift_y;
            let s = |v: f32| -> i32 { (v * scale).round().max(1.0) as i32 };

            // Stamp scaled base texture silhouette if supplied, else procedural hero sprite.
            let body_w = s(10.0);
            let body_h = s(12.0);
            let head_w = s(10.0);
            let head_h = s(8.0);

            // Legs / boots aligned cleanly onto foot_y when grounded.
            fill_rect(
                &mut cell,
                cx - s(4.0) - stride / 2,
                cy - s(5.0),
                s(3.0),
                s(5.0),
                trim,
            );
            fill_rect(
                &mut cell,
                cx + s(1.0) + stride / 2,
                cy - s(5.0),
                s(3.0),
                s(5.0),
                trim,
            );

            // Torso armor/tunic with base character primary hue.
            fill_rect(
                &mut cell,
                cx - body_w / 2,
                cy - s(5.0) - body_h + s(2.0),
                body_w,
                body_h,
                body,
            );
            // Sash / scarf accent.
            fill_rect(
                &mut cell,
                cx - body_w / 2,
                cy - s(8.0),
                body_w,
                s(2.0),
                accent,
            );

            // Head + eyes / visor facing action direction (+X / camera).
            let head_y = cy - s(5.0) - body_h - head_h + s(3.0);
            fill_rect(
                &mut cell,
                cx - head_w / 2,
                head_y,
                head_w,
                head_h,
                [245, 224, 198, 255],
            );
            // Hair / helmet crown.
            fill_rect(
                &mut cell,
                cx - head_w / 2 - 1,
                head_y - s(1.0),
                head_w + 2,
                s(3.0),
                trim,
            );
            fill_rect(
                &mut cell,
                cx + s(1.0),
                head_y + s(3.0),
                s(2.0),
                s(2.0),
                [24, 28, 42, 255],
            );

            // Action-specific keyframe weapon / VFX sweep.
            match intent {
                ActionIntent::Slash => {
                    let sweep_angle = -1.1 + t * 2.5;
                    let blade_len = (13.0 * scale) as i32;
                    for step in 2..=blade_len {
                        let bx = cx + (sweep_angle.cos() * step as f32) as i32 + s(3.0);
                        let by = (cy - s(11.0)) + (sweep_angle.sin() * step as f32) as i32;
                        let col = if step > blade_len - 3 {
                            [255, 250, 220, 255]
                        } else {
                            [110, 235, 255, 235]
                        };
                        put_blend(&mut cell, bx, by, col);
                        put_blend(&mut cell, bx, by + 1, col);
                    }
                    // Arc trail peaking at peak_frame.
                    let trail_span = ((t * std::f32::consts::PI).sin() * 9.0) as i32 + 2;
                    for k in -trail_span..=trail_span {
                        let a = sweep_angle + (k as f32) * 0.12;
                        let r = 11.0 * scale;
                        let ax = cx + (a.cos() * r) as i32 + s(2.0);
                        let ay = (cy - s(11.0)) + (a.sin() * r) as i32;
                        put_blend(&mut cell, ax, ay, [255, 224, 110, 210]);
                    }
                }
                ActionIntent::Jump => {
                    let trail_y = cy + s(1.0);
                    fill_rect(
                        &mut cell,
                        cx - s(5.0),
                        trail_y,
                        s(10.0),
                        s(2.0),
                        [130, 225, 255, 190],
                    );
                }
                ActionIntent::Run => {
                    let dust_alpha =
                        ((1.0 - (t - 0.5).abs() * 2.0) * 200.0).clamp(60.0, 210.0) as u8;
                    fill_rect(
                        &mut cell,
                        cx - s(8.0),
                        foot_y - s(3.0),
                        s(4.0),
                        s(3.0),
                        [225, 230, 240, dust_alpha],
                    );
                }
                ActionIntent::Cast => {
                    let radius = 4.0 * scale + t * 6.0 * scale;
                    for deg in (0..360).step_by(24) {
                        let rad = (deg as f32).to_radians();
                        let ax = cx + (rad.cos() * radius) as i32;
                        let ay = (cy - s(13.0)) + (rad.sin() * radius) as i32;
                        put_blend(&mut cell, ax, ay, [215, 130, 255, 230]);
                    }
                }
                ActionIntent::Idle => {
                    fill_rect(&mut cell, cx + s(5.0), cy - s(10.0), s(2.0), s(6.0), accent);
                }
            }

            let x = i as u32 * cw;
            image::imageops::replace(&mut sheet, &cell, i64::from(x), 0);
            frames.push([x, 0, cw, ch]);
        }

        let mut png_bytes = Vec::new();
        sheet
            .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .map_err(|e| format!("encode keyframe PNG failed: {e}"))?;

        let state_clean = if req.state_name.trim().is_empty() {
            intent.as_str().to_string()
        } else {
            req.state_name.trim().to_string()
        };
        let clip_key = format!("{state_clean}:east");
        let clip = AnimClipDef {
            fps: req.fps.clamp(2.0, 30.0),
            looping: true,
            frames,
            notifies: vec![AnimNotifyDef {
                frame: peak_frame.min(count.saturating_sub(1)),
                event: if intent == ActionIntent::Slash {
                    "hit_frame".into()
                } else {
                    "keyframe_peak".into()
                },
            }],
        };

        Ok(KeyframeGenResult {
            sheet_png_bytes: png_bytes,
            sheet_rgba: sheet,
            clip_key,
            clip,
            anchor: req.anchor,
            intent_label: intent.as_str().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anim_doc_roundtrip_and_graph_sampling_with_mirror_and_notify() {
        let mut doc = ForgeSpriteAnimDoc::default_for_atlas("assets/atlas.png", 128, 64, 4, 2);
        doc.clips.insert(
            "attack:east".into(),
            AnimClipDef {
                fps: 10.0,
                looping: true,
                frames: ForgeSpriteAnimDoc::slice_grid_frames(4, 1, 32, 32, 4),
                notifies: vec![AnimNotifyDef {
                    frame: 2,
                    event: "hit_frame".into(),
                }],
            },
        );
        let dir = tempfile::tempdir().unwrap();
        doc.save(dir.path(), DEFAULT_ANIM_REL).unwrap();
        let reloaded =
            ForgeSpriteAnimDoc::load_or_default(dir.path(), DEFAULT_ANIM_REL, "assets/atlas.png");
        assert_eq!(reloaded.clips.len(), doc.clips.len());

        let mut graph = reloaded.to_graph();
        graph.set_state("attack", None);
        graph.facing = FacingDir::West;
        let events = graph.step(0.25); // frame 2 at 10 fps
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event, "hit_frame");

        let sample = graph.sample().unwrap();
        assert_eq!(sample.frame_index, 2);
        assert!(sample.flip_x, "West facing should mirror attack:east");
        assert_eq!(sample.rect, [64, 32, 32, 32]);
    }

    #[test]
    fn slash_keeps_the_last_blade_pixel_without_bleeding_into_the_next_frame() {
        let generated = DeterministicKeyframeSynthesizer
            .generate_keyframes(&KeyframeGenRequest {
                prompt: "Katana Slash 6 frames".into(),
                state_name: "slash".into(),
                frame_count: 6,
                cell_width: 32,
                cell_height: 32,
                fps: 10.0,
                anchor: [0.5, 0.85],
                base_image_rgba: None,
            })
            .unwrap();
        let png = image::load_from_memory(&generated.sheet_png_bytes)
            .unwrap()
            .to_rgba8();
        // Frame 2 sweeps through local x=31, y=16. The next four
        // columns belong to frame 3 and must remain transparent.
        for sheet in [&generated.sheet_rgba, &png] {
            let next = generated.clip.frames[3][0];
            assert_ne!(sheet.get_pixel(next - 1, 16)[3], 0);
            for x in next..next + 4 {
                for y in 0..sheet.height() {
                    assert_eq!(sheet.get_pixel(x, y)[3], 0, "stray pixel at ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn deterministic_keyframe_synthesizer_produces_aligned_distinct_frames() {
        let synth = DeterministicKeyframeSynthesizer;
        let base_img = RgbaImage::from_pixel(32, 32, Rgba([60, 140, 230, 255]));
        let res = synth
            .generate_keyframes(&KeyframeGenRequest {
                prompt: "拔刀斩 6帧".into(),
                state_name: "slash".into(),
                frame_count: 6,
                cell_width: 32,
                cell_height: 32,
                fps: 10.0,
                anchor: [0.5, 0.85],
                base_image_rgba: Some((32, 32, base_img.into_raw())),
            })
            .unwrap();
        assert_eq!(res.intent_label, "slash");
        assert_eq!(res.clip.frames.len(), 6);
        assert_eq!(res.sheet_rgba.dimensions(), (192, 32));
        assert!(!res.sheet_png_bytes.is_empty());

        let (_, _, f0) = extract_frame_rgba(&res.sheet_rgba, res.clip.frames[0], false);
        let (_, _, f3) = extract_frame_rgba(&res.sheet_rgba, res.clip.frames[3], false);
        assert_ne!(
            f0, f3,
            "peak slash keyframe should differ visually from frame 0"
        );
    }
}
