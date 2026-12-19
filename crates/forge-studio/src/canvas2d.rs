//! Live `iced::widget::canvas` renderer & hit-testing helpers for `ProjectProfileKind::Scene2D`.

use crate::fx_debug_studio::PlayDebugSnapshot;
use agp::render2d::tileset::TileSetV2;
use forge_runtime::{
    parse_cell_key, ForgeFxLightingDoc, ForgeTileMapDoc, Fx2dPresetKind, Gameplay2dDrawState,
    Gameplay2dOutcome, VerifiedSceneShape, ViewportTransform,
};
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::widget::image::Handle as ImageHandle;
use iced::{mouse, Color, Point, Rectangle, Size};
use std::collections::BTreeMap;

#[path = "../../torchkeep_canvas.rs"]
mod courtyard;

pub(crate) fn fit_product_viewport(
    session: &forge_app::ForgeAppSession,
    shapes: &[VerifiedSceneShape],
    width: u32,
    height: u32,
) -> ViewportTransform {
    let mut view = fit_2d_viewport(shapes, width, height);
    if courtyard::has_tileset(&session.project.asset_files) {
        if let Some(ground) = shapes.iter().find(|s| s.instance_name == "ground") {
            view.pan_x = ground.x;
            view.pan_y = ground.y;
            view.zoom = courtyard::zoom(view.width, view.height);
        }
    }
    view
}

pub(crate) fn uses_courtyard(sprites: &BTreeMap<String, ImageHandle>) -> bool {
    courtyard::has_tileset(sprites)
}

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
    courtyard::cache_idle(&mut out);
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
    let is_actor = lower == "hero" || lower == "scout" || lower == "player" || lower == "actor";
    if !is_actor {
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

/// Converts a logical screen coordinate to integer `(cx, cy)` TileMap grid coordinates.
pub fn screen_to_tile_cell(
    viewport: &ViewportTransform,
    logical_pt: [f32; 2],
    tile_size: f32,
) -> [i32; 2] {
    let ts = tile_size.max(8.0);
    let [wx, wy] = viewport.screen_to_world_2d(logical_pt);
    [(wx / ts).floor() as i32, (wy / ts).floor() as i32]
}

fn is_backdrop(shape: &VerifiedSceneShape) -> bool {
    shape.instance_name.eq_ignore_ascii_case("ground")
        || shape.instance_name.eq_ignore_ascii_case("floor")
}

/// Pick the last visible foreground sprite before testing the backdrop pass.
pub fn pick_shape_at_logical<'a>(
    shapes: &'a [VerifiedSceneShape],
    viewport: &ViewportTransform,
    logical_pt: [f32; 2],
) -> Option<&'a VerifiedSceneShape> {
    let [wx, wy] = viewport.screen_to_world_2d(logical_pt);
    let mut backdrop = None;
    for shape in shapes.iter().rev().filter(|s| s.visible) {
        if (wx - shape.x).abs() > shape.width * 0.5 || (wy - shape.y).abs() > shape.height * 0.5 {
            continue;
        }
        if !is_backdrop(shape) {
            return Some(shape);
        }
        backdrop.get_or_insert(shape);
    }
    backdrop
}

#[test]
fn pick_follows_the_two_render_passes_even_when_ground_is_declared_last() {
    let shape = |name: &str, size| VerifiedSceneShape {
        instance_name: name.into(),
        kind: "rect".into(),
        x: 0.,
        y: 0.,
        width: size,
        height: size,
        rgba: [1.; 4],
        visible: true,
    };
    let mut shapes = [
        shape("hero", 40.),
        shape("lamp", 10.),
        shape("Floor", 100.),
        shape("ground", 100.),
    ];
    let view = ViewportTransform::default();
    let pick = |shapes: &[VerifiedSceneShape], x| {
        pick_shape_at_logical(shapes, &view, [view.width * 0.5 + x, view.height * 0.5])
            .map(|hit| hit.instance_name.clone())
    };
    assert_eq!(pick(&shapes, 0.).as_deref(), Some("lamp"));
    assert_eq!(pick(&shapes, 10.).as_deref(), Some("hero"));
    shapes[1].visible = false;
    assert_eq!(pick(&shapes, 0.).as_deref(), Some("hero"));
    assert_eq!(pick(&shapes, 30.).as_deref(), Some("ground"));
    shapes[3].visible = false;
    assert_eq!(pick(&shapes, 30.).as_deref(), Some("Floor"));
    assert!(pick(&shapes, 60.).is_none());
}

/// Axis constraint for interactive 2D Canvas translation Gizmo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoAxis {
    X,
    Y,
    Free,
}

#[derive(Clone, Debug)]
pub struct Gizmo2dDrag {
    pub instance_name: String,
    pub axis: GizmoAxis,
    pub start_world: [f32; 2],
    pub orig_pos: [f32; 2],
    pub current_pos: [f32; 2],
}

const GIZMO_2D_LEN_PX: f32 = 48.0;

pub fn gizmo_2d_handle_point(
    shapes: &[VerifiedSceneShape],
    selected_instance: Option<&str>,
    viewport: &ViewportTransform,
    bounds_size: Size,
    axis: GizmoAxis,
) -> Option<Point> {
    let sel = selected_instance?;
    let shape = shapes
        .iter()
        .find(|s| s.visible && s.instance_name == sel)?;
    let center = world_to_canvas(shape.x, shape.y, viewport, bounds_size);
    Some(match axis {
        GizmoAxis::X => Point::new(center.x + GIZMO_2D_LEN_PX, center.y),
        GizmoAxis::Y => Point::new(center.x, center.y - GIZMO_2D_LEN_PX),
        GizmoAxis::Free => center,
    })
}

pub fn hit_test_gizmo_2d(
    shapes: &[VerifiedSceneShape],
    selected_instance: Option<&str>,
    viewport: &ViewportTransform,
    bounds_size: Size,
    logical_pt: [f32; 2],
) -> Option<GizmoAxis> {
    let sel = selected_instance?;
    let shape = shapes
        .iter()
        .find(|s| s.visible && s.instance_name == sel)?;
    let center = world_to_canvas(shape.x, shape.y, viewport, bounds_size);
    let dx = logical_pt[0] - center.x;
    let dy = logical_pt[1] - center.y;
    if dx.abs() <= 9.0 && dy.abs() <= 9.0 {
        return Some(GizmoAxis::Free);
    }
    if (8.0..=GIZMO_2D_LEN_PX + 10.0).contains(&dx) && dy.abs() <= 10.0 {
        return Some(GizmoAxis::X);
    }
    if (-GIZMO_2D_LEN_PX - 10.0..=-8.0).contains(&dy) && dx.abs() <= 10.0 {
        return Some(GizmoAxis::Y);
    }
    None
}

pub fn apply_gizmo_2d_drag(
    drag: &Gizmo2dDrag,
    viewport: &ViewportTransform,
    logical_pt: [f32; 2],
) -> [f32; 2] {
    let cur_world = viewport.screen_to_world_2d(logical_pt);
    let dx = cur_world[0] - drag.start_world[0];
    let dy = cur_world[1] - drag.start_world[1];
    match drag.axis {
        GizmoAxis::X => [drag.orig_pos[0] + dx, drag.orig_pos[1]],
        GizmoAxis::Y => [drag.orig_pos[0], drag.orig_pos[1] + dy],
        GizmoAxis::Free => [drag.orig_pos[0] + dx, drag.orig_pos[1] + dy],
    }
}

#[derive(Clone, Debug)]
pub struct CanvasParticleDot {
    pub pos: [f32; 2],
    pub rgba: [f32; 4],
    pub radius: f32,
    pub streak: bool,
}

/// Real `iced::widget::canvas::Program` drawing all `Scene2D` shapes, selection outlines,
/// and interactive Edit-mode translation Gizmo handles.
#[derive(Clone, Debug)]
pub struct Canvas2dProgram<'a> {
    pub scenery_pass: bool,
    pub shapes: &'a [VerifiedSceneShape],
    pub viewport: ViewportTransform,
    pub selected_instance: Option<String>,
    pub show_gizmo: bool,
    pub gizmo_preview_pos: Option<(String, [f32; 2])>,
    pub accent_rgb: [f32; 3],
    pub sprites: &'a BTreeMap<String, ImageHandle>,
    pub actor_sprite_override: Option<ImageHandle>,
    pub tilemap: Option<&'a ForgeTileMapDoc>,
    pub tileset: Option<&'a TileSetV2>,
    pub show_tile_grid: bool,
    pub play_hud_line: Option<String>,
    pub fx_lighting: Option<&'a ForgeFxLightingDoc>,
    pub fx_particles: &'a [CanvasParticleDot],
    pub gameplay_draw: Option<&'a Gameplay2dDrawState>,
    pub debug_overlay: Option<&'a PlayDebugSnapshot>,
}

impl<Message> canvas::Program<Message, iced::Theme, iced_wgpu::Renderer> for Canvas2dProgram<'_> {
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

        let themed = uses_courtyard(self.sprites);
        let scene = !themed || self.scenery_pass;
        if scene {
            frame.fill_rectangle(
                Point::ORIGIN,
                bounds.size(),
                if themed {
                    courtyard::NIGHT
                } else {
                    Color::from_rgb(
                        0.06 + self.accent_rgb[0] * 0.05,
                        0.08 + self.accent_rgb[1] * 0.05,
                        0.12 + self.accent_rgb[2] * 0.05,
                    )
                },
            );
        }

        // Only the tile brush and explicit diagnostics own a coordinate grid.
        let zoom = if self.viewport.zoom.abs() < 1e-6 {
            1.0
        } else {
            self.viewport.zoom
        };
        if !self.scenery_pass
            && (self.show_tile_grid || self.debug_overlay.as_ref().is_some_and(|d| d.enabled))
        {
            let grid_step = if self.show_tile_grid {
                let ts = self
                    .tilemap
                    .as_ref()
                    .map(|m| m.tile_size)
                    .unwrap_or(32.0)
                    .max(8.0);
                (ts * zoom).max(12.0)
            } else {
                (64.0 * zoom).max(16.0)
            };
            let grid_color = if self.show_tile_grid {
                Color::from_rgba(0.45, 0.72, 0.96, 0.28)
            } else {
                Color::from_rgba(0.35, 0.45, 0.62, 0.18)
            };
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
        }
        // Draw floor backdrop shapes beneath TileMap layers so painted tiles stay visible.
        let draw_shape = |frame: &mut Frame<iced_wgpu::Renderer>,
                          idx: usize,
                          shape: &VerifiedSceneShape,
                          selected_center: &mut Option<Point>,
                          hero_center: &mut Option<Point>| {
            let (wx, wy) = match &self.gizmo_preview_pos {
                Some((name, pos)) if *name == shape.instance_name => (pos[0], pos[1]),
                _ => (shape.x, shape.y),
            };
            let center = world_to_canvas(wx, wy, &self.viewport, bounds.size());
            let w_px = (shape.width * zoom).max(6.0);
            let h_px = (shape.height * zoom).max(6.0);
            let top_left = Point::new(center.x - w_px * 0.5, center.y - h_px * 0.5);
            let fill_color = resolve_shape_color(shape, idx);

            let lower_inst = shape.instance_name.to_ascii_lowercase();
            let is_hero = lower_inst == "scout" || lower_inst == "player" || lower_inst == "hero";
            if is_hero {
                *hero_center = Some(center);
            }
            let rect = Rectangle::new(top_left, Size::new(w_px, h_px));
            if scene {
                let sprite_opt = if is_hero && self.actor_sprite_override.is_some() {
                    self.actor_sprite_override.as_ref()
                } else if is_hero && themed {
                    self.sprites
                        .get(courtyard::IDLE)
                        .or_else(|| find_sprite_for_shape(&shape.instance_name, self.sprites))
                } else {
                    find_sprite_for_shape(&shape.instance_name, self.sprites)
                };
                if themed && lower_inst == "ground" {
                    courtyard::ground(frame, self.sprites, rect);
                } else if themed && matches!(lower_inst.as_str(), "wall_north" | "wall_east") {
                    courtyard::wall(frame, self.sprites, rect);
                } else if themed && lower_inst.starts_with("lantern_") {
                    courtyard::lantern(frame, self.sprites, rect);
                } else if let Some(sprite) = sprite_opt {
                    if themed {
                        courtyard::blit(frame, rect, sprite)
                    } else {
                        frame.draw_image(rect, sprite);
                    }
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
            }
            let is_selected = self
                .selected_instance
                .as_deref()
                .map(|sel| sel == shape.instance_name)
                .unwrap_or(false);
            if is_selected && !self.scenery_pass {
                *selected_center = Some(center);
            }
        };

        let mut selected_center: Option<Point> = None;
        let mut hero_center: Option<Point> = None;
        for (idx, shape) in self.shapes.iter().filter(|s| s.visible).enumerate() {
            if is_backdrop(shape) {
                draw_shape(
                    &mut frame,
                    idx,
                    shape,
                    &mut selected_center,
                    &mut hero_center,
                );
            }
        }

        // Render TileMap layers in z_index order above ground backdrop and beneath actors/gizmos.
        if let Some(tilemap) = self.tilemap.filter(|_| scene) {
            let ts = tilemap.tile_size.max(8.0);
            let tile_w_px = (ts * zoom).max(4.0);
            let mut layer_order: Vec<(usize, &_)> = tilemap.layers.iter().enumerate().collect();
            layer_order.sort_by_key(|(_, l)| l.z_index);
            for (_li, layer) in layer_order {
                if !layer.visible {
                    continue;
                }
                for (k, cell) in &layer.cells {
                    let Some((cx, cy)) = parse_cell_key(k) else {
                        continue;
                    };
                    let world_cx = (cx as f32 + 0.5) * ts;
                    let world_cy = (cy as f32 + 0.5) * ts;
                    let center = world_to_canvas(world_cx, world_cy, &self.viewport, bounds.size());
                    let top_left =
                        Point::new(center.x - tile_w_px * 0.5, center.y - tile_w_px * 0.5);
                    let solid = cell.solid_override.unwrap_or_else(|| {
                        self.tileset
                            .as_ref()
                            .and_then(|set| set.tile(cell.tile_id))
                            .map(|t| t.solid)
                            .unwrap_or(false)
                    });
                    let base = tile_fill_color(cell.tile_id, cell.terrain, solid);
                    if themed {
                        let rect = Rectangle::new(top_left, Size::new(tile_w_px, tile_w_px));
                        if !courtyard::tile(&mut frame, self.sprites, cell.tile_id, [cx, cy], rect)
                        {
                            courtyard::swatch(&mut frame, rect, base);
                        }
                        if self.show_tile_grid || self.debug_overlay.is_some_and(|d| d.enabled) {
                            courtyard::annotate(&mut frame, rect, solid, cell.mask > 0);
                        }
                        continue;
                    }
                    frame.fill_rectangle(top_left, Size::new(tile_w_px, tile_w_px), base);
                    if solid {
                        frame.stroke(
                            &Path::rectangle(
                                Point::new(top_left.x + 1.0, top_left.y + 1.0),
                                Size::new((tile_w_px - 2.0).max(1.0), (tile_w_px - 2.0).max(1.0)),
                            ),
                            Stroke::default()
                                .with_color(Color::from_rgba(0.95, 0.72, 0.30, 0.75))
                                .with_width(1.6),
                        );
                    }
                    if cell.mask > 0 {
                        let notch = (tile_w_px * 0.14).clamp(2.0, 5.0);
                        frame.fill_rectangle(
                            Point::new(center.x - notch * 0.5, center.y - notch * 0.5),
                            Size::new(notch, notch),
                            Color::from_rgba(1.0, 1.0, 1.0, 0.28),
                        );
                    }
                }
            }
        }

        // Draw foreground actors, obstacles, and props in declared z-order above TileMap.
        for (idx, shape) in self.shapes.iter().filter(|s| s.visible).enumerate() {
            if !is_backdrop(shape) {
                draw_shape(
                    &mut frame,
                    idx,
                    shape,
                    &mut selected_center,
                    &mut hero_center,
                );
            }
        }

        if self.scenery_pass {
            return vec![frame.into_geometry()];
        }
        // Draw FX 2D lighting modulation, radial point lights, and live particles when enabled.
        if let Some(fx) = &self.fx_lighting {
            if fx.ambient_enabled {
                let amb = fx.day_night_sample().ambient;
                let darkness = (1.0 - (amb[0] + amb[1] + amb[2]) / 3.0).clamp(0.0, 0.85);
                if darkness > 0.04 {
                    frame.fill_rectangle(
                        Point::ORIGIN,
                        bounds.size(),
                        Color::from_rgba(
                            (amb[0] * 0.18).clamp(0.0, 0.5),
                            (amb[1] * 0.22).clamp(0.0, 0.5),
                            (amb[2] * 0.36).clamp(0.0, 0.6),
                            if themed {
                                darkness * 0.15
                            } else {
                                (darkness * 0.58).clamp(0.05, 0.52)
                            },
                        ),
                    );
                }
            }
            for light in &fx.lights {
                let c = world_to_canvas(
                    self.viewport.pan_x + light.position[0] * 48.0,
                    self.viewport.pan_y + light.position[1] * 48.0,
                    &self.viewport,
                    bounds.size(),
                );
                let rad_px = (light.radius * 42.0 * zoom).max(18.0);
                if themed {
                    courtyard::soft_light(&mut frame, c, rad_px, light.color, light.intensity);
                    continue;
                }
                for (mul, alpha) in [(1.0f32, 0.14f32), (0.60, 0.22), (0.28, 0.36)] {
                    frame.fill(
                        &Path::circle(c, rad_px * mul),
                        Color::from_rgba(
                            light.color[0].clamp(0.0, 1.0),
                            light.color[1].clamp(0.0, 1.0),
                            light.color[2].clamp(0.0, 1.0),
                            (alpha * light.intensity.clamp(0.2, 2.0)).clamp(0.04, 0.55),
                        ),
                    );
                }
                if fx.preset != Fx2dPresetKind::None {
                    frame.fill(&Path::circle(c, 3.5), Color::from_rgb(1.0, 0.94, 0.72));
                }
            }
        }
        for p in self.fx_particles {
            let pt = world_to_canvas(
                self.viewport.pan_x + p.pos[0],
                self.viewport.pan_y + p.pos[1],
                &self.viewport,
                bounds.size(),
            );
            let col = Color::from_rgba(
                p.rgba[0].clamp(0.0, 1.0),
                p.rgba[1].clamp(0.0, 1.0),
                p.rgba[2].clamp(0.0, 1.0),
                p.rgba[3].clamp(0.05, 0.98),
            );
            if p.streak {
                frame.stroke(
                    &Path::line(pt, Point::new(pt.x + 2.0, pt.y + 11.0)),
                    Stroke::default().with_color(col).with_width(1.6),
                );
            } else {
                frame.fill(&Path::circle(pt, p.radius.clamp(1.6, 6.0)), col);
            }
        }

        if let Some(gp) = &self.gameplay_draw {
            // Exit portal
            let portal_c = world_to_canvas(
                gp.portal_pos[0],
                gp.portal_pos[1],
                &self.viewport,
                bounds.size(),
            );
            let portal_r = (gp.portal_radius * zoom).clamp(10.0, 34.0);
            let portal_col = if gp.portal_unlocked {
                Color::from_rgba(0.24, 0.94, 0.62, 0.88)
            } else {
                Color::from_rgba(0.45, 0.48, 0.56, 0.52)
            };
            frame.fill(&Path::circle(portal_c, portal_r * 0.72), portal_col);
            frame.stroke(
                &Path::circle(portal_c, portal_r),
                Stroke::default()
                    .with_color(if gp.portal_unlocked {
                        Color::from_rgb(0.65, 1.0, 0.82)
                    } else {
                        Color::from_rgb(0.70, 0.74, 0.80)
                    })
                    .with_width(2.4),
            );
            frame.fill_text(canvas::Text {
                content: if gp.portal_unlocked { "EXIT" } else { "LOCKED" }.to_string(),
                position: Point::new(portal_c.x - 18.0, portal_c.y - portal_r - 16.0),
                color: Color::from_rgb(0.95, 0.98, 1.0),
                size: 11.0.into(),
                ..Default::default()
            });

            // Collectibles (coin / key / chest)
            for item in &gp.collectibles {
                let ic = world_to_canvas(item.pos[0], item.pos[1], &self.viewport, bounds.size());
                let ir = (item.radius * zoom).clamp(7.0, 20.0);
                match item.kind {
                    forge_runtime::CollectibleKind::Coin => {
                        frame.fill(&Path::circle(ic, ir), Color::from_rgb(0.98, 0.82, 0.22));
                        frame.stroke(
                            &Path::circle(ic, ir),
                            Stroke::default()
                                .with_color(Color::from_rgb(1.0, 0.95, 0.68))
                                .with_width(1.6),
                        );
                    }
                    forge_runtime::CollectibleKind::Key => {
                        frame.fill(
                            &Path::circle(ic, ir * 0.82),
                            Color::from_rgb(0.35, 0.88, 0.98),
                        );
                        frame.fill_rectangle(
                            Point::new(ic.x - 3.0, ic.y),
                            Size::new(6.0, ir * 0.95),
                            Color::from_rgb(0.62, 0.94, 1.0),
                        );
                    }
                    forge_runtime::CollectibleKind::Chest => {
                        let cw = ir * 1.8;
                        let ch = ir * 1.4;
                        frame.fill_rectangle(
                            Point::new(ic.x - cw * 0.5, ic.y - ch * 0.5),
                            Size::new(cw, ch),
                            Color::from_rgb(0.74, 0.48, 0.22),
                        );
                        frame.stroke(
                            &Path::rectangle(
                                Point::new(ic.x - cw * 0.5, ic.y - ch * 0.5),
                                Size::new(cw, ch),
                            ),
                            Stroke::default()
                                .with_color(Color::from_rgb(0.96, 0.80, 0.36))
                                .with_width(2.0),
                        );
                    }
                    forge_runtime::CollectibleKind::Potion => {
                        frame.fill(&Path::circle(ic, ir), Color::from_rgb(0.28, 0.92, 0.54));
                        frame.stroke(
                            &Path::circle(ic, ir),
                            Stroke::default()
                                .with_color(Color::from_rgb(0.76, 1.0, 0.86))
                                .with_width(1.8),
                        );
                    }
                }
            }

            // Hazards
            for hz in &gp.hazards {
                let hc = world_to_canvas(hz.pos[0], hz.pos[1], &self.viewport, bounds.size());
                let hr = (hz.radius * zoom).clamp(8.0, 22.0);
                frame.fill(
                    &Path::circle(hc, hr),
                    Color::from_rgba(0.92, 0.24, 0.32, 0.90),
                );
                frame.stroke(
                    &Path::circle(hc, hr),
                    Stroke::default()
                        .with_color(Color::from_rgb(1.0, 0.62, 0.66))
                        .with_width(1.8),
                );
            }

            // Pickup / hit bursts
            for dot in &gp.bursts {
                let dc = world_to_canvas(dot.pos[0], dot.pos[1], &self.viewport, bounds.size());
                let col = Color::from_rgba(
                    dot.rgba[0].clamp(0.0, 1.0),
                    dot.rgba[1].clamp(0.0, 1.0),
                    dot.rgba[2].clamp(0.0, 1.0),
                    dot.rgba[3].clamp(0.05, 0.98),
                );
                frame.fill(&Path::circle(dc, dot.radius.clamp(2.0, 6.0)), col);
            }

            // Hero invulnerability halo
            if gp.invuln_active {
                if let Some(hero_c) = hero_center {
                    frame.stroke(
                        &Path::circle(hero_c, (19.0 * zoom).clamp(14.0, 32.0)),
                        Stroke::default()
                            .with_color(Color::from_rgba(1.0, 0.94, 0.42, 0.9))
                            .with_width(2.5),
                    );
                }
            }
        }

        if self.show_gizmo {
            if let Some(c) = selected_center {
                let x_tip = Point::new(c.x + GIZMO_2D_LEN_PX, c.y);
                let y_tip = Point::new(c.x, c.y - GIZMO_2D_LEN_PX);
                frame.stroke(
                    &Path::line(c, x_tip),
                    Stroke::default()
                        .with_color(Color::from_rgb(0.95, 0.25, 0.25))
                        .with_width(3.0),
                );
                frame.fill(&Path::circle(x_tip, 5.5), Color::from_rgb(0.95, 0.25, 0.25));
                frame.stroke(
                    &Path::line(c, y_tip),
                    Stroke::default()
                        .with_color(Color::from_rgb(0.25, 0.92, 0.42))
                        .with_width(3.0),
                );
                frame.fill(&Path::circle(y_tip, 5.5), Color::from_rgb(0.25, 0.92, 0.42));
                frame.fill_rectangle(
                    Point::new(c.x - 6.0, c.y - 6.0),
                    Size::new(12.0, 12.0),
                    Color::from_rgb(0.25, 0.82, 0.98),
                );
            }
        }

        if let Some(hud) = &self.play_hud_line {
            let hud_w = (hud
                .chars()
                .map(|c| if c.is_ascii() { 7.8 } else { 14. })
                .sum::<f32>()
                + 24.0)
                .max(220.)
                .min((bounds.width - 28.).max(0.));
            frame.fill_rectangle(
                Point::new(14.0, 14.0),
                Size::new(hud_w, 30.0),
                Color::from_rgba(0.06, 0.09, 0.15, 0.86),
            );
            frame.stroke(
                &Path::rectangle(Point::new(14.0, 14.0), Size::new(hud_w, 30.0)),
                Stroke::default()
                    .with_color(Color::from_rgb(0.35, 0.62, 0.96))
                    .with_width(1.2),
            );
            frame.fill_text(canvas::Text {
                content: hud.clone(),
                position: Point::new(24.0, 21.0),
                color: Color::from_rgb(0.95, 0.97, 1.0),
                size: 13.0.into(),
                ..Default::default()
            });
        }

        if let Some(gp) = &self.gameplay_draw {
            if gp.outcome != Gameplay2dOutcome::Playing {
                let title = if gp.outcome == Gameplay2dOutcome::Victory {
                    "VICTORY!"
                } else {
                    "GAME OVER"
                };
                let subtitle = format!(
                    "Score {}  Relics {}/{}  HP {}/{}  |  Press R to Restart",
                    gp.score, gp.collected_count, gp.total_collectibles, gp.hp, gp.max_hp
                );
                let bw = 420.0f32.min((bounds.width - 36.0).max(260.0));
                let bh = 88.0;
                let bx = (bounds.width - bw) * 0.5;
                let by = 54.0;
                let border_col = if gp.outcome == Gameplay2dOutcome::Victory {
                    Color::from_rgb(0.28, 0.92, 0.58)
                } else {
                    Color::from_rgb(0.95, 0.34, 0.38)
                };
                frame.fill_rectangle(
                    Point::new(bx, by),
                    Size::new(bw, bh),
                    Color::from_rgba(0.06, 0.08, 0.14, 0.96),
                );
                frame.stroke(
                    &Path::rectangle(Point::new(bx, by), Size::new(bw, bh)),
                    Stroke::default().with_color(border_col).with_width(2.2),
                );
                frame.fill_text(canvas::Text {
                    content: title.to_string(),
                    position: Point::new(bx + 22.0, by + 18.0),
                    color: border_col,
                    size: 24.0.into(),
                    ..Default::default()
                });
                frame.fill_text(canvas::Text {
                    content: subtitle,
                    position: Point::new(bx + 22.0, by + 56.0),
                    color: Color::from_rgb(0.92, 0.95, 1.0),
                    size: 13.0.into(),
                    ..Default::default()
                });
            }
        }

        if let Some(dbg) = &self.debug_overlay {
            if dbg.enabled {
                for box_rect in &dbg.collider_boxes {
                    let c =
                        world_to_canvas(box_rect[0], box_rect[1], &self.viewport, bounds.size());
                    let bw = (box_rect[2] * zoom).max(6.0);
                    let bh = (box_rect[3] * zoom).max(6.0);
                    frame.stroke(
                        &Path::rectangle(
                            Point::new(c.x - bw * 0.5, c.y - bh * 0.5),
                            Size::new(bw, bh),
                        ),
                        Stroke::default()
                            .with_color(Color::from_rgba(0.18, 0.96, 0.56, 0.88))
                            .with_width(1.6),
                    );
                }
                let p0 = world_to_canvas(
                    dbg.world_pos[0],
                    dbg.world_pos[1],
                    &self.viewport,
                    bounds.size(),
                );
                let p1 = world_to_canvas(
                    dbg.world_pos[0] + dbg.velocity[0] * 0.25,
                    dbg.world_pos[1] + dbg.velocity[1] * 0.25,
                    &self.viewport,
                    bounds.size(),
                );
                frame.stroke(
                    &Path::line(p0, p1),
                    Stroke::default()
                        .with_color(Color::from_rgb(1.0, 0.86, 0.22))
                        .with_width(2.2),
                );

                let card_w = 276.0f32.min((bounds.width - 28.0).max(200.0));
                let card_x = (bounds.width - card_w - 14.0).max(14.0);
                let card_y = 14.0f32;
                let lines = [
                    format!("F3 PLAY DEBUG | FPS {:.1} ({:.2}ms)", dbg.fps, dbg.frame_ms),
                    format!(
                        "Pos ({:.1}, {:.1}) Vel ({:.1}, {:.1})",
                        dbg.world_pos[0], dbg.world_pos[1], dbg.velocity[0], dbg.velocity[1]
                    ),
                    format!(
                        "Move ({:.1},{:.1}) Floor:{} Step:{}",
                        dbg.move_vec[0], dbg.move_vec[1], dbg.grounded, dbg.step_count
                    ),
                    format!(
                        "Anim: {} | Facing: {} | Boxes: {}",
                        dbg.anim_clip,
                        dbg.facing,
                        dbg.collider_boxes.len()
                    ),
                    format!(
                        "FX Particles: {} | ToD {:.0}% | Amb ({:.2},{:.2},{:.2})",
                        dbg.active_particles,
                        dbg.time_of_day * 100.0,
                        dbg.ambient_rgb[0],
                        dbg.ambient_rgb[1],
                        dbg.ambient_rgb[2]
                    ),
                    format!(
                        "Events: {}",
                        if dbg.recent_events.is_empty() {
                            "none".to_string()
                        } else {
                            dbg.recent_events.join("; ")
                        }
                    ),
                ];
                let card_h = 18.0 + lines.len() as f32 * 18.0;
                frame.fill_rectangle(
                    Point::new(card_x, card_y),
                    Size::new(card_w, card_h),
                    Color::from_rgba(0.05, 0.08, 0.14, 0.90),
                );
                frame.stroke(
                    &Path::rectangle(Point::new(card_x, card_y), Size::new(card_w, card_h)),
                    Stroke::default()
                        .with_color(Color::from_rgb(0.24, 0.88, 0.72))
                        .with_width(1.4),
                );
                for (i, line) in lines.iter().enumerate() {
                    frame.fill_text(canvas::Text {
                        content: line.clone(),
                        position: Point::new(card_x + 10.0, card_y + 10.0 + i as f32 * 18.0),
                        color: if i == 0 {
                            Color::from_rgb(0.34, 0.96, 0.80)
                        } else {
                            Color::from_rgb(0.90, 0.94, 0.99)
                        },
                        size: 11.5.into(),
                        ..Default::default()
                    });
                }
            }
        }

        vec![frame.into_geometry()]
    }
}

pub fn tile_fill_color(tile_id: u32, terrain: Option<u8>, solid: bool) -> Color {
    if solid || terrain == Some(2) || (300..400).contains(&tile_id) || (150..200).contains(&tile_id)
    {
        if tile_id == 3 {
            Color::from_rgb(0.14, 0.42, 0.72)
        } else {
            Color::from_rgb(0.38, 0.43, 0.52)
        }
    } else if terrain == Some(1)
        || tile_id == 1
        || (200..300).contains(&tile_id)
        || (100..150).contains(&tile_id)
    {
        Color::from_rgb(0.20, 0.44, 0.28)
    } else if tile_id == 2 {
        Color::from_rgb(0.28, 0.31, 0.36)
    } else {
        Color::from_rgb(0.32, 0.36, 0.44)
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
