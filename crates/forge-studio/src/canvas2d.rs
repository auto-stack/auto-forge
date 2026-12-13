//! Live `iced::widget::canvas` renderer & hit-testing helpers for `ProjectProfileKind::Scene2D`.

use forge_runtime::{VerifiedSceneShape, ViewportTransform};
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::widget::image::Handle as ImageHandle;
use iced::{mouse, Color, Point, Rectangle, Size};
use std::collections::BTreeMap;

/// Decodes PNG byte blobs into cached `iced::widget::image::Handle` textures.
pub fn decode_png_sprites(
    asset_files: &BTreeMap<String, Vec<u8>>,
) -> BTreeMap<String, ImageHandle> {
    let mut out = BTreeMap::new();
    for (rel, bytes) in asset_files {
        if !rel.to_ascii_lowercase().ends_with(".png") {
            continue;
        }
        if let Ok(img) = image::load_from_memory(bytes) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            if w > 0 && h > 0 {
                out.insert(rel.clone(), ImageHandle::from_rgba(w, h, rgba.into_raw()));
            }
        }
    }
    out
}

/// Resolves the best PNG sprite handle for a 2D instance name, falling back to `atlas.png` or any
/// non-background sprite when provided in the project's `assets/`.
pub fn find_sprite_for_shape<'a>(
    shape_name: &str,
    sprites: &'a BTreeMap<String, ImageHandle>,
) -> Option<&'a ImageHandle> {
    if sprites.is_empty() {
        return None;
    }
    let lower = shape_name.to_ascii_lowercase();
    if let Some((_, h)) = sprites.iter().find(|(rel, _)| {
        let stem = std::path::Path::new(rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        !stem.is_empty() && (lower == stem || lower.contains(&stem) || stem.contains(&lower))
    }) {
        return Some(h);
    }
    if lower.contains("ground") || lower.contains("floor") || lower.contains("backdrop") {
        return None;
    }
    sprites
        .iter()
        .find(|(rel, _)| rel.to_ascii_lowercase().contains("atlas"))
        .or_else(|| sprites.iter().next())
        .map(|(_, h)| h)
}

/// Computes an ergonomic `ViewportTransform` that frames meter/tile-scaled `Scene2D`
/// scenes cleanly while preserving `zoom = 1.0` for pixel-space scenes.
pub fn fit_2d_viewport(
    shapes: &[VerifiedSceneShape],
    width: u32,
    height: u32,
) -> ViewportTransform {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for s in shapes.iter().filter(|s| s.visible) {
        let hw = s.width * 0.5;
        let hh = s.height * 0.5;
        min_x = min_x.min(s.x - hw);
        max_x = max_x.max(s.x + hw);
        min_y = min_y.min(s.y - hh);
        max_y = max_y.max(s.y + hh);
    }
    let w = width.max(1) as f32;
    let h = height.max(1) as f32;
    if !min_x.is_finite() {
        return ViewportTransform {
            width: w,
            height: h,
            ..ViewportTransform::default()
        };
    }
    let span_x = (max_x - min_x).max(0.1);
    let span_y = (max_y - min_y).max(0.1);
    let max_span = span_x.max(span_y);
    if max_span < 60.0 {
        let zoom = ((w / span_x).min(h / span_y) * 0.65).clamp(1.0, 80.0);
        ViewportTransform {
            width: w,
            height: h,
            pan_x: (min_x + max_x) * 0.5,
            pan_y: (min_y + max_y) * 0.5,
            zoom,
            scale_factor: 1.0,
        }
    } else {
        ViewportTransform {
            width: w,
            height: h,
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
            scale_factor: 1.0,
        }
    }
}

/// Maps a 2D scene world position `(world_x, world_y)` to canvas local pixel coordinates
/// using the exact inverse of `ViewportTransform::screen_to_world_2d`.
pub fn world_to_canvas(
    world_x: f32,
    world_y: f32,
    viewport: &ViewportTransform,
    bounds_size: Size,
) -> Point {
    let zoom = if viewport.zoom.abs() < 1e-6 {
        1.0
    } else {
        viewport.zoom
    };
    let cx = (world_x - viewport.pan_x) * zoom + bounds_size.width * 0.5;
    let cy = bounds_size.height * 0.5 - (world_y - viewport.pan_y) * zoom;
    Point::new(cx, cy)
}

/// Pure hit-test over `VerifiedSceneShape` rectangles/circles using logical viewport coords.
pub fn pick_shape_at_logical<'a>(
    shapes: &'a [VerifiedSceneShape],
    viewport: &ViewportTransform,
    logical_pt: [f32; 2],
) -> Option<&'a VerifiedSceneShape> {
    let [wx, wy] = viewport.screen_to_world_2d(logical_pt);
    shapes.iter().rev().filter(|s| s.visible).find(|s| {
        let half_w = s.width * 0.5;
        let half_h = s.height * 0.5;
        wx >= s.x - half_w && wx <= s.x + half_w && wy >= s.y - half_h && wy <= s.y + half_h
    })
}

/// Real `iced::widget::canvas::Program` drawing all `Scene2D` shapes and selection outlines.
#[derive(Clone, Debug)]
pub struct Canvas2dProgram {
    pub shapes: Vec<VerifiedSceneShape>,
    pub viewport: ViewportTransform,
    pub selected_instance: Option<String>,
    pub accent_rgb: [f32; 3],
    pub sprites: BTreeMap<String, ImageHandle>,
}

impl<Message> canvas::Program<Message, iced::Theme, iced_wgpu::Renderer> for Canvas2dProgram {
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

        // Deep background tinted subtly by scene accent.
        frame.fill_rectangle(
            Point::ORIGIN,
            bounds.size(),
            Color::from_rgb(
                0.06 + self.accent_rgb[0] * 0.05,
                0.08 + self.accent_rgb[1] * 0.05,
                0.12 + self.accent_rgb[2] * 0.05,
            ),
        );

        // Coordinate grid lines spaced every 64 world units.
        let zoom = if self.viewport.zoom.abs() < 1e-6 {
            1.0
        } else {
            self.viewport.zoom
        };
        let grid_step = (64.0 * zoom).max(16.0);
        let grid_color = Color::from_rgba(0.35, 0.45, 0.62, 0.18);
        let grid_stroke = Stroke::default().with_color(grid_color).with_width(1.0);
        let mut gx = (bounds.width * 0.5) % grid_step;
        while gx < bounds.width {
            frame.stroke(
                &Path::line(Point::new(gx, 0.0), Point::new(gx, bounds.height)),
                grid_stroke,
            );
            gx += grid_step;
        }
        let mut gy = (bounds.height * 0.5) % grid_step;
        while gy < bounds.height {
            frame.stroke(
                &Path::line(Point::new(0.0, gy), Point::new(bounds.width, gy)),
                grid_stroke,
            );
            gy += grid_step;
        }

        // Draw shapes in declared z-order with real fill colors and selection border.
        for (idx, shape) in self.shapes.iter().filter(|s| s.visible).enumerate() {
            let center = world_to_canvas(shape.x, shape.y, &self.viewport, bounds.size());
            let w_px = (shape.width * zoom).max(6.0);
            let h_px = (shape.height * zoom).max(6.0);
            let top_left = Point::new(center.x - w_px * 0.5, center.y - h_px * 0.5);
            let fill_color = resolve_shape_color(shape, idx);

            if let Some(sprite) = find_sprite_for_shape(&shape.instance_name, &self.sprites) {
                frame.draw_image(Rectangle::new(top_left, Size::new(w_px, h_px)), sprite);
            } else {
                match shape.kind.as_str() {
                    "circle" => {
                        let radius = (w_px.max(h_px) * 0.5).max(3.0);
                        frame.fill(&Path::circle(center, radius), fill_color);
                    }
                    "line" => {
                        let p0 = Point::new(center.x - w_px * 0.5, center.y);
                        let p1 = Point::new(center.x + w_px * 0.5, center.y);
                        frame.stroke(
                            &Path::line(p0, p1),
                            Stroke::default().with_color(fill_color).with_width(3.0),
                        );
                    }
                    _ => {
                        frame.fill_rectangle(top_left, Size::new(w_px, h_px), fill_color);
                    }
                }
            }

            let is_selected = self
                .selected_instance
                .as_deref()
                .map(|sel| sel == shape.instance_name)
                .unwrap_or(false);
            if is_selected {
                let pad = 4.0;
                let hl_rect = Path::rectangle(
                    Point::new(top_left.x - pad, top_left.y - pad),
                    Size::new(w_px + pad * 2.0, h_px + pad * 2.0),
                );
                frame.stroke(
                    &hl_rect,
                    Stroke::default()
                        .with_color(Color::from_rgb(1.0, 0.86, 0.20))
                        .with_width(3.0),
                );
            }
        }

        vec![frame.into_geometry()]
    }
}

fn resolve_shape_color(shape: &VerifiedSceneShape, idx: usize) -> Color {
    let is_default_fallback = (shape.rgba[0] - 0.7).abs() < 1e-3
        && (shape.rgba[1] - 0.7).abs() < 1e-3
        && (shape.rgba[2] - 0.7).abs() < 1e-3;
    if !is_default_fallback {
        return Color::from_rgba(
            shape.rgba[0].clamp(0.0, 1.0),
            shape.rgba[1].clamp(0.0, 1.0),
            shape.rgba[2].clamp(0.0, 1.0),
            shape.rgba[3].clamp(0.0, 1.0),
        );
    }
    let lower = shape.instance_name.to_ascii_lowercase();
    if lower.contains("ground") || lower.contains("floor") {
        Color::from_rgb(0.14, 0.24, 0.19)
    } else if lower.contains("lantern") {
        Color::from_rgb(0.95, 0.70, 0.18)
    } else if lower.contains("scout") || lower.contains("player") {
        Color::from_rgb(0.24, 0.76, 0.94)
    } else if lower.contains("wall") {
        Color::from_rgb(0.45, 0.48, 0.56)
    } else {
        let palette = [
            Color::from_rgb(0.85, 0.42, 0.32),
            Color::from_rgb(0.32, 0.72, 0.88),
            Color::from_rgb(0.42, 0.82, 0.46),
            Color::from_rgb(0.88, 0.74, 0.28),
        ];
        palette[idx % palette.len()]
    }
}
