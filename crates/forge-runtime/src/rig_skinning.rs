//! 2D/3D Skeleton hierarchy (`Skeleton2d`), linear-blend vertex skinning
//! (`SkeletonMeshDeformer2d`), 2D/3D IK solvers (`TwoBoneIk2d`, `FabrikIk2d`,
//! `CcdIk2d`, `solve_two_bone_3d`, `solve_ccd_3d`), keyframe animation & baking.

pub use agp::render2d::skeleton2d::{
    Bone2d, BoneWorldPose, CcdIk2d, FabrikIk2d, Skeleton2d, SkeletonMeshDeformer2d, SkinVertex2d,
    TwoBoneIk2d,
};
pub use agp::render3d::ik::{
    solve_ccd as solve_ccd_3d, solve_two_bone as solve_two_bone_3d, IkSolution,
};

use crate::sprite_anim2d::{AnimClipDef, AnimNotifyDef, ForgeSpriteAnimDoc, DEFAULT_ANIM_REL};
use glam::Vec3;
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f32::consts::PI;
use std::fs;
use std::path::Path;

pub const RIG_DOC_SCHEMA: &str = "autoforge.rig2d.v1";
pub const DEFAULT_RIG_REL: &str = "assets/rigs/default.rig.json";
pub const DEFAULT_BAKED_RIG_SHEET_REL: &str = "assets/sprites/rig_baked_action.png";
pub const RIG_FRAME_SIZE: u32 = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RigIkSolver {
    #[default]
    TwoBone,
    Fabrik,
    Ccd,
}

impl RigIkSolver {
    pub const fn label(self) -> &'static str {
        match self {
            Self::TwoBone => "TwoBone",
            Self::Fabrik => "FABRIK",
            Self::Ccd => "CCD",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForgeSkinVertex2d {
    pub rest_pos: [f32; 2],
    pub bone_indices: [usize; 2],
    pub weights: [f32; 2],
    pub color: [u8; 4],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ForgeSkinMesh2d {
    pub vertices: Vec<ForgeSkinVertex2d>,
    pub triangles: Vec<[usize; 3]>,
}

impl ForgeSkinMesh2d {
    pub fn deform(
        &self,
        bind_poses: &[BoneWorldPose],
        current_poses: &[BoneWorldPose],
    ) -> Vec<[f32; 2]> {
        let vertices: Vec<SkinVertex2d> = self
            .vertices
            .iter()
            .map(|v| SkinVertex2d {
                rest_pos: v.rest_pos,
                bone_indices: v.bone_indices,
                weights: v.weights,
            })
            .collect();
        let deformer = SkeletonMeshDeformer2d {
            vertices,
            bind_poses: bind_poses.to_vec(),
        };
        deformer.deform(current_poses)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RigKeyframe {
    pub time_sec: f32,
    pub bone_angles: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForgeRigDoc {
    pub schema: String,
    pub skeleton: Skeleton2d,
    pub skin_mesh: ForgeSkinMesh2d,
    pub ik_solver: RigIkSolver,
    pub ik_chain: Vec<usize>,
    pub ik_target: [f32; 2],
    pub ik_bend_sign: f32,
    pub ik_target_3d: [f32; 3],
    #[serde(default)]
    pub keyframes: Vec<RigKeyframe>,
}

impl Default for ForgeRigDoc {
    fn default() -> Self {
        Self::default_humanoid()
    }
}

fn make_bone(
    name: &str,
    parent: Option<usize>,
    local_pos: [f32; 2],
    rest_angle_rad: f32,
    length: f32,
) -> Bone2d {
    Bone2d {
        name: name.to_string(),
        parent,
        local_pos,
        local_angle_rad: rest_angle_rad,
        length,
        rest_pos: local_pos,
        rest_angle_rad,
        min_angle: None,
        max_angle: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn append_bone_segment_quad(
    mesh: &mut ForgeSkinMesh2d,
    pose: BoneWorldPose,
    bone_idx: usize,
    parent_idx: usize,
    length: f32,
    half_w: f32,
    color_a: [u8; 4],
    color_b: [u8; 4],
) {
    let (s, c) = pose.world_angle_rad.sin_cos();
    let nx = -s * half_w;
    let ny = c * half_w;
    let mid = [
        pose.origin[0] + length * 0.5 * c,
        pose.origin[1] + length * 0.5 * s,
    ];
    let base = mesh.vertices.len();

    let push_v =
        |mesh: &mut ForgeSkinMesh2d, pos: [f32; 2], bi: [usize; 2], w: [f32; 2], col: [u8; 4]| {
            mesh.vertices.push(ForgeSkinVertex2d {
                rest_pos: pos,
                bone_indices: bi,
                weights: w,
                color: col,
            });
        };

    // Origin pair: blended 70% self / 30% parent for smooth joint skinning
    push_v(
        mesh,
        [pose.origin[0] - nx, pose.origin[1] - ny],
        [bone_idx, parent_idx],
        [0.70, 0.30],
        color_a,
    );
    push_v(
        mesh,
        [pose.origin[0] + nx, pose.origin[1] + ny],
        [bone_idx, parent_idx],
        [0.70, 0.30],
        color_a,
    );
    // Mid pair: 100% bound to this bone
    push_v(
        mesh,
        [mid[0] - nx * 0.95, mid[1] - ny * 0.95],
        [bone_idx, bone_idx],
        [1.0, 0.0],
        color_a,
    );
    push_v(
        mesh,
        [mid[0] + nx * 0.95, mid[1] + ny * 0.95],
        [bone_idx, bone_idx],
        [1.0, 0.0],
        color_a,
    );
    // Tip pair: 100% bound to this bone
    push_v(
        mesh,
        [pose.tip[0] - nx * 0.85, pose.tip[1] - ny * 0.85],
        [bone_idx, bone_idx],
        [1.0, 0.0],
        color_b,
    );
    push_v(
        mesh,
        [pose.tip[0] + nx * 0.85, pose.tip[1] + ny * 0.85],
        [bone_idx, bone_idx],
        [1.0, 0.0],
        color_b,
    );

    mesh.triangles.push([base, base + 1, base + 3]);
    mesh.triangles.push([base, base + 3, base + 2]);
    mesh.triangles.push([base + 2, base + 3, base + 5]);
    mesh.triangles.push([base + 2, base + 5, base + 4]);
}

impl ForgeRigDoc {
    pub fn default_humanoid() -> Self {
        let bones = vec![
            // 0: Pelvis (pointing up)
            make_bone("Pelvis", None, [0.0, 0.0], PI * 0.5, 3.5),
            // 1: Spine
            make_bone("Spine", Some(0), [3.5, 0.0], 0.0, 13.0),
            // 2: Head
            make_bone("Head", Some(1), [13.0, 0.0], 0.0, 9.0),
            // 3: UpperArmL
            make_bone("UpperArmL", Some(1), [11.5, 5.5], 2.35, 9.5),
            // 4: ForearmL
            make_bone("ForearmL", Some(3), [9.5, 0.0], 0.25, 8.5),
            // 5: UpperArmR
            make_bone("UpperArmR", Some(1), [11.5, -5.5], -2.35, 9.5),
            // 6: ForearmR
            make_bone("ForearmR", Some(5), [9.5, 0.0], 0.35, 8.5),
            // 7: ThighL
            make_bone("ThighL", Some(0), [1.0, 3.5], 2.95, 10.5),
            // 8: ShinL
            make_bone("ShinL", Some(7), [10.5, 0.0], 0.12, 10.0),
            // 9: ThighR
            make_bone("ThighR", Some(0), [1.0, -3.5], -2.95, 10.5),
            // 10: ShinR
            make_bone("ShinR", Some(9), [10.5, 0.0], -0.12, 10.0),
        ];

        let skeleton = Skeleton2d {
            id: "hero_rig".to_string(),
            root_pos: [0.0, -4.0],
            bones,
        };
        let poses = skeleton.world_poses();
        let mut skin_mesh = ForgeSkinMesh2d::default();

        // Draw back limbs first, then torso & head, then right arm
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[3],
            3,
            1,
            skeleton.bones[3].length,
            2.4,
            [72, 132, 224, 255],
            [92, 152, 236, 255],
        );
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[4],
            4,
            3,
            skeleton.bones[4].length,
            2.1,
            [236, 192, 156, 255],
            [246, 210, 178, 255],
        );
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[7],
            7,
            0,
            skeleton.bones[7].length,
            2.8,
            [52, 74, 118, 255],
            [62, 86, 132, 255],
        );
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[8],
            8,
            7,
            skeleton.bones[8].length,
            2.4,
            [42, 46, 56, 255],
            [76, 58, 48, 255],
        );
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[9],
            9,
            0,
            skeleton.bones[9].length,
            2.8,
            [58, 82, 128, 255],
            [68, 94, 144, 255],
        );
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[10],
            10,
            9,
            skeleton.bones[10].length,
            2.4,
            [46, 50, 62, 255],
            [82, 62, 50, 255],
        );
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[0],
            0,
            0,
            skeleton.bones[0].length,
            5.0,
            [184, 128, 62, 255],
            [208, 150, 74, 255],
        );
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[1],
            1,
            0,
            skeleton.bones[1].length,
            5.5,
            [64, 134, 224, 255],
            [92, 168, 248, 255],
        );
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[2],
            2,
            1,
            skeleton.bones[2].length,
            4.8,
            [246, 206, 174, 255],
            [228, 176, 68, 255],
        );
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[5],
            5,
            1,
            skeleton.bones[5].length,
            2.5,
            [78, 142, 232, 255],
            [102, 166, 246, 255],
        );
        append_bone_segment_quad(
            &mut skin_mesh,
            poses[6],
            6,
            5,
            skeleton.bones[6].length,
            2.2,
            [242, 198, 160, 255],
            [248, 214, 182, 255],
        );

        let rest_angles: Vec<f32> = skeleton.bones.iter().map(|b| b.rest_angle_rad).collect();
        let mut stride_angles = rest_angles.clone();
        stride_angles[3] = 2.05;
        stride_angles[4] = 0.55;
        stride_angles[5] = -1.75;
        stride_angles[6] = 0.75;
        stride_angles[7] = 2.75;
        stride_angles[8] = 0.35;
        stride_angles[9] = -2.65;
        stride_angles[10] = -0.35;

        let keyframes = vec![
            RigKeyframe {
                time_sec: 0.0,
                bone_angles: rest_angles,
            },
            RigKeyframe {
                time_sec: 0.35,
                bone_angles: stride_angles,
            },
        ];

        Self {
            schema: RIG_DOC_SCHEMA.to_string(),
            skeleton,
            skin_mesh,
            ik_solver: RigIkSolver::TwoBone,
            ik_chain: vec![5, 6],
            ik_target: [18.0, 8.0],
            ik_bend_sign: 1.0,
            ik_target_3d: [1.0, 0.5, 0.4],
            keyframes,
        }
    }

    pub fn bind_poses(&self) -> Vec<BoneWorldPose> {
        let mut rest = self.skeleton.clone();
        for b in &mut rest.bones {
            b.local_angle_rad = b.rest_angle_rad;
        }
        rest.world_poses()
    }

    pub fn current_poses(&self) -> Vec<BoneWorldPose> {
        self.skeleton.world_poses()
    }

    pub fn bone_depth(&self, idx: usize) -> usize {
        let mut depth = 0usize;
        let mut cur = idx;
        while depth < 16 {
            if let Some(p) = self.skeleton.bones.get(cur).and_then(|b| b.parent) {
                if p == cur || p >= self.skeleton.bones.len() {
                    break;
                }
                depth += 1;
                cur = p;
            } else {
                break;
            }
        }
        depth
    }

    pub fn reset_to_rest(&mut self) {
        for b in &mut self.skeleton.bones {
            b.local_angle_rad = b.rest_angle_rad;
        }
    }

    pub fn solve_active_ik(&mut self) -> f32 {
        if self.ik_chain.is_empty() {
            return 0.0;
        }
        match self.ik_solver {
            RigIkSolver::TwoBone => {
                if self.ik_chain.len() >= 2 {
                    let u = self.ik_chain[0];
                    let l = self.ik_chain[1];
                    TwoBoneIk2d::apply_to_skeleton(
                        &mut self.skeleton,
                        u,
                        l,
                        self.ik_target,
                        self.ik_bend_sign,
                    );
                    self.skeleton.end_effector(l).map_or(0.0, |t| {
                        (t[0] - self.ik_target[0]).hypot(t[1] - self.ik_target[1])
                    })
                } else {
                    FabrikIk2d::apply_to_chain(
                        &mut self.skeleton,
                        &self.ik_chain,
                        self.ik_target,
                        16,
                    )
                }
            }
            RigIkSolver::Fabrik => {
                FabrikIk2d::apply_to_chain(&mut self.skeleton, &self.ik_chain, self.ik_target, 16)
            }
            RigIkSolver::Ccd => {
                CcdIk2d::apply_to_chain(&mut self.skeleton, &self.ik_chain, self.ik_target, 16)
            }
        }
    }

    pub fn solve_ik_3d(&self) -> IkSolution {
        let root_2d = self
            .ik_chain
            .first()
            .and_then(|&bi| self.skeleton.world_poses().get(bi).map(|p| p.origin))
            .unwrap_or([0.0, 0.0]);
        let root = Vec3::new(root_2d[0] * 0.06, root_2d[1] * 0.06, 0.0);
        let target = Vec3::new(
            self.ik_target[0] * 0.06,
            self.ik_target[1] * 0.06,
            self.ik_target_3d[2],
        );
        let lengths: Vec<f32> = self
            .ik_chain
            .iter()
            .filter_map(|&bi| {
                self.skeleton
                    .bones
                    .get(bi)
                    .map(|b| (b.length * 0.06).max(0.1))
            })
            .collect();
        match self.ik_solver {
            RigIkSolver::TwoBone if lengths.len() >= 2 => {
                solve_two_bone_3d(root, target, Vec3::Z, lengths[0], lengths[1])
            }
            _ => {
                let chain = if lengths.is_empty() {
                    vec![0.6, 0.5]
                } else {
                    lengths
                };
                solve_ccd_3d(root, target, &chain, 16, 1e-3)
            }
        }
    }

    pub fn paint_skin_weight(
        &mut self,
        rig_pt: [f32; 2],
        radius: f32,
        bone_idx: usize,
        strength: f32,
    ) -> usize {
        if bone_idx >= self.skeleton.bones.len() {
            return 0;
        }
        let s = strength.clamp(0.05, 1.0);
        let mut count = 0usize;
        for v in &mut self.skin_mesh.vertices {
            let d = (v.rest_pos[0] - rig_pt[0]).hypot(v.rest_pos[1] - rig_pt[1]);
            if d > radius {
                continue;
            }
            count += 1;
            if v.bone_indices[0] == bone_idx {
                v.weights[0] = (v.weights[0] + s).clamp(0.0, 1.0);
                v.weights[1] = 1.0 - v.weights[0];
            } else if v.bone_indices[1] == bone_idx {
                v.weights[1] = (v.weights[1] + s).clamp(0.0, 1.0);
                v.weights[0] = 1.0 - v.weights[1];
            } else {
                // Replace weaker influence lane cleanly and renormalize
                if v.weights[0] >= v.weights[1] {
                    v.bone_indices[1] = bone_idx;
                    v.weights[1] = s.max(0.25);
                    v.weights[0] = 1.0 - v.weights[1];
                } else {
                    v.bone_indices[0] = bone_idx;
                    v.weights[0] = s.max(0.25);
                    v.weights[1] = 1.0 - v.weights[0];
                }
            }
        }
        count
    }

    pub fn record_keyframe(&mut self) {
        let next_t = self
            .keyframes
            .last()
            .map(|k| k.time_sec + 0.35)
            .unwrap_or(0.0);
        let angles: Vec<f32> = self
            .skeleton
            .bones
            .iter()
            .map(|b| b.local_angle_rad)
            .collect();
        self.keyframes.push(RigKeyframe {
            time_sec: next_t,
            bone_angles: angles,
        });
    }

    pub fn sample_angles_at(&self, t: f32) -> Vec<f32> {
        let bone_count = self.skeleton.bones.len();
        if self.keyframes.is_empty() {
            return self
                .skeleton
                .bones
                .iter()
                .map(|b| b.local_angle_rad)
                .collect();
        }
        if self.keyframes.len() == 1 {
            return self.keyframes[0].bone_angles.clone();
        }
        let duration = self
            .keyframes
            .last()
            .map(|k| k.time_sec + 0.35)
            .unwrap_or(0.7)
            .max(0.1);
        let phase = t.rem_euclid(duration);
        let n = self.keyframes.len();
        let mut idx_a = 0usize;
        for i in 0..n {
            if phase >= self.keyframes[i].time_sec {
                idx_a = i;
            }
        }
        let idx_b = (idx_a + 1) % n;
        let t_a = self.keyframes[idx_a].time_sec;
        let t_b = if idx_b == 0 {
            duration
        } else {
            self.keyframes[idx_b].time_sec
        };
        let span = (t_b - t_a).max(1e-4);
        let alpha = ((phase - t_a) / span).clamp(0.0, 1.0);

        let a = &self.keyframes[idx_a].bone_angles;
        let b = &self.keyframes[idx_b].bone_angles;
        (0..bone_count)
            .map(|i| {
                let va = a.get(i).copied().unwrap_or(0.0);
                let vb = b.get(i).copied().unwrap_or(va);
                va + (vb - va) * alpha
            })
            .collect()
    }

    pub fn apply_pose_at(&mut self, t: f32) {
        let angles = self.sample_angles_at(t);
        for (b, a) in self.skeleton.bones.iter_mut().zip(angles) {
            b.local_angle_rad = a;
        }
    }

    pub fn bake_to_sprite_anim(&self, project_root: &Path) -> Result<(usize, String), String> {
        let frame_count = self.keyframes.len().clamp(4, 8);
        let duration = self
            .keyframes
            .last()
            .map(|k| k.time_sec + 0.35)
            .unwrap_or(0.7)
            .max(0.2);

        let mut sheet = RgbaImage::from_pixel(
            RIG_FRAME_SIZE * frame_count as u32,
            RIG_FRAME_SIZE,
            Rgba([0, 0, 0, 0]),
        );
        let bind_poses = self.bind_poses();
        let mut scratch = self.clone();

        for i in 0..frame_count {
            let t = (i as f32 / frame_count as f32) * duration;
            scratch.apply_pose_at(t);
            let frame_img = rasterize_skinned_rig_rgba(&scratch, &bind_poses, false);
            let ox = (i as u32) * RIG_FRAME_SIZE;
            for py in 0..RIG_FRAME_SIZE {
                for px in 0..RIG_FRAME_SIZE {
                    sheet.put_pixel(ox + px, py, *frame_img.get_pixel(px, py));
                }
            }
        }

        let sheet_disk = project_root.join(DEFAULT_BAKED_RIG_SHEET_REL);
        if let Some(p) = sheet_disk.parent() {
            fs::create_dir_all(p).map_err(|e| format!("create sprites dir: {e}"))?;
        }
        sheet
            .save(&sheet_disk)
            .map_err(|e| format!("save baked sheet: {e}"))?;

        let frames = ForgeSpriteAnimDoc::slice_grid_frames(
            frame_count as u32,
            0,
            RIG_FRAME_SIZE,
            RIG_FRAME_SIZE,
            frame_count,
        );
        let mut clips = BTreeMap::new();
        for dir in ["south", "east", "north", "west"] {
            clips.insert(
                format!("walk:{dir}"),
                AnimClipDef {
                    fps: 8.0,
                    looping: true,
                    frames: frames.clone(),
                    notifies: vec![AnimNotifyDef {
                        frame: frame_count / 2,
                        event: "rig_step".to_string(),
                    }],
                },
            );
            clips.insert(
                format!("idle:{dir}"),
                AnimClipDef {
                    fps: 4.0,
                    looping: true,
                    frames: vec![frames[0]],
                    notifies: Vec::new(),
                },
            );
        }

        let anim_doc = ForgeSpriteAnimDoc {
            schema: crate::sprite_anim2d::ANIM_DOC_SCHEMA.to_string(),
            actor_name: self.skeleton.id.clone(),
            spritesheet_path: DEFAULT_BAKED_RIG_SHEET_REL.to_string(),
            cell_width: RIG_FRAME_SIZE,
            cell_height: RIG_FRAME_SIZE,
            anchor: [0.5, 0.88],
            default_state: "idle".to_string(),
            clips,
            source_prompt: Some("baked-from-rig2d".to_string()),
        };
        anim_doc.save(project_root, DEFAULT_ANIM_REL)?;
        Ok((frame_count, DEFAULT_BAKED_RIG_SHEET_REL.to_string()))
    }

    pub fn load_if_exists(project_root: &Path, rel: &str) -> Option<Self> {
        let raw = fs::read_to_string(project_root.join(rel)).ok()?;
        serde_json::from_str::<Self>(&raw).ok()
    }

    pub fn load_or_default(project_root: &Path, rel: &str) -> Self {
        Self::load_if_exists(project_root, rel).unwrap_or_else(Self::default_humanoid)
    }

    pub fn save_to(&self, project_root: &Path, rel: &str) -> Result<(), String> {
        let p = project_root.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create rigs dir: {e}"))?;
        }
        let raw = serde_json::to_string_pretty(self).map_err(|e| format!("serialize rig: {e}"))?;
        fs::write(&p, raw).map_err(|e| format!("write rig json: {e}"))
    }
}

fn edge_fn(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0])
}

/// Software rasterizes deformed skinned mesh triangles into a 64x64 RGBA buffer.
pub fn rasterize_skinned_rig_rgba(
    doc: &ForgeRigDoc,
    bind_poses: &[BoneWorldPose],
    flip_x: bool,
) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(RIG_FRAME_SIZE, RIG_FRAME_SIZE, Rgba([0, 0, 0, 0]));
    let cur_poses = doc.skeleton.world_poses();
    let deformed = doc.skin_mesh.deform(bind_poses, &cur_poses);
    let to_px = |p: [f32; 2]| -> [f32; 2] {
        let x = if flip_x { -p[0] } else { p[0] };
        [32.0 + x, 38.0 - p[1]]
    };

    for &[i0, i1, i2] in &doc.skin_mesh.triangles {
        let (Some(&w0), Some(&w1), Some(&w2)) =
            (deformed.get(i0), deformed.get(i1), deformed.get(i2))
        else {
            continue;
        };
        let p0 = to_px(w0);
        let p1 = to_px(w1);
        let p2 = to_px(w2);
        let area = edge_fn(p0, p1, p2);
        if area.abs() < 1e-4 {
            continue;
        }
        let min_x = p0[0].min(p1[0]).min(p2[0]).floor().clamp(0.0, 63.0) as u32;
        let max_x = p0[0].max(p1[0]).max(p2[0]).ceil().clamp(0.0, 63.0) as u32;
        let min_y = p0[1].min(p1[1]).min(p2[1]).floor().clamp(0.0, 63.0) as u32;
        let max_y = p0[1].max(p1[1]).max(p2[1]).ceil().clamp(0.0, 63.0) as u32;

        let c0 = doc.skin_mesh.vertices[i0].color;
        let c1 = doc.skin_mesh.vertices[i1].color;
        let c2 = doc.skin_mesh.vertices[i2].color;

        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let pt = [px as f32 + 0.5, py as f32 + 0.5];
                let e0 = edge_fn(p1, p2, pt) / area;
                let e1 = edge_fn(p2, p0, pt) / area;
                let e2 = edge_fn(p0, p1, pt) / area;
                if e0 >= -0.02 && e1 >= -0.02 && e2 >= -0.02 {
                    let u = e0.clamp(0.0, 1.0);
                    let v = e1.clamp(0.0, 1.0);
                    let w = e2.clamp(0.0, 1.0);
                    let sum = (u + v + w).max(1e-5);
                    let r = ((c0[0] as f32 * u + c1[0] as f32 * v + c2[0] as f32 * w) / sum) as u8;
                    let g = ((c0[1] as f32 * u + c1[1] as f32 * v + c2[1] as f32 * w) / sum) as u8;
                    let b = ((c0[2] as f32 * u + c1[2] as f32 * v + c2[2] as f32 * w) / sum) as u8;
                    img.put_pixel(px, py, Rgba([r, g, b, 255]));
                }
            }
        }
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rig_hierarchy_ik_solvers_deformer_and_bake_work() {
        let mut doc = ForgeRigDoc::default_humanoid();
        let bind = doc.bind_poses();
        assert_eq!(bind.len(), 11);

        // TwoBone 2D IK
        doc.ik_solver = RigIkSolver::TwoBone;
        doc.ik_chain = vec![5, 6];
        doc.ik_target = [15.0, 10.0];
        let err2 = doc.solve_active_ik();
        assert!(err2 < 1.0, "TwoBone err too high: {err2}");

        // FABRIK 2D IK (3-bone spine+arm chain)
        doc.ik_solver = RigIkSolver::Fabrik;
        doc.ik_chain = vec![1, 5, 6];
        doc.ik_target = [14.0, 18.0];
        let err_fab = doc.solve_active_ik();
        assert!(err_fab < 2.0, "FABRIK err too high: {err_fab}");

        // CCD 2D IK & 3D IK
        doc.ik_solver = RigIkSolver::Ccd;
        let err_ccd = doc.solve_active_ik();
        assert!(err_ccd < 2.5, "CCD err too high: {err_ccd}");
        let sol3d = doc.solve_ik_3d();
        assert!(sol3d.joints.len() >= 3);

        // Weight painting normalizes to 1.0
        let v_pos = doc.skin_mesh.vertices[0].rest_pos;
        let touched = doc.paint_skin_weight(v_pos, 4.0, 4, 0.6);
        assert!(touched > 0);
        let sum = doc.skin_mesh.vertices[0].weights[0] + doc.skin_mesh.vertices[0].weights[1];
        assert!((sum - 1.0).abs() < 1e-4);

        // Rasterize produces non-empty 64x64 RGBA
        let img = rasterize_skinned_rig_rgba(&doc, &bind, false);
        assert_eq!(img.dimensions(), (64, 64));
        assert!(img.pixels().any(|p| p.0[3] > 0));

        // Bake keyframes writes sheet & anim json
        let tmp = tempfile::TempDir::new().unwrap();
        doc.record_keyframe();
        let (frames, sheet_rel) = doc.bake_to_sprite_anim(tmp.path()).unwrap();
        assert!(frames >= 4);
        assert!(tmp.path().join(sheet_rel).is_file());
        assert!(tmp.path().join(DEFAULT_ANIM_REL).is_file());
    }
}
