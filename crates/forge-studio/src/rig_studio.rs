//! Rig, Skinning & IK Studio state and canvas visualizer (`PLAN-032`).

use forge_runtime::rig_skinning::{
    rasterize_skinned_rig_rgba, BoneWorldPose, ForgeRigDoc, RigIkSolver, DEFAULT_RIG_REL,
    RIG_FRAME_SIZE,
};
use iced::widget::canvas::{self, Frame, Geometry, Path as CanvasPath, Stroke};
use iced::widget::image::Handle as ImageHandle;
use iced::{mouse, Color, Point, Rectangle, Size};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RigTool {
    #[default]
    Pose,
    WeightPaint,
    IkTarget,
}

#[derive(Clone, Debug)]
pub struct RigStudioState {
    pub modal_open: bool,
    pub has_persisted_rig: bool,
    pub doc: ForgeRigDoc,
    pub bind_poses: Vec<BoneWorldPose>,
    pub selected_bone: usize,
    pub tool: RigTool,
    pub show_weights: bool,
    pub playing_clip: bool,
    pub clip_time: f32,
    pub last_ik_err_2d: f32,
    pub last_ik_err_3d: f32,
    pub status: String,
}

impl Default for RigStudioState {
    fn default() -> Self {
        let doc = ForgeRigDoc::default_humanoid();
        let bind_poses = doc.bind_poses();
        let sol3 = doc.solve_ik_3d();
        Self {
            modal_open: false,
            has_persisted_rig: false,
            doc,
            bind_poses,
            selected_bone: 5,
            tool: RigTool::Pose,
            show_weights: false,
            playing_clip: false,
            clip_time: 0.0,
            last_ik_err_2d: 0.0,
            last_ik_err_3d: sol3.effector_error,
            status: "Ready (11 bones bound)".to_string(),
        }
    }
}

impl RigStudioState {
    pub fn load_for_project(project_root: &Path) -> Self {
        let persisted = ForgeRigDoc::load_if_exists(project_root, DEFAULT_RIG_REL);
        let has_persisted = persisted.is_some();
        let doc = persisted.unwrap_or_else(ForgeRigDoc::default_humanoid);
        let bind_poses = doc.bind_poses();
        let sol3 = doc.solve_ik_3d();
        Self {
            modal_open: false,
            has_persisted_rig: has_persisted,
            doc,
            bind_poses,
            selected_bone: 5,
            tool: RigTool::Pose,
            show_weights: false,
            playing_clip: false,
            clip_time: 0.0,
            last_ik_err_2d: 0.0,
            last_ik_err_3d: sol3.effector_error,
            status: if has_persisted {
                "Loaded rig asset".to_string()
            } else {
                "Ready (11 bones bound)".to_string()
            },
        }
    }

    pub fn select_bone(&mut self, idx: usize) {
        if idx < self.doc.skeleton.bones.len() {
            self.selected_bone = idx;
            let name = self.doc.skeleton.bones[idx].name.clone();
            self.status = format!("Bone: {name} (#{idx})");
        }
    }

    pub fn rotate_selected(&mut self, delta_rad: f32) {
        if let Some(bone) = self.doc.skeleton.bones.get_mut(self.selected_bone) {
            bone.local_angle_rad += delta_rad;
            bone.clamp_local_rot();
            self.status = format!("{} angle: {:.2} rad", bone.name, bone.local_angle_rad);
        }
    }

    pub fn resize_selected_length(&mut self, delta: f32) {
        if let Some(bone) = self.doc.skeleton.bones.get_mut(self.selected_bone) {
            bone.length = (bone.length + delta).clamp(2.5, 28.0);
            let name = bone.name.clone();
            let len = bone.length;
            let sel = self.selected_bone;
            // Keep direct tip-attached children connected smoothly
            for child in &mut self.doc.skeleton.bones {
                if child.parent == Some(sel) && child.local_pos[1].abs() < 0.1 {
                    child.local_pos[0] = len;
                }
            }
            self.status = format!("{name} length: {len:.1}");
        }
    }

    pub fn paint_at_selected_bone(&mut self, rig_pt: [f32; 2]) {
        let n = self
            .doc
            .paint_skin_weight(rig_pt, 10.0, self.selected_bone, 0.35);
        self.tool = RigTool::WeightPaint;
        self.show_weights = true;
        let bname = self
            .doc
            .skeleton
            .bones
            .get(self.selected_bone)
            .map(|b| b.name.as_str())
            .unwrap_or("bone");
        self.status = format!("Painted {n} verts for {bname}");
    }

    pub fn paint_selected_center(&mut self) {
        let center = self
            .doc
            .current_poses()
            .get(self.selected_bone)
            .map(|p| {
                [
                    (p.origin[0] + p.tip[0]) * 0.5,
                    (p.origin[1] + p.tip[1]) * 0.5,
                ]
            })
            .unwrap_or([0.0, 0.0]);
        self.paint_at_selected_bone(center);
    }

    pub fn set_solver(&mut self, solver: RigIkSolver) {
        self.doc.ik_solver = solver;
        self.solve_ik_now();
    }

    pub fn set_chain(&mut self, chain: Vec<usize>, default_target: [f32; 2], label: &str) {
        self.doc.ik_chain = chain;
        self.doc.ik_target = default_target;
        self.solve_ik_now();
        self.status = format!("IK Chain -> {label} ({})", self.doc.ik_solver.label());
    }

    pub fn nudge_ik_target(&mut self, dx: f32, dy: f32) {
        self.doc.ik_target[0] = (self.doc.ik_target[0] + dx).clamp(-32.0, 32.0);
        self.doc.ik_target[1] = (self.doc.ik_target[1] + dy).clamp(-32.0, 32.0);
        self.tool = RigTool::IkTarget;
        self.solve_ik_now();
    }

    pub fn set_ik_target(&mut self, x: f32, y: f32) {
        self.doc.ik_target = [x.clamp(-32.0, 32.0), y.clamp(-32.0, 32.0)];
        self.tool = RigTool::IkTarget;
        self.solve_ik_now();
    }

    pub fn solve_ik_now(&mut self) {
        let err2 = self.doc.solve_active_ik();
        let sol3 = self.doc.solve_ik_3d();
        self.last_ik_err_2d = err2;
        self.last_ik_err_3d = sol3.effector_error;
        self.status = format!(
            "{} solved | 2D err {:.2} | 3D err {:.3}",
            self.doc.ik_solver.label(),
            err2,
            sol3.effector_error
        );
    }

    pub fn reset_pose(&mut self) {
        self.doc.reset_to_rest();
        self.status = "Reset skeleton to bind/rest pose".to_string();
    }

    pub fn record_keyframe(&mut self) {
        self.doc.record_keyframe();
        self.status = format!("Recorded keyframe #{}", self.doc.keyframes.len());
    }

    pub fn step_clip(&mut self, dt: f32) {
        self.clip_time += dt;
        self.doc.apply_pose_at(self.clip_time);
        self.status = format!("Preview clip t={:.2}s", self.clip_time);
    }

    pub fn bake_to_anim(&mut self, project_root: &Path) -> Result<(usize, String), String> {
        let res = self.doc.bake_to_sprite_anim(project_root)?;
        self.status = format!("Baked {} frames -> {}", res.0, res.1);
        Ok(res)
    }

    pub fn save_all(&mut self, project_root: &Path) -> Result<(), String> {
        self.doc.save_to(project_root, DEFAULT_RIG_REL)?;
        self.has_persisted_rig = true;
        self.status = format!(
            "Saved rig ({} bones, {} keys)",
            self.doc.skeleton.bones.len(),
            self.doc.keyframes.len()
        );
        Ok(())
    }

    pub fn composite_handle(&self, flip_x: bool) -> ImageHandle {
        let img = rasterize_skinned_rig_rgba(&self.doc, &self.bind_poses, flip_x);
        ImageHandle::from_rgba(RIG_FRAME_SIZE, RIG_FRAME_SIZE, img.into_raw())
    }
}

#[derive(Clone, Debug)]
pub struct RigEditorCanvas {
    pub doc: ForgeRigDoc,
    pub bind_poses: Vec<BoneWorldPose>,
    pub selected_bone: usize,
    pub show_weights: bool,
}

impl RigEditorCanvas {
    pub fn from_state(state: &RigStudioState) -> Self {
        Self {
            doc: state.doc.clone(),
            bind_poses: state.bind_poses.clone(),
            selected_bone: state.selected_bone,
            show_weights: state.show_weights || state.tool == RigTool::WeightPaint,
        }
    }
}

fn weight_heatmap_color(w: f32) -> Color {
    let t = w.clamp(0.0, 1.0);
    if t < 0.5 {
        let u = t * 2.0;
        Color::from_rgb(0.16 + u * 0.76, 0.28 + u * 0.50, 0.68 - u * 0.48)
    } else {
        let u = (t - 0.5) * 2.0;
        Color::from_rgb(0.92, 0.78 - u * 0.56, 0.20)
    }
}

impl<Message> canvas::Program<Message, iced::Theme, iced_wgpu::Renderer> for RigEditorCanvas {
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
            Color::from_rgb(0.07, 0.09, 0.13),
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
                        Color::from_rgb(0.10, 0.13, 0.18),
                    );
                }
            }
        }

        let scale = (bounds.width.min(bounds.height) / 68.0).max(2.0);
        let cx = bounds.width * 0.5;
        let cy = bounds.height * 0.56;
        let to_pt = |p: [f32; 2]| Point::new(cx + p[0] * scale, cy - p[1] * scale);

        // Origin cross axes
        let axis = Stroke::default()
            .with_color(Color::from_rgba(0.50, 0.60, 0.75, 0.25))
            .with_width(1.0);
        frame.stroke(
            &CanvasPath::line(Point::new(0.0, cy), Point::new(bounds.width, cy)),
            axis,
        );
        frame.stroke(
            &CanvasPath::line(Point::new(cx, 0.0), Point::new(cx, bounds.height)),
            axis,
        );

        let cur_poses = self.doc.skeleton.world_poses();
        let deformed = self.doc.skin_mesh.deform(&self.bind_poses, &cur_poses);

        // Draw deformed skinned mesh triangles (shaded or heatmap weights)
        for &[i0, i1, i2] in &self.doc.skin_mesh.triangles {
            let (Some(&w0), Some(&w1), Some(&w2)) =
                (deformed.get(i0), deformed.get(i1), deformed.get(i2))
            else {
                continue;
            };
            let fill = if self.show_weights {
                let vw = |idx: usize| -> f32 {
                    let v = &self.doc.skin_mesh.vertices[idx];
                    let mut total = 0.0;
                    if v.bone_indices[0] == self.selected_bone {
                        total += v.weights[0];
                    }
                    if v.bone_indices[1] == self.selected_bone {
                        total += v.weights[1];
                    }
                    total
                };
                weight_heatmap_color((vw(i0) + vw(i1) + vw(i2)) / 3.0)
            } else {
                let c0 = self.doc.skin_mesh.vertices[i0].color;
                let c1 = self.doc.skin_mesh.vertices[i1].color;
                let c2 = self.doc.skin_mesh.vertices[i2].color;
                Color::from_rgba(
                    (c0[0] as f32 + c1[0] as f32 + c2[0] as f32) / (3.0 * 255.0),
                    (c0[1] as f32 + c1[1] as f32 + c2[1] as f32) / (3.0 * 255.0),
                    (c0[2] as f32 + c1[2] as f32 + c2[2] as f32) / (3.0 * 255.0),
                    0.88,
                )
            };

            let p0 = to_pt(w0);
            let p1 = to_pt(w1);
            let p2 = to_pt(w2);
            let tri = CanvasPath::new(|b| {
                b.move_to(p0);
                b.line_to(p1);
                b.line_to(p2);
                b.close();
            });
            frame.fill(&tri, fill);
        }

        // Draw bone diamond silhouettes and joint dots
        for (idx, pose) in cur_poses.iter().enumerate() {
            let o = to_pt(pose.origin);
            let t = to_pt(pose.tip);
            let is_sel = idx == self.selected_bone;
            let in_ik = self.doc.ik_chain.contains(&idx);
            let col = if is_sel {
                Color::from_rgb(1.0, 0.86, 0.22)
            } else if in_ik {
                Color::from_rgb(0.24, 0.86, 0.96)
            } else {
                Color::from_rgba(0.92, 0.95, 1.0, 0.85)
            };
            let dx = t.x - o.x;
            let dy = t.y - o.y;
            let len = dx.hypot(dy).max(1.0);
            let nx = -dy / len * 3.8;
            let ny = dx / len * 3.8;
            let mid = Point::new(o.x + dx * 0.24, o.y + dy * 0.24);
            let diamond = CanvasPath::new(|b| {
                b.move_to(o);
                b.line_to(Point::new(mid.x + nx, mid.y + ny));
                b.line_to(t);
                b.line_to(Point::new(mid.x - nx, mid.y - ny));
                b.close();
            });
            frame.stroke(
                &diamond,
                Stroke::default()
                    .with_color(col)
                    .with_width(if is_sel { 2.0 } else { 1.3 }),
            );
            frame.fill(&CanvasPath::circle(o, if is_sel { 4.2 } else { 3.0 }), col);
        }

        // Draw IK target crosshair and connector to end effector
        let tgt = to_pt(self.doc.ik_target);
        if let Some(tip) = self
            .doc
            .ik_chain
            .last()
            .and_then(|&bi| cur_poses.get(bi))
            .map(|p| to_pt(p.tip))
        {
            frame.stroke(
                &CanvasPath::line(tip, tgt),
                Stroke::default()
                    .with_color(Color::from_rgba(0.98, 0.36, 0.76, 0.65))
                    .with_width(1.3),
            );
        }
        let ik_col = Color::from_rgb(0.98, 0.36, 0.76);
        let ik_stroke = Stroke::default().with_color(ik_col).with_width(1.8);
        frame.stroke(&CanvasPath::circle(tgt, 6.0), ik_stroke);
        frame.stroke(
            &CanvasPath::line(
                Point::new(tgt.x - 9.0, tgt.y),
                Point::new(tgt.x + 9.0, tgt.y),
            ),
            ik_stroke,
        );
        frame.stroke(
            &CanvasPath::line(
                Point::new(tgt.x, tgt.y - 9.0),
                Point::new(tgt.x, tgt.y + 9.0),
            ),
            ik_stroke,
        );

        vec![frame.into_geometry()]
    }
}
