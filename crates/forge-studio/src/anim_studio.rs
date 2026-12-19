//! Sprite Animation Previewer (`SpriteAnimGraph`) & AI Keyframe Generator modal UI (`PLAN-030`).

use forge_runtime::sprite_anim2d::{
    extract_frame_rgba, AnimSample, DeterministicKeyframeSynthesizer, FacingDir,
    ForgeSpriteAnimDoc, KeyframeGenPort, KeyframeGenRequest, SpriteAnimGraph, DEFAULT_ANIM_REL,
    DEFAULT_GENERATED_SHEET_REL,
};
use iced::widget::canvas::{self, Frame, Geometry, Path as CanvasPath, Stroke};
use iced::widget::image::Handle as ImageHandle;
use iced::{mouse, Color, Point, Rectangle, Size};
use iced_wgpu::core::image::{FilterMethod, Image};
use image::{Rgba, RgbaImage};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct SpriteAnimStudioState {
    pub modal_open: bool,
    pub doc: ForgeSpriteAnimDoc,
    pub graph: SpriteAnimGraph,
    pub selected_clip: String,
    pub playing: bool,
    pub speed: f32,
    pub onion_skin: bool,
    pub manual_frame: usize,
    pub grid_cols: u32,
    pub grid_rows: u32,
    pub ai_prompt: String,
    pub ai_frame_count: usize,
    pub sheet_rgba: RgbaImage,
    pub status: String,
    pub last_notify: Option<String>,
}

impl Default for SpriteAnimStudioState {
    fn default() -> Self {
        let doc = ForgeSpriteAnimDoc::default();
        let mut graph = doc.to_graph();
        let selected_clip = doc
            .clips
            .keys()
            .find(|k| k.starts_with("walk"))
            .or_else(|| doc.clips.keys().next())
            .cloned()
            .unwrap_or_else(|| "idle:south".to_string());
        Self::apply_clip_to_graph(&mut graph, &selected_clip);
        let sheet_rgba = synthesize_fallback_sheet(doc.cell_width * 4, doc.cell_height * 2);
        Self {
            modal_open: false,
            doc,
            graph,
            selected_clip,
            playing: true,
            speed: 1.0,
            onion_skin: true,
            manual_frame: 0,
            grid_cols: 4,
            grid_rows: 2,
            ai_prompt: "Katana Slash 6 frames".to_string(),
            ai_frame_count: 6,
            sheet_rgba,
            status: "Ready".to_string(),
            last_notify: None,
        }
    }
}

fn synthesize_fallback_sheet(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(w.max(32), h.max(32), Rgba([0, 0, 0, 0]));
    for y in 4..img.height().saturating_sub(4) {
        for x in 4..img.width().saturating_sub(4) {
            img.put_pixel(x, y, Rgba([92, 168, 240, 255]));
        }
    }
    img
}

fn decode_sheet_image(
    project_root: &Path,
    asset_files: &BTreeMap<String, Vec<u8>>,
    rel_path: &str,
) -> RgbaImage {
    let disk = project_root.join(rel_path);
    if let Ok(bytes) = fs::read(&disk) {
        if let Ok(img) = image::load_from_memory(&bytes) {
            return img.to_rgba8();
        }
    }
    if let Some(bytes) = asset_files.get(rel_path) {
        if let Ok(img) = image::load_from_memory(bytes) {
            return img.to_rgba8();
        }
    }
    if let Some((_k, bytes)) = asset_files
        .iter()
        .find(|(k, _)| k.to_ascii_lowercase().ends_with(".png"))
    {
        if let Ok(img) = image::load_from_memory(bytes) {
            return img.to_rgba8();
        }
    }
    synthesize_fallback_sheet(128, 64)
}

pub fn facing_from_suffix(dir: &str) -> FacingDir {
    match dir {
        "north" => FacingDir::North,
        "north_east" => FacingDir::NorthEast,
        "east" => FacingDir::East,
        "south_east" => FacingDir::SouthEast,
        "south" => FacingDir::South,
        "south_west" => FacingDir::SouthWest,
        "west" => FacingDir::West,
        "north_west" => FacingDir::NorthWest,
        _ => FacingDir::South,
    }
}

impl SpriteAnimStudioState {
    pub fn apply_clip_to_graph(graph: &mut SpriteAnimGraph, clip_key: &str) {
        if let Some((state, dir)) = clip_key.split_once(':') {
            graph.facing = facing_from_suffix(dir);
            graph.set_state(state, None);
        } else {
            graph.facing = FacingDir::East;
            graph.set_state(clip_key, None);
        }
    }

    pub fn load_for_project(project_root: &Path, asset_files: &BTreeMap<String, Vec<u8>>) -> Self {
        let fallback = asset_files
            .keys()
            .find(|k| k.to_ascii_lowercase().ends_with(".png"))
            .cloned()
            .unwrap_or_else(|| "assets/atlas.png".to_string());
        let doc = ForgeSpriteAnimDoc::load_or_default(project_root, DEFAULT_ANIM_REL, &fallback);
        let sheet_rgba = decode_sheet_image(project_root, asset_files, &doc.spritesheet_path);
        let grid_cols = (sheet_rgba.width() / doc.cell_width.max(1)).clamp(1, 12);
        let grid_rows = (sheet_rgba.height() / doc.cell_height.max(1)).clamp(1, 8);
        let mut graph = doc.to_graph();
        let selected_clip = doc
            .clips
            .keys()
            .find(|k| k.starts_with("walk"))
            .or_else(|| doc.clips.keys().next())
            .cloned()
            .unwrap_or_else(|| "idle:south".to_string());
        Self::apply_clip_to_graph(&mut graph, &selected_clip);
        Self {
            modal_open: false,
            doc,
            graph,
            selected_clip,
            playing: true,
            speed: 1.0,
            onion_skin: true,
            manual_frame: 0,
            grid_cols,
            grid_rows,
            ai_prompt: "Katana Slash 6 frames".to_string(),
            ai_frame_count: 6,
            sheet_rgba,
            status: "Loaded sprite clips".to_string(),
            last_notify: None,
        }
    }

    pub fn reload_sheet(&mut self, project_root: &Path, asset_files: &BTreeMap<String, Vec<u8>>) {
        self.sheet_rgba = decode_sheet_image(project_root, asset_files, &self.doc.spritesheet_path);
    }

    pub fn select_clip(&mut self, clip_key: &str) {
        if self.doc.clips.contains_key(clip_key) {
            self.selected_clip = clip_key.to_string();
            Self::apply_clip_to_graph(&mut self.graph, clip_key);
            self.manual_frame = 0;
            self.status = format!("Clip: {clip_key}");
        }
    }

    pub fn select_clip_index(&mut self, idx: usize) {
        let keys = self.doc.clip_keys();
        if let Some(k) = keys.get(idx).cloned() {
            self.select_clip(&k);
        }
    }

    pub fn set_grid(&mut self, cols: u32, rows: u32) {
        self.grid_cols = cols.max(1);
        self.grid_rows = rows.max(1);
        let (w, h) = self.sheet_rgba.dimensions();
        self.doc.reslice_grid(w, h, self.grid_cols, self.grid_rows);
        self.graph = self.doc.to_graph();
        Self::apply_clip_to_graph(&mut self.graph, &self.selected_clip);
        self.manual_frame = 0;
        self.status = format!(
            "Sliced {}x{} ({}x{} px)",
            self.grid_cols, self.grid_rows, self.doc.cell_width, self.doc.cell_height
        );
    }

    pub fn step_preview(&mut self, dt: f32) {
        if !self.playing {
            return;
        }
        let scaled = (dt.max(0.0) * self.speed.clamp(0.1, 4.0)).min(0.2);
        let events = self.graph.step(scaled);
        if let Some(ev) = events.last() {
            self.last_notify = Some(format!("{}@f{}", ev.event, ev.frame));
        }
        if let Some(sample) = self.graph.sample() {
            self.manual_frame = sample.frame_index;
        }
    }

    pub fn step_manual(&mut self, delta: isize) {
        self.playing = false;
        let len = self
            .doc
            .clips
            .get(&self.selected_clip)
            .map(|c| c.frames.len())
            .unwrap_or(1)
            .max(1);
        let cur = self.manual_frame % len;
        let next = ((cur as isize + delta).rem_euclid(len as isize)) as usize;
        self.manual_frame = next;
        let fps = self
            .doc
            .clips
            .get(&self.selected_clip)
            .map(|c| c.fps.max(1.0))
            .unwrap_or(8.0);
        self.graph.elapsed = (next as f32 + 0.1) / fps;
        self.status = format!("Frame {}/{}", next + 1, len);
    }

    pub fn current_sample(&self) -> Option<AnimSample> {
        if self.playing {
            return self.graph.sample();
        }
        let clip = self.doc.clips.get(&self.selected_clip)?;
        if clip.frames.is_empty() {
            return None;
        }
        let idx = self.manual_frame.min(clip.frames.len() - 1);
        let flip = self.selected_clip.ends_with(":west")
            || self.selected_clip.ends_with(":north_west")
            || self.selected_clip.ends_with(":south_west");
        Some(AnimSample {
            state: self.graph.state.clone(),
            facing: self.graph.facing,
            frame_index: idx,
            rect: clip.frames[idx],
            flip_x: flip,
            finished: false,
        })
    }

    pub fn generate_ai_keyframes(&mut self, project_root: &Path) -> Result<(), String> {
        let base_rect = [
            0,
            0,
            self.doc.cell_width.max(8),
            self.doc.cell_height.max(8),
        ];
        let (bw, bh, brgba) = extract_frame_rgba(&self.sheet_rgba, base_rect, false);
        let synth = DeterministicKeyframeSynthesizer;
        let res = synth.generate_keyframes(&KeyframeGenRequest {
            prompt: self.ai_prompt.clone(),
            state_name: String::new(),
            frame_count: self.ai_frame_count,
            cell_width: self.doc.cell_width.clamp(24, 64),
            cell_height: self.doc.cell_height.clamp(24, 64),
            fps: 10.0,
            anchor: self.doc.anchor,
            base_image_rgba: Some((bw, bh, brgba)),
        })?;

        let sheet_disk = project_root.join(DEFAULT_GENERATED_SHEET_REL);
        if let Some(parent) = sheet_disk.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create sprites dir failed: {e}"))?;
        }
        fs::write(&sheet_disk, &res.sheet_png_bytes)
            .map_err(|e| format!("write keyframe sheet failed: {e}"))?;

        self.doc.spritesheet_path = DEFAULT_GENERATED_SHEET_REL.to_string();
        self.doc.cell_width = res.sheet_rgba.width() / res.clip.frames.len().max(1) as u32;
        self.doc.cell_height = res.sheet_rgba.height();
        self.doc.source_prompt = Some(self.ai_prompt.clone());
        self.doc
            .clips
            .insert(res.clip_key.clone(), res.clip.clone());
        // Bind generated action strip as walk:east / walk:south fallback too so movement animates live.
        let mut walk_clip = res.clip;
        walk_clip.fps = 10.0;
        self.doc
            .clips
            .insert("walk:east".to_string(), walk_clip.clone());
        self.doc
            .clips
            .insert("walk:south".to_string(), walk_clip.clone());
        if let Some(first_frame) = walk_clip.frames.first().copied() {
            let idle_clip = forge_runtime::AnimClipDef {
                fps: 4.0,
                looping: true,
                frames: vec![first_frame],
                notifies: Vec::new(),
            };
            self.doc
                .clips
                .insert("idle:east".to_string(), idle_clip.clone());
            self.doc.clips.insert("idle:south".to_string(), idle_clip);
        }

        self.sheet_rgba = res.sheet_rgba;
        self.grid_cols = self.ai_frame_count as u32;
        self.grid_rows = 1;
        self.doc.save(project_root, DEFAULT_ANIM_REL)?;
        self.graph = self.doc.to_graph();
        self.selected_clip = res.clip_key.clone();
        Self::apply_clip_to_graph(&mut self.graph, &self.selected_clip);
        self.playing = true;
        self.manual_frame = 0;
        self.status = format!(
            "AI generated {} {} frames -> {}",
            self.ai_frame_count, res.intent_label, DEFAULT_GENERATED_SHEET_REL
        );
        Ok(())
    }

    pub fn save(&mut self, project_root: &Path) -> Result<(), String> {
        self.doc.save(project_root, DEFAULT_ANIM_REL)?;
        self.status = format!("Saved {}", DEFAULT_ANIM_REL);
        Ok(())
    }
}

pub fn sampled_frame_handle(sheet: &RgbaImage, graph: &SpriteAnimGraph) -> Option<ImageHandle> {
    let sample = graph.sample()?;
    let (w, h, rgba) = extract_frame_rgba(sheet, sample.rect, sample.flip_x);
    Some(ImageHandle::from_rgba(w, h, rgba))
}

#[derive(Clone, Debug)]
pub struct AnimPreviewCanvas {
    pub doc: ForgeSpriteAnimDoc,
    pub selected_clip: String,
    pub current_frame: usize,
    pub flip_x: bool,
    pub onion_skin: bool,
    pub sheet_rgba: RgbaImage,
}

impl AnimPreviewCanvas {
    pub fn from_state(st: &SpriteAnimStudioState) -> Self {
        let sample = st.current_sample();
        Self {
            doc: st.doc.clone(),
            selected_clip: st.selected_clip.clone(),
            current_frame: sample
                .as_ref()
                .map(|s| s.frame_index)
                .unwrap_or(st.manual_frame),
            flip_x: sample.as_ref().map(|s| s.flip_x).unwrap_or(false),
            onion_skin: st.onion_skin,
            sheet_rgba: st.sheet_rgba.clone(),
        }
    }
}

impl<M> canvas::Program<M, iced::Theme, iced_wgpu::Renderer> for AnimPreviewCanvas {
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
            crate::theme::srgb_rgb8(25, 26, 35),
        );

        let stage_h = (bounds.height - 62.0).max(80.0);
        // Subtle 16px checkerboard across the preview stage.
        let cell = 16.0_f32;
        let mut y = 0.0;
        let mut row_idx = 0usize;
        while y < stage_h {
            let mut x = 0.0;
            let mut col_idx = row_idx % 2;
            while x < bounds.width {
                if col_idx.is_multiple_of(2) {
                    frame.fill_rectangle(
                        Point::new(x, y),
                        Size::new(cell.min(bounds.width - x), cell.min(stage_h - y)),
                        crate::theme::srgb_rgb8(35, 36, 47),
                    );
                }
                x += cell;
                col_idx += 1;
            }
            y += cell;
            row_idx += 1;
        }

        let Some(clip) = self.doc.clips.get(&self.selected_clip) else {
            return vec![frame.into_geometry()];
        };
        if clip.frames.is_empty() {
            return vec![frame.into_geometry()];
        }

        let len = clip.frames.len();
        let cur = self.current_frame % len;
        let preview_size = (stage_h * 0.72).clamp(48.0, 148.0);
        let cx = bounds.width * 0.5;
        let cy = stage_h * 0.48;
        let main_tl = Point::new(cx - preview_size * 0.5, cy - preview_size * 0.5);

        // Onion-skin previous & next ghosts flanking the stage center.
        if self.onion_skin && len > 1 {
            let prev_idx = (cur + len - 1) % len;
            let next_idx = (cur + 1) % len;
            let ghost_sz = preview_size * 0.76;
            let draw_ghost =
                |f: &mut Frame<iced_wgpu::Renderer>, idx: usize, gx: f32, tint: Color| {
                    let (w, h, mut rgba) =
                        extract_frame_rgba(&self.sheet_rgba, clip.frames[idx], self.flip_x);
                    for px in rgba.as_chunks_mut::<4>().0 {
                        px[3] = ((f32::from(px[3])) * 0.45) as u8;
                    }
                    let tl = Point::new(gx - ghost_sz * 0.5, cy - ghost_sz * 0.5);
                    f.fill_rectangle(
                        tl,
                        Size::new(ghost_sz, ghost_sz),
                        Color::from_rgba(tint.r, tint.g, tint.b, 0.10),
                    );
                    f.draw_image(
                        Rectangle::new(tl, Size::new(ghost_sz, ghost_sz)),
                        Image::new(ImageHandle::from_rgba(w, h, rgba))
                            .filter_method(FilterMethod::Nearest)
                            .snap(true),
                    );
                    f.stroke(
                        &CanvasPath::rectangle(tl, Size::new(ghost_sz, ghost_sz)),
                        Stroke::default()
                            .with_color(Color::from_rgba(tint.r, tint.g, tint.b, 0.55))
                            .with_width(1.2),
                    );
                };
            draw_ghost(
                &mut frame,
                prev_idx,
                cx - preview_size * 0.92,
                Color::from_rgb(0.38, 0.72, 0.98),
            );
            draw_ghost(
                &mut frame,
                next_idx,
                cx + preview_size * 0.92,
                Color::from_rgb(0.98, 0.72, 0.32),
            );
        }

        // Main current frame + anchor baseline crosshair.
        let (mw, mh, mrgba) = extract_frame_rgba(&self.sheet_rgba, clip.frames[cur], self.flip_x);
        frame.draw_image(
            Rectangle::new(main_tl, Size::new(preview_size, preview_size)),
            Image::new(ImageHandle::from_rgba(mw, mh, mrgba))
                .filter_method(FilterMethod::Nearest)
                .snap(true),
        );
        frame.stroke(
            &CanvasPath::rectangle(main_tl, Size::new(preview_size, preview_size)),
            Stroke::default()
                .with_color(Color::from_rgb(0.55, 0.52, 0.96))
                .with_width(2.0),
        );

        let anchor_y = main_tl.y + preview_size * self.doc.anchor[1].clamp(0.1, 0.95);
        let anchor_x = main_tl.x + preview_size * self.doc.anchor[0].clamp(0.1, 0.9);
        frame.stroke(
            &CanvasPath::line(
                Point::new(anchor_x - 14.0, anchor_y),
                Point::new(anchor_x + 14.0, anchor_y),
            ),
            Stroke::default()
                .with_color(Color::from_rgba(0.98, 0.85, 0.25, 0.85))
                .with_width(1.5),
        );
        frame.stroke(
            &CanvasPath::line(
                Point::new(anchor_x, anchor_y - 10.0),
                Point::new(anchor_x, anchor_y + 10.0),
            ),
            Stroke::default()
                .with_color(Color::from_rgba(0.98, 0.85, 0.25, 0.85))
                .with_width(1.5),
        );

        // Horizontal keyframe timeline thumbnail strip along bottom of canvas.
        let strip_y = stage_h + 6.0;
        let thumb_sz = ((bounds.width - 16.) / len.min(10) as f32 - 6.).clamp(10., 44.);
        let gap = 6.0_f32;
        let shown = len.min(10);
        let total_w = shown as f32 * thumb_sz + (shown.saturating_sub(1)) as f32 * gap;
        let start_x = ((bounds.width - total_w) * 0.5).max(8.0);
        for (i, rect) in clip.frames.iter().take(shown).enumerate() {
            let tx = start_x + i as f32 * (thumb_sz + gap);
            let (tw, th, trgba) = extract_frame_rgba(&self.sheet_rgba, *rect, self.flip_x);
            let tl = Point::new(tx, strip_y);
            frame.fill_rectangle(
                tl,
                Size::new(thumb_sz, thumb_sz),
                Color::from_rgb(0.12, 0.14, 0.20),
            );
            frame.draw_image(
                Rectangle::new(tl, Size::new(thumb_sz, thumb_sz)),
                Image::new(ImageHandle::from_rgba(tw, th, trgba))
                    .filter_method(FilterMethod::Nearest)
                    .snap(true),
            );
            let active = i == cur;
            frame.stroke(
                &CanvasPath::rectangle(tl, Size::new(thumb_sz, thumb_sz)),
                Stroke::default()
                    .with_color(if active {
                        crate::theme::srgb_rgb8(179, 166, 255)
                    } else {
                        Color::from_rgba(0.45, 0.50, 0.65, 0.45)
                    })
                    .with_width(if active { 2.4 } else { 1.0 }),
            );
        }

        vec![frame.into_geometry()]
    }
}
