//! PLAN-007: 3D AV scene host, frozen-frame raycast picking (`agp::render3d::raycast`),
//! camera navigation (`CameraController3d`), and `(node_id, instance_id, revision_seq) -> SourceKey`
//! identity resolution.

use agp::assets::MeshData;
use agp::render3d::camera_controls::{CameraControlConfig, CameraController3d};
use agp::render3d::raycast::{
    PickMesh, RaycastError, RaycastQuery, ScreenRay, Viewport3d, MAX_PICKABLE_INSTANCES,
};
use agp::render3d::{
    generate_primitive, Camera3d, DirLightDef, PrimitiveKind, PrimitiveSpec, Projection,
};
use forge_project::model::sha256_hex;
use forge_project::{SourceIndex, SourceKey};
use glam::{Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use thiserror::Error;

pub use agp::render3d::camera_controls::{CameraControlInput, CameraMode};

/// Relative path to the shared authorized lighthouse mesh specification asset.
pub const LIGHTHOUSE_MESH_ASSET_REL: &str = "assets/lighthouse.mesh.json";

/// Authorized mesh asset descriptor stored under `assets/`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AuthorizedMeshAssetSpec {
    pub kind: String,
    pub radius_top: f32,
    pub radius_bottom: f32,
    pub height: f32,
    pub radial_segments: u32,
    pub license: String,
    pub attribution: String,
}

impl Default for AuthorizedMeshAssetSpec {
    fn default() -> Self {
        Self {
            kind: "cylinder".into(),
            radius_top: 0.45,
            radius_bottom: 0.65,
            height: 1.0,
            radial_segments: 16,
            license: "MIT".into(),
            attribution: "AutoForge Builtin Dusk Island Geometry".into(),
        }
    }
}

impl AuthorizedMeshAssetSpec {
    pub fn to_json_bytes(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(self).unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct World3dLightState {
    pub name: String,
    pub color_rgb: [u8; 3],
    pub warmth: i64,
    pub energy: f32,
    pub direction: [f32; 3],
    pub source_key: Option<SourceKey>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct World3dSceneConfig {
    pub scene_name: String,
    pub slot_bound: bool,
    pub ground_pos: [f32; 3],
    pub ground_size: [f32; 3],
    pub spawn_pos: [f32; 3],
    pub camera_eye: [f32; 3],
    pub camera_target: [f32; 3],
    pub lighthouse_a_height: i64,
    pub lighthouse_a_pos: [f32; 3],
    pub lighthouse_a_mesh: String,
    pub lighthouse_b_height: i64,
    pub lighthouse_b_pos: [f32; 3],
    pub lighthouse_b_mesh: String,
    pub sunset_sun: World3dLightState,
    pub sky_tint: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiOverlayRect {
    pub id: String,
    pub bounds: [f32; 4], // [x, y, w, h] in logical pixels
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct World3dInstance {
    pub node_id: String,
    pub instance_id: u32,
    pub instance_name: String,
    pub mesh_rel_path: String,
    pub mesh_sha256: String,
    pub position: [f32; 3],
    pub scale: [f32; 3],
    pub visible: bool,
    pub editable: bool,
    pub source_key: Option<SourceKey>,
}

impl World3dInstance {
    pub fn local_to_world(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::from_array(self.scale),
            Quat::IDENTITY,
            Vec3::from_array(self.position),
        )
    }

    /// World-space bounding height for a unit-height (`1.0`) base primitive centered vertically at origin.
    pub fn rendered_bounds_height(&self) -> f32 {
        self.scale[1]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum World3dPickOutcome {
    Instance {
        instance_name: String,
        node_id: String,
        instance_id: u32,
        source_key: SourceKey,
        mesh_sha256: String,
        world_pos: [f32; 3],
        bounds_height: f32,
        hit_point: [f32; 3],
        hit_distance: f32,
    },
    UiOccluded {
        overlay_id: String,
    },
    ReadOnlySky {
        scene_name: String,
        reason: String,
    },
    IgnoredDuringNavigation,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct World3dOwnerCounts {
    pub active_viewports: usize,
    pub active_assets: usize,
}

#[derive(Clone, Default)]
pub struct World3dOwnerTracker {
    active_viewports: Arc<AtomicUsize>,
    active_assets: Arc<AtomicUsize>,
}

impl World3dOwnerTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self) -> World3dOwnerCounts {
        World3dOwnerCounts {
            active_viewports: self.active_viewports.load(Ordering::SeqCst),
            active_assets: self.active_assets.load(Ordering::SeqCst),
        }
    }
}

#[derive(Debug, Error)]
pub enum World3dError {
    #[error("3D session is closed")]
    SessionClosed,

    #[error("3D source parse failed in `{0}`: {1}")]
    SourceParse(String, String),

    #[error("3D asset `{0}` invalid or unauthorized: {1}")]
    InvalidAsset(String, String),

    #[error("stale frame picking rejected: expected revision {expected}, live revision {actual}")]
    StaleFrame { expected: u64, actual: u64 },

    #[error("unmapped or ambiguous 3D instance `{node_id}`#{instance_id:?}: {reason}")]
    UnmappedOrAmbiguousInstance {
        node_id: String,
        instance_id: Option<u32>,
        reason: String,
    },

    #[error("3D raycast error: {0}")]
    Raycast(String),

    #[error("3D camera error: {0}")]
    Camera(String),

    #[error("3D light invalid: {0}")]
    InvalidLight(String),
}

/// Parses the ordinary `.at` `widget App { model { ... } }` 3D scene fields and binds `SourceKey`s.
pub fn parse_world3d_source(
    project_id: &str,
    files: &BTreeMap<String, String>,
    source_index: &SourceIndex,
) -> Result<World3dSceneConfig, World3dError> {
    let (rel_path, src) = files
        .iter()
        .find(|(p, _)| p.ends_with("app.at"))
        .or_else(|| files.iter().find(|(p, _)| p.ends_with(".at")))
        .ok_or_else(|| World3dError::SourceParse(String::new(), "missing .at source".into()))?;

    let slot_bound = read_bool_var(src, "slot_bound").unwrap_or(false);
    let scene_name = read_str_var(src, "scene_name").unwrap_or_else(|| "DuskIsland".into());
    let ground_pos = read_vec3_str(src, "ground_pos").unwrap_or([0.0, -0.5, -6.0]);
    let ground_size = read_vec3_str(src, "ground_size").unwrap_or([24.0, 1.0, 24.0]);
    let spawn_pos = read_vec3_str(src, "spawn_pos").unwrap_or([0.0, 2.0, 10.0]);
    let camera_eye = read_vec3_str(src, "camera_eye").unwrap_or(spawn_pos);
    let camera_target = read_vec3_str(src, "camera_target").unwrap_or([0.0, 1.0, -6.0]);

    let lighthouse_a_height = read_int_var(src, "lighthouse_a_height").ok_or_else(|| {
        World3dError::SourceParse(rel_path.clone(), "missing `lighthouse_a_height`".into())
    })?;
    let lighthouse_b_height = read_int_var(src, "lighthouse_b_height").ok_or_else(|| {
        World3dError::SourceParse(rel_path.clone(), "missing `lighthouse_b_height`".into())
    })?;
    if lighthouse_a_height <= 0 || lighthouse_b_height <= 0 {
        return Err(World3dError::SourceParse(
            rel_path.clone(),
            "lighthouse height must be positive".into(),
        ));
    }

    let lighthouse_a_pos = read_vec3_str(src, "lighthouse_a_pos").unwrap_or([-3.0, 0.0, -6.0]);
    let lighthouse_b_pos = read_vec3_str(src, "lighthouse_b_pos").unwrap_or([3.0, 0.0, -6.0]);
    let lighthouse_a_mesh =
        read_str_var(src, "lighthouse_a_mesh").unwrap_or_else(|| LIGHTHOUSE_MESH_ASSET_REL.into());
    let lighthouse_b_mesh =
        read_str_var(src, "lighthouse_b_mesh").unwrap_or_else(|| LIGHTHOUSE_MESH_ASSET_REL.into());

    let color_rgb = read_rgb_str(src, "sunset_sun_color").unwrap_or([255, 165, 110]);
    let warmth = read_int_var(src, "sunset_sun_warmth").unwrap_or(60);
    let sky_tint = read_str_var(src, "sky_tint").unwrap_or_else(|| "dusk-horizon".into());

    let sun_key = source_key_for_field(project_id, source_index, "sunset_sun_color")
        .or_else(|| source_key_for_field(project_id, source_index, "sunset_sun_warmth"));

    let color_f = [
        f32::from(color_rgb[0]) / 255.0,
        f32::from(color_rgb[1]) / 255.0,
        f32::from(color_rgb[2]) / 255.0,
    ];
    let dir = [-0.4_f32, -0.35, -0.85];
    // Validate through AGP directional light admissibility.
    DirLightDef::admit(dir, color_f, 1.4).map_err(|e| World3dError::InvalidLight(e.to_string()))?;

    Ok(World3dSceneConfig {
        scene_name,
        slot_bound,
        ground_pos,
        ground_size,
        spawn_pos,
        camera_eye,
        camera_target,
        lighthouse_a_height,
        lighthouse_a_pos,
        lighthouse_a_mesh,
        lighthouse_b_height,
        lighthouse_b_pos,
        lighthouse_b_mesh,
        sunset_sun: World3dLightState {
            name: "sunset_sun".into(),
            color_rgb,
            warmth,
            energy: 1.4,
            direction: dir,
            source_key: sun_key,
        },
        sky_tint,
    })
}

fn source_key_for_field(
    project_id: &str,
    index: &SourceIndex,
    field_name: &str,
) -> Option<SourceKey> {
    let candidate = SourceKey::new(
        project_id,
        "app",
        "App",
        vec![],
        vec![field_name.to_string()],
    );
    if index.get(&candidate).is_some() {
        Some(candidate)
    } else {
        // Fallback match by suffix if module name differs
        index
            .entries
            .iter()
            .find(|e| e.key.member_path.last().map(String::as_str) == Some(field_name))
            .map(|e| e.key.clone())
    }
}

fn read_str_var(src: &str, var_name: &str) -> Option<String> {
    let needle = format!("var {var_name} str = \"");
    let start = src.find(&needle)? + needle.len();
    let rest = &src[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn read_int_var(src: &str, var_name: &str) -> Option<i64> {
    let needle = format!("var {var_name} int = ");
    let start = src.find(&needle)? + needle.len();
    let rest = src[start..].trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '-')
        .unwrap_or(rest.len());
    rest[..end].parse::<i64>().ok()
}

fn read_bool_var(src: &str, var_name: &str) -> Option<bool> {
    let needle = format!("var {var_name} bool = ");
    let start = src.find(&needle)? + needle.len();
    let rest = src[start..].trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn read_vec3_str(src: &str, var_name: &str) -> Option<[f32; 3]> {
    let raw = read_str_var(src, var_name)?;
    let parts: Vec<f32> = raw
        .split(',')
        .filter_map(|p| p.trim().parse::<f32>().ok())
        .collect();
    if parts.len() == 3 && parts.iter().all(|v| v.is_finite()) {
        Some([parts[0], parts[1], parts[2]])
    } else {
        None
    }
}

fn read_rgb_str(src: &str, var_name: &str) -> Option<[u8; 3]> {
    let raw = read_str_var(src, var_name)?;
    let parts: Vec<u8> = raw
        .split(',')
        .filter_map(|p| p.trim().parse::<u8>().ok())
        .collect();
    if parts.len() == 3 {
        Some([parts[0], parts[1], parts[2]])
    } else {
        None
    }
}

struct OwnedMeshEntry {
    mesh: MeshData,
    sha256: String,
    tracker: Arc<AtomicUsize>,
}

impl Drop for OwnedMeshEntry {
    fn drop(&mut self) {
        self.tracker.fetch_sub(1, Ordering::SeqCst);
    }
}

fn build_mesh_from_asset(
    rel_path: &str,
    bytes: &[u8],
    tracker: &Arc<AtomicUsize>,
) -> Result<OwnedMeshEntry, World3dError> {
    let spec: AuthorizedMeshAssetSpec = serde_json::from_slice(bytes)
        .map_err(|e| World3dError::InvalidAsset(rel_path.into(), format!("corrupt JSON: {e}")))?;
    if spec.license.trim().is_empty() {
        return Err(World3dError::InvalidAsset(
            rel_path.into(),
            "missing asset license".into(),
        ));
    }
    if spec.kind != "cylinder"
        || !spec.radius_top.is_finite()
        || !spec.radius_bottom.is_finite()
        || !spec.height.is_finite()
        || spec.radius_top <= 0.0
        || spec.radius_bottom <= 0.0
        || spec.height <= 0.0
        || spec.radial_segments < 3
    {
        return Err(World3dError::InvalidAsset(
            rel_path.into(),
            "invalid cylinder geometry dimensions".into(),
        ));
    }
    let model = generate_primitive(&PrimitiveSpec::new(PrimitiveKind::Cylinder {
        radius_top: spec.radius_top,
        radius_bottom: spec.radius_bottom,
        height: spec.height,
        radial_segments: spec.radial_segments,
    }))
    .map_err(|e| World3dError::InvalidAsset(rel_path.into(), e.to_string()))?;
    let mesh = model
        .meshes
        .into_iter()
        .next()
        .ok_or_else(|| World3dError::InvalidAsset(rel_path.into(), "no mesh data".into()))?;
    // Validate pickability immediately via AGP PickMesh::new
    let _ = PickMesh::new(&mesh)
        .map_err(|e| World3dError::InvalidAsset(rel_path.into(), format!("invalid mesh: {e}")))?;
    let sha256 = sha256_hex(bytes);
    tracker.fetch_add(1, Ordering::SeqCst);
    Ok(OwnedMeshEntry {
        mesh,
        sha256,
        tracker: Arc::clone(tracker),
    })
}

fn ground_mesh_data() -> Result<MeshData, World3dError> {
    let model = generate_primitive(&PrimitiveSpec::new(PrimitiveKind::Box {
        width: 1.0,
        height: 1.0,
        depth: 1.0,
    }))
    .map_err(|e| World3dError::InvalidAsset("ground".into(), e.to_string()))?;
    model
        .meshes
        .into_iter()
        .next()
        .ok_or_else(|| World3dError::InvalidAsset("ground".into(), "missing ground mesh".into()))
}

pub struct World3dSession {
    pub project_id: String,
    pub revision_seq: u64,
    pub scene: World3dSceneConfig,
    pub viewport: Viewport3d,
    pub camera: Camera3d,
    camera_controller: CameraController3d,
    instances: Vec<World3dInstance>,
    ui_overlays: Vec<UiOverlayRect>,
    meshes: BTreeMap<String, OwnedMeshEntry>,
    ground_mesh: MeshData,
    viewport_tracker: Arc<AtomicUsize>,
    closed: bool,
    pick_cache_revision: u64,
}

impl Drop for World3dSession {
    fn drop(&mut self) {
        if !self.closed {
            self.closed = true;
            self.viewport_tracker.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

impl World3dSession {
    pub fn open(
        project_id: &str,
        revision_seq: u64,
        files: &BTreeMap<String, String>,
        assets: &BTreeMap<String, Vec<u8>>,
        source_index: &SourceIndex,
        tracker: &World3dOwnerTracker,
    ) -> Result<Self, World3dError> {
        let scene = parse_world3d_source(project_id, files, source_index)?;
        let mut meshes = BTreeMap::new();
        for rel in [&scene.lighthouse_a_mesh, &scene.lighthouse_b_mesh] {
            if !meshes.contains_key(rel) {
                let bytes = assets.get(rel).ok_or_else(|| {
                    World3dError::InvalidAsset(rel.clone(), "missing mesh asset in project".into())
                })?;
                let entry = build_mesh_from_asset(rel, bytes, &tracker.active_assets)?;
                meshes.insert(rel.clone(), entry);
            }
        }
        let ground_mesh = ground_mesh_data()?;

        let sha_a = meshes
            .get(&scene.lighthouse_a_mesh)
            .map(|e| e.sha256.clone())
            .unwrap_or_default();
        let sha_b = meshes
            .get(&scene.lighthouse_b_mesh)
            .map(|e| e.sha256.clone())
            .unwrap_or_default();

        let key_ground = source_key_for_field(project_id, source_index, "ground_pos");
        let key_a = source_key_for_field(project_id, source_index, "lighthouse_a_height")
            .or_else(|| source_key_for_field(project_id, source_index, "lighthouse_a_pos"));
        let key_b = source_key_for_field(project_id, source_index, "lighthouse_b_height")
            .or_else(|| source_key_for_field(project_id, source_index, "lighthouse_b_pos"));

        let instances = vec![
            World3dInstance {
                node_id: "ground".into(),
                instance_id: 0,
                instance_name: "ground".into(),
                mesh_rel_path: "__builtin_ground__".into(),
                mesh_sha256: "builtin-ground".into(),
                position: scene.ground_pos,
                scale: scene.ground_size,
                visible: true,
                editable: true,
                source_key: key_ground,
            },
            World3dInstance {
                node_id: "lighthouse".into(),
                instance_id: 1,
                instance_name: "lighthouse_a".into(),
                mesh_rel_path: scene.lighthouse_a_mesh.clone(),
                mesh_sha256: sha_a,
                // Place bottom of 1-unit-tall cylinder at ground surface y=0.
                position: [
                    scene.lighthouse_a_pos[0],
                    scene.lighthouse_a_pos[1] + (scene.lighthouse_a_height as f32) * 0.5,
                    scene.lighthouse_a_pos[2],
                ],
                scale: [1.0, scene.lighthouse_a_height as f32, 1.0],
                visible: true,
                editable: true,
                source_key: key_a,
            },
            World3dInstance {
                node_id: "lighthouse".into(),
                instance_id: 2,
                instance_name: "lighthouse_b".into(),
                mesh_rel_path: scene.lighthouse_b_mesh.clone(),
                mesh_sha256: sha_b,
                position: [
                    scene.lighthouse_b_pos[0],
                    scene.lighthouse_b_pos[1] + (scene.lighthouse_b_height as f32) * 0.5,
                    scene.lighthouse_b_pos[2],
                ],
                scale: [1.0, scene.lighthouse_b_height as f32, 1.0],
                visible: true,
                editable: true,
                source_key: key_b,
            },
        ];

        let viewport = Viewport3d {
            physical_size: [1280, 720],
            scale_factor: 1.0,
        };
        let eye = Vec3::from_array(scene.camera_eye);
        let target = Vec3::from_array(scene.camera_target);
        let projection = Projection::Perspective {
            fov_y_deg: 60.0,
            aspect: 1280.0 / 720.0,
            near: 0.1,
            far: 200.0,
        };
        let camera = Camera3d {
            eye,
            target,
            up: Vec3::Y,
            projection,
        };
        let delta = target - eye;
        let dist = delta.length().max(1.0);
        let dir = (eye - target).normalize_or_zero();
        let yaw = dir.x.atan2(dir.z);
        let pitch = (-dir.y).asin().clamp(-1.4, 1.4);
        let camera_controller = CameraController3d::new(CameraControlConfig {
            mode: CameraMode::FirstPerson,
            target,
            distance: dist,
            yaw,
            pitch,
            damping: 0.0,
            pointer_lock: true,
            ..CameraControlConfig::default()
        })
        .map_err(|e| World3dError::Camera(e.to_string()))?;

        tracker.active_viewports.fetch_add(1, Ordering::SeqCst);

        Ok(Self {
            project_id: project_id.to_string(),
            revision_seq,
            scene,
            viewport,
            camera,
            camera_controller,
            instances,
            ui_overlays: Vec::new(),
            meshes,
            ground_mesh,
            viewport_tracker: Arc::clone(&tracker.active_viewports),
            closed: false,
            pick_cache_revision: revision_seq,
        })
    }

    pub fn close(&mut self) {
        if !self.closed {
            self.closed = true;
            self.meshes.clear();
            self.viewport_tracker.fetch_sub(1, Ordering::SeqCst);
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn instances(&self) -> &[World3dInstance] {
        &self.instances
    }

    pub fn instances_mut(&mut self) -> &mut Vec<World3dInstance> {
        self.pick_cache_revision += 1;
        &mut self.instances
    }

    pub fn set_ui_overlays(&mut self, overlays: Vec<UiOverlayRect>) {
        self.ui_overlays = overlays;
    }

    pub fn set_viewport(&mut self, physical_size: [u32; 2], scale_factor: f32) {
        self.viewport = Viewport3d {
            physical_size,
            scale_factor,
        };
        let aspect = physical_size[0] as f32 / physical_size[1].max(1) as f32;
        self.camera.set_aspect(aspect);
        self.pick_cache_revision += 1;
    }

    pub fn move_camera(
        &mut self,
        input: CameraControlInput,
        dt: f32,
    ) -> Result<Camera3d, World3dError> {
        if self.closed {
            return Err(World3dError::SessionClosed);
        }
        let next = self
            .camera_controller
            .step(
                input,
                Vec3::from_array(self.scene.camera_target),
                dt,
                self.camera.projection,
            )
            .map_err(|e| World3dError::Camera(e.to_string()))?;
        self.camera = next;
        let aspect =
            self.viewport.physical_size[0] as f32 / self.viewport.physical_size[1].max(1) as f32;
        self.camera.set_aspect(aspect);
        self.pick_cache_revision += 1;
        Ok(self.camera.clone())
    }

    /// Projects a world-space point into logical screen coordinates for deterministic picking checks.
    pub fn project_world_to_logical(&self, world_pos: [f32; 3]) -> Option<[f32; 2]> {
        let mut cam = self.camera.clone();
        let [w, h] = self.viewport.physical_size;
        cam.set_aspect(w as f32 / h.max(1) as f32);
        let clip = cam.view_proj() * Vec3::from_array(world_pos).extend(1.0);
        if clip.w <= 1e-5 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        let px = (ndc.x + 1.0) * 0.5 * (w as f32);
        let py = (1.0 - ndc.y) * 0.5 * (h as f32);
        Some([
            px / self.viewport.scale_factor,
            py / self.viewport.scale_factor,
        ])
    }

    /// Picks against the frozen frame using UI priority and `agp::render3d::raycast`.
    pub fn pick_at_logical_point(
        &self,
        pointer_logical: [f32; 2],
        expected_revision: u64,
        is_navigating: bool,
    ) -> Result<World3dPickOutcome, World3dError> {
        if self.closed {
            return Err(World3dError::SessionClosed);
        }
        if expected_revision != self.revision_seq {
            return Err(World3dError::StaleFrame {
                expected: expected_revision,
                actual: self.revision_seq,
            });
        }
        if is_navigating {
            return Ok(World3dPickOutcome::IgnoredDuringNavigation);
        }

        // Strict UI priority: UI overlays occlude 3D scene picking cleanly.
        for ov in self.ui_overlays.iter().filter(|o| o.visible) {
            let [x, y, w, h] = ov.bounds;
            if pointer_logical[0] >= x
                && pointer_logical[0] <= x + w
                && pointer_logical[1] >= y
                && pointer_logical[1] <= y + h
            {
                return Ok(World3dPickOutcome::UiOccluded {
                    overlay_id: ov.id.clone(),
                });
            }
        }

        let Some(ray) = ScreenRay::from_logical_pointer(
            &self.camera,
            self.viewport,
            Vec2::new(pointer_logical[0], pointer_logical[1]),
        )
        .map_err(|e| World3dError::Raycast(e.to_string()))?
        else {
            return Ok(World3dPickOutcome::ReadOnlySky {
                scene_name: self.scene.scene_name.clone(),
                reason: "pointer outside viewport".into(),
            });
        };

        if self.instances.len() > MAX_PICKABLE_INSTANCES {
            return Err(World3dError::Raycast(
                RaycastError::InstanceBudget.to_string(),
            ));
        }

        let ground_pick =
            PickMesh::new(&self.ground_mesh).map_err(|e| World3dError::Raycast(e.to_string()))?;
        let mut pick_meshes: BTreeMap<String, PickMesh<'_>> = BTreeMap::new();
        for (rel, entry) in &self.meshes {
            let pm =
                PickMesh::new(&entry.mesh).map_err(|e| World3dError::Raycast(e.to_string()))?;
            pick_meshes.insert(rel.clone(), pm);
        }

        let mut seen_ids = BTreeSet::new();
        let mut duplicate_id = false;
        for inst in &self.instances {
            if !seen_ids.insert((inst.node_id.clone(), inst.instance_id)) {
                duplicate_id = true;
            }
        }

        let mut query = RaycastQuery::new(ray);
        for inst in self.instances.iter().filter(|i| i.visible) {
            let mesh = if inst.mesh_rel_path == "__builtin_ground__" {
                &ground_pick
            } else {
                pick_meshes.get(&inst.mesh_rel_path).ok_or_else(|| {
                    World3dError::InvalidAsset(inst.mesh_rel_path.clone(), "mesh not loaded".into())
                })?
            };
            query
                .test_mesh(
                    &inst.node_id,
                    Some(inst.instance_id),
                    mesh,
                    inst.local_to_world(),
                )
                .map_err(|e| World3dError::Raycast(e.to_string()))?;
        }

        let Some(hit) = query.finish() else {
            return Ok(World3dPickOutcome::ReadOnlySky {
                scene_name: self.scene.scene_name.clone(),
                reason: format!(
                    "sky (`{}`) in scene `{}` is read-only",
                    self.scene.sky_tint, self.scene.scene_name
                ),
            });
        };

        if duplicate_id {
            return Err(World3dError::UnmappedOrAmbiguousInstance {
                node_id: hit.node_id.to_string(),
                instance_id: hit.instance_id,
                reason: "ambiguous duplicate instance identity".into(),
            });
        }

        let inst = self
            .instances
            .iter()
            .find(|i| i.node_id == hit.node_id && Some(i.instance_id) == hit.instance_id)
            .ok_or_else(|| World3dError::UnmappedOrAmbiguousInstance {
                node_id: hit.node_id.to_string(),
                instance_id: hit.instance_id,
                reason: "hit instance has no backing frame entry".into(),
            })?;

        let source_key =
            inst.source_key
                .clone()
                .ok_or_else(|| World3dError::UnmappedOrAmbiguousInstance {
                    node_id: inst.node_id.clone(),
                    instance_id: Some(inst.instance_id),
                    reason: "instance has no unique SourceKey binding in .at source".into(),
                })?;

        Ok(World3dPickOutcome::Instance {
            instance_name: inst.instance_name.clone(),
            node_id: inst.node_id.clone(),
            instance_id: inst.instance_id,
            source_key,
            mesh_sha256: inst.mesh_sha256.clone(),
            world_pos: inst.position,
            bounds_height: inst.rendered_bounds_height(),
            hit_point: hit.point.to_array(),
            hit_distance: hit.distance,
        })
    }

    pub fn render_hash(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.scene.scene_name.as_bytes());
        h.update(self.scene.sunset_sun.warmth.to_le_bytes());
        h.update(self.scene.sunset_sun.color_rgb);
        h.update(self.camera.eye.x.to_le_bytes());
        h.update(self.camera.eye.y.to_le_bytes());
        h.update(self.camera.eye.z.to_le_bytes());
        for inst in &self.instances {
            h.update(inst.instance_name.as_bytes());
            h.update(inst.mesh_sha256.as_bytes());
            for v in inst.position.iter().chain(inst.scale.iter()) {
                h.update(v.to_le_bytes());
            }
            h.update([u8::from(inst.visible)]);
        }
        format!("{:x}", h.finalize())
    }
}
