//! PLAN-011: Native AGE `view-3d` GPU viewport session with strict same-frame
//! raycast synchronization (`agp::render3d::lighting_env` + `MeshPipeline` + `raycast`).

use crate::gameplay3d::Atmosphere3dPreset;
use crate::language::{LanguagePort, SourceDiagnostic, VerifiedKind};
use crate::physics3d::{
    extract_colliders_from_scene, ColliderBox3d, DynamicPrimitiveKind, DynamicVisual3d,
};
use ace_av::age_package::{ObservedLightingEnvScene, ObservedPrimitiveSpec};
use agp::assets::{MeshData, ModelData};
use agp::render3d::lighting_env::{
    BlendMode, DirLightDef, EnvLightDef, FogDef, HemisphereLightDef, InstancedLitBatch,
    InstancedLitItem, LightingEnvFrame, MaterialMaps, PointLightDef, SkyDef, SpotLightDef,
};
use agp::render3d::pipeline::{MeshPipeline, MeshStore};
use agp::render3d::postfx::PostFxDef;
use agp::render3d::procedural::{generate_primitive, PrimitiveKind, PrimitiveSpec};
use agp::render3d::raycast::{PickMesh, RaycastQuery, ScreenRay, Viewport3d};
use agp::render3d::{Camera3d, Projection};
use agp::renderer::capture::{capture_png, sha256_hex};
use agp::renderer::{GpuDevice, OffscreenTarget, RendererError};
use forge_project::{SourceEntryKind, SourceIndex, SourceKey};
use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use thiserror::Error;

/// Ownership counter proving `View3dGpuSession` releases all tracked sessions cleanly.
#[derive(Clone, Debug, Default)]
pub struct View3dGpuOwnerTracker {
    pub active_sessions: Arc<AtomicUsize>,
}

impl View3dGpuOwnerTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_count(&self) -> usize {
        self.active_sessions.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Error)]
pub enum View3dGpuError {
    #[error("project is not a valid `view-3d` profile")]
    NotView3d,

    #[error("`view-3d` compilation failed: {0}")]
    Compile(String),

    #[error("GPU renderer error: {0}")]
    Renderer(#[from] RendererError),

    #[error("`view-3d` scene error: {0}")]
    Scene(String),

    #[error("raycast error: {0}")]
    Raycast(String),

    #[error("session is already closed")]
    Closed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum View3dGpuPickOutcome {
    Hit {
        instance_name: String,
        source_key: Option<SourceKey>,
        distance: f32,
        world_point: [f32; 3],
    },
    BlockedByUiOverlay,
    SkyOrEmpty,
    FrameRevisionMismatch {
        expected: u64,
        got: u64,
    },
    OutOfBounds,
}

#[derive(Clone, Debug)]
pub struct View3dRenderCapture {
    pub png_bytes: Vec<u8>,
    pub sha256: String,
    pub distinct_rgb_samples: usize,
    pub width: u32,
    pub height: u32,
    pub instance_count: usize,
}

/// Axis handle for 3D transform gizmos in `Edit` mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoAxis3d {
    X,
    Y,
    Z,
}

impl GizmoAxis3d {
    pub fn unit_dir(self) -> Vec3 {
        match self {
            GizmoAxis3d::X => Vec3::X,
            GizmoAxis3d::Y => Vec3::Y,
            GizmoAxis3d::Z => Vec3::Z,
        }
    }

    pub fn axis_index(self) -> usize {
        match self {
            GizmoAxis3d::X => 0,
            GizmoAxis3d::Y => 1,
            GizmoAxis3d::Z => 2,
        }
    }
}

#[derive(Clone)]
pub struct FrozenView3dInstance {
    pub instance_name: String,
    pub mesh: MeshData,
    pub transform: Mat4,
    pub world_center: Vec3,
    pub pickable: bool,
    pub source_key: Option<SourceKey>,
}

// Group the submeshes of an imported model once, outside the frame loop.
fn world_bounds(instances: &[FrozenView3dInstance]) -> BTreeMap<String, (Vec3, Vec3)> {
    let mut bounds = BTreeMap::new();
    for instance in instances
        .iter()
        .filter(|i| i.pickable && !i.mesh.positions.is_empty())
    {
        let (lo, hi) = bounds
            .entry(instance.instance_name.clone())
            .or_insert((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)));
        for &vertex in &instance.mesh.positions {
            let point = instance
                .transform
                .transform_point3(Vec3::from_array(vertex));
            *lo = lo.min(point);
            *hi = hi.max(point);
        }
    }
    bounds
}

// Meshes and their bounds change together on reload. Retain the previous geometry
// until the next frame is displayed, without copying every mesh on every render.
#[derive(Default)]
struct SceneGeometry {
    instances: Vec<FrozenView3dInstance>,
    bounds: BTreeMap<String, (Vec3, Vec3)>,
}

impl SceneGeometry {
    fn new(instances: Vec<FrozenView3dInstance>) -> Self {
        Self {
            bounds: world_bounds(&instances),
            instances,
        }
    }

    fn center(&self, name: &str, offsets: &BTreeMap<String, Vec3>) -> Option<Vec3> {
        let instance = self.instances.iter().find(|i| i.instance_name == name)?;
        Some(instance.world_center + offsets.get(name).copied().unwrap_or_default())
    }
}

fn gizmo_length(camera: &Camera3d, center: Vec3) -> f32 {
    (camera.eye.distance(center) * 0.28).clamp(1.35, 3.8)
}

#[derive(Clone)]
struct BasePrimitiveVisual {
    instance_name: String,
    key: (String, String),
    matrix: Mat4,
    color: [f32; 4],
    metallic: f32,
    roughness: f32,
    emissive: [f32; 3],
    normal_scale: f32,
    transparent: bool,
    blending: BlendMode,
    view_space: bool,
    material_maps: MaterialMaps,
}

#[derive(Clone)]
struct FrozenView3dFrame {
    camera: Camera3d,
    width: u32,
    height: u32,
    scale: f32,
    revision_seq: u64,
    geometry: Arc<SceneGeometry>,
    preview_offsets: BTreeMap<String, Vec3>,
}

impl FrozenView3dFrame {
    fn viewport(&self) -> Viewport3d {
        Viewport3d {
            physical_size: [self.width, self.height],
            scale_factor: self.scale,
        }
    }

    fn logical_size(&self) -> [f32; 2] {
        [
            self.width as f32 / self.scale,
            self.height as f32 / self.scale,
        ]
    }

    fn project(&self, point: Vec3) -> Option<[f32; 2]> {
        let clip = self.camera.view_proj() * point.extend(1.0);
        if clip.w <= 1e-6 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        if !(-1.0..=1.0).contains(&ndc.z) {
            return None;
        }
        let [w, h] = self.logical_size();
        Some([(ndc.x * 0.5 + 0.5) * w, (0.5 - ndc.y * 0.5) * h])
    }
}

#[cfg(test)]
#[test]
fn plan044_projection_and_ray_round_trip_at_scaled_dpi() {
    let point = Vec3::new(0.4, 0.2, 0.0);
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let frame = FrozenView3dFrame {
            camera: Camera3d {
                eye: Vec3::new(0.0, 0.0, 5.0),
                target: Vec3::ZERO,
                up: Vec3::Y,
                projection: Projection::Perspective {
                    fov_y_deg: 45.0,
                    aspect: 1.5,
                    near: 0.1,
                    far: 100.0,
                },
            },
            width: (960.0 * scale) as u32,
            height: (640.0 * scale) as u32,
            revision_seq: 1,
            scale,
            geometry: Arc::default(),
            preview_offsets: BTreeMap::new(),
        };
        assert_eq!(frame.project(Vec3::ZERO), Some([480.0, 320.0]));
        let projected = frame.project(point).unwrap();
        let ray = ScreenRay::from_logical_pointer(
            &frame.camera,
            frame.viewport(),
            Vec2::from_array(projected),
        )
        .unwrap()
        .unwrap();
        assert!((point - ray.origin()).cross(ray.direction()).length() < 0.001);
    }
}

struct UploadedMeshSlot {
    model: Arc<ModelData>,
    mesh_index: usize,
    force_uv: bool,
}

struct ProjectedGpuScene {
    models: BTreeMap<(String, String), UploadedMeshSlot>,
    frame: LightingEnvFrame,
    camera: Camera3d,
    instances: Vec<FrozenView3dInstance>,
    base_primitives: Vec<BasePrimitiveVisual>,
    static_colliders: Vec<ColliderBox3d>,
}

/// Real GPU-backed `view-3d` scene host synchronized frame-for-frame with `raycast`.
pub struct View3dGpuSession {
    gpu: Arc<GpuDevice>,
    target: OffscreenTarget,
    scale: f32,
    pipeline: MeshPipeline,
    store: MeshStore,
    frame: LightingEnvFrame,
    source_camera: Camera3d,
    camera: Camera3d,
    orbit_yaw: f32,
    orbit_pitch: f32,
    orbit_distance: f32,
    base_primitives: Vec<BasePrimitiveVisual>,
    static_colliders: Vec<ColliderBox3d>,
    base_hemisphere: Option<HemisphereLightDef>,
    base_directionals: Vec<DirLightDef>,
    base_points: Vec<PointLightDef>,
    base_sky: Option<SkyDef>,
    base_fog: Option<FogDef>,
    atmosphere_override: Option<Atmosphere3dPreset>,
    dynamic_point_light: Option<([f32; 3], [f32; 3], f32)>,
    highlighted_instance: Option<String>,
    gizmo_key: (String, String),
    dynamic_mesh_keys: BTreeMap<DynamicPrimitiveKind, (String, String)>,
    dynamic_visuals: Vec<DynamicVisual3d>,
    gizmo_enabled: bool,
    preview_offsets: BTreeMap<String, Vec3>,
    revision_seq: u64,
    geometry: Arc<SceneGeometry>,
    frozen: FrozenView3dFrame,
    tracker: Option<View3dGpuOwnerTracker>,
    closed: bool,
}

impl Drop for View3dGpuSession {
    fn drop(&mut self) {
        self.release_inner();
    }
}

impl View3dGpuSession {
    pub fn open_project(
        files: &BTreeMap<String, String>,
        source_index: Option<&SourceIndex>,
        revision_seq: u64,
        width: u32,
        height: u32,
        tracker: Option<&View3dGpuOwnerTracker>,
    ) -> Result<Self, View3dGpuError> {
        let empty_assets = BTreeMap::new();
        Self::open_project_with_assets(
            files,
            &empty_assets,
            source_index,
            revision_seq,
            width,
            height,
            tracker,
        )
    }

    pub fn open_project_with_assets(
        files: &BTreeMap<String, String>,
        asset_files: &BTreeMap<String, Vec<u8>>,
        source_index: Option<&SourceIndex>,
        revision_seq: u64,
        width: u32,
        height: u32,
        tracker: Option<&View3dGpuOwnerTracker>,
    ) -> Result<Self, View3dGpuError> {
        let gpu = Arc::new(GpuDevice::new()?);
        Self::open_project_with_gpu_and_assets(
            gpu,
            files,
            asset_files,
            source_index,
            revision_seq,
            width,
            height,
            tracker,
        )
    }

    pub fn open_project_with_gpu(
        gpu: Arc<GpuDevice>,
        files: &BTreeMap<String, String>,
        source_index: Option<&SourceIndex>,
        revision_seq: u64,
        width: u32,
        height: u32,
        tracker: Option<&View3dGpuOwnerTracker>,
    ) -> Result<Self, View3dGpuError> {
        let empty_assets = BTreeMap::new();
        Self::open_project_with_gpu_and_assets(
            gpu,
            files,
            &empty_assets,
            source_index,
            revision_seq,
            width,
            height,
            tracker,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open_project_with_gpu_and_assets(
        gpu: Arc<GpuDevice>,
        files: &BTreeMap<String, String>,
        asset_files: &BTreeMap<String, Vec<u8>>,
        source_index: Option<&SourceIndex>,
        revision_seq: u64,
        width: u32,
        height: u32,
        tracker: Option<&View3dGpuOwnerTracker>,
    ) -> Result<Self, View3dGpuError> {
        let w = width.max(64);
        let h = height.max(64);
        let projected =
            build_projected_scene(files, asset_files, source_index, w as f32 / h as f32)?;

        let mut store = MeshStore::default();
        for slot in projected.models.values() {
            if slot.force_uv {
                store.get_or_upload_scene_with_uv(&gpu, &slot.model, slot.mesh_index)?;
            } else {
                store.get_or_upload_scene(&gpu, &slot.model, slot.mesh_index)?;
            }
        }
        let gizmo_key = upload_gizmo_axis_mesh(&gpu, &mut store)?;
        let dynamic_mesh_keys = upload_dynamic_primitive_meshes(&gpu, &mut store)?;

        let mut pipeline = MeshPipeline::new_scene(&gpu, OffscreenTarget::FORMAT)?;
        pipeline
            .set_lighting_env_frame(&gpu, Some(projected.frame.clone()))
            .map_err(|e| View3dGpuError::Renderer(RendererError::ReportIo(e.to_string())))?;

        let target = OffscreenTarget::new_sampled(&gpu, w, h)?;
        let geometry = Arc::new(SceneGeometry::new(projected.instances));
        let frozen = FrozenView3dFrame {
            camera: projected.camera.clone(),
            width: w,
            height: h,
            scale: 1.0,
            revision_seq,
            geometry: Arc::clone(&geometry),
            preview_offsets: BTreeMap::new(),
        };

        if let Some(tr) = tracker {
            tr.active_sessions.fetch_add(1, Ordering::SeqCst);
        }

        let base_hemisphere = projected.frame.hemisphere;
        let base_directionals = projected.frame.directionals.clone();
        let base_points = projected.frame.points.clone();
        let base_sky = projected.frame.sky;
        let base_fog = projected.frame.fog;

        let (orbit_yaw, orbit_pitch, orbit_distance) = orbit_from_camera(&projected.camera);
        Ok(Self {
            gpu,
            target,
            scale: 1.0,
            pipeline,
            store,
            frame: projected.frame,
            source_camera: projected.camera.clone(),
            camera: projected.camera,
            orbit_yaw,
            orbit_pitch,
            orbit_distance,
            base_primitives: projected.base_primitives,
            static_colliders: projected.static_colliders,
            base_hemisphere,
            base_directionals,
            base_points,
            base_sky,
            base_fog,
            atmosphere_override: None,
            dynamic_point_light: None,
            highlighted_instance: None,
            gizmo_key,
            dynamic_mesh_keys,
            dynamic_visuals: Vec::new(),
            gizmo_enabled: true,
            preview_offsets: BTreeMap::new(),
            revision_seq,
            geometry,
            frozen,
            tracker: tracker.cloned(),
            closed: false,
        })
    }

    /// Recompile and stage new `view-3d` sources; compile errors fail closed
    /// without disturbing the currently rendered scene or GPU state.
    pub fn reload_project(
        &mut self,
        files: &BTreeMap<String, String>,
        source_index: Option<&SourceIndex>,
        revision_seq: u64,
    ) -> Result<(), View3dGpuError> {
        let empty_assets = BTreeMap::new();
        self.reload_project_with_assets(files, &empty_assets, source_index, revision_seq)
    }

    pub fn reload_project_with_assets(
        &mut self,
        files: &BTreeMap<String, String>,
        asset_files: &BTreeMap<String, Vec<u8>>,
        source_index: Option<&SourceIndex>,
        revision_seq: u64,
    ) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        let aspect = self.target.width as f32 / self.target.height.max(1) as f32;
        let mut projected = build_projected_scene(files, asset_files, source_index, aspect)?;
        // Object edits, undo and asset reloads keep the editor's orbit, pan and
        // zoom. Only a changed scene camera replaces the navigated viewpoint.
        let camera = if self.source_camera == projected.camera {
            self.camera.clone()
        } else {
            projected.camera.clone()
        };
        projected.frame.eye_pos = camera.eye;
        projected.frame.camera_vp = Some(camera.view_proj());

        let mut next_store = MeshStore::default();
        for slot in projected.models.values() {
            if slot.force_uv {
                next_store.get_or_upload_scene_with_uv(&self.gpu, &slot.model, slot.mesh_index)?;
            } else {
                next_store.get_or_upload_scene(&self.gpu, &slot.model, slot.mesh_index)?;
            }
        }
        self.gizmo_key = upload_gizmo_axis_mesh(&self.gpu, &mut next_store)?;
        self.dynamic_mesh_keys = upload_dynamic_primitive_meshes(&self.gpu, &mut next_store)?;
        self.preview_offsets.clear();
        self.pipeline
            .set_lighting_env_frame(&self.gpu, Some(projected.frame.clone()))
            .map_err(|e| View3dGpuError::Renderer(RendererError::ReportIo(e.to_string())))?;

        self.store = next_store;
        self.frame = projected.frame;
        self.source_camera = projected.camera;
        self.camera = camera;
        let (yaw, pitch, dist) = orbit_from_camera(&self.camera);
        self.orbit_yaw = yaw;
        self.orbit_pitch = pitch;
        self.orbit_distance = dist;
        self.base_primitives = projected.base_primitives;
        self.static_colliders = projected.static_colliders;
        self.base_hemisphere = self.frame.hemisphere;
        self.base_directionals = self.frame.directionals.clone();
        self.base_points = self.frame.points.clone();
        self.base_sky = self.frame.sky;
        self.base_fog = self.frame.fog;
        self.geometry = Arc::new(SceneGeometry::new(projected.instances));
        self.revision_seq = revision_seq;
        if self.atmosphere_override.is_some() || self.dynamic_point_light.is_some() {
            self.apply_atmosphere_and_lights()?;
        }
        if !self.dynamic_visuals.is_empty() {
            self.rebuild_batches()?;
        }
        if let Some(hl) = self.highlighted_instance.clone() {
            self.set_highlighted_instance(Some(&hl))?;
        }
        Ok(())
    }

    /// Physical target dimensions and logical input scale are frozen together on render.
    pub fn set_scale_factor(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0.0 {
            self.scale = scale;
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        let w = width.max(64);
        let h = height.max(64);
        self.target.resize(&self.gpu, w, h)?;
        let aspect = (w as f32 / h as f32).max(0.1);
        self.camera.set_aspect(aspect);
        self.source_camera.set_aspect(aspect);
        let vp = self.camera.view_proj();
        self.frame.eye_pos = self.camera.eye;
        self.frame.camera_vp = Some(vp);
        self.pipeline
            .set_lighting_env_frame(&self.gpu, Some(self.frame.clone()))
            .map_err(|e| View3dGpuError::Renderer(RendererError::ReportIo(e.to_string())))?;
        Ok(())
    }

    pub fn set_play_camera(
        &mut self,
        eye: [f32; 3],
        target: [f32; 3],
    ) -> Result<(), View3dGpuError> {
        if let Projection::Perspective { fov_y_deg, .. } = &mut self.camera.projection {
            *fov_y_deg = crate::play_camera::FOV_Y_DEG;
        }
        self.update_eye_target(eye, target)
    }

    pub fn set_camera(&mut self, eye: [f32; 3], target: [f32; 3]) -> Result<(), View3dGpuError> {
        self.camera.projection = self.source_camera.projection;
        self.update_eye_target(eye, target)
    }

    fn update_eye_target(&mut self, eye: [f32; 3], target: [f32; 3]) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        self.camera.eye = Vec3::from_array(eye);
        self.camera.target = Vec3::from_array(target);
        let (yaw, pitch, dist) = orbit_from_camera(&self.camera);
        self.orbit_yaw = yaw;
        self.orbit_pitch = pitch;
        self.orbit_distance = dist;
        self.apply_camera_to_frame()
    }

    /// Orbit camera around `camera.target` while clamping pitch and preserving `orbit_distance`.
    pub fn orbit_camera(&mut self, delta_yaw: f32, delta_pitch: f32) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        self.orbit_yaw += delta_yaw;
        self.orbit_pitch = (self.orbit_pitch + delta_pitch).clamp(-1.45, 1.45);
        self.recompute_eye_from_orbit()
    }

    /// Translate both camera eye and target in view-aligned right/up screen directions.
    pub fn pan_camera(&mut self, dx: f32, dy: f32) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        let forward = (self.camera.target - self.camera.eye).normalize_or_zero();
        let right = forward.cross(self.camera.up).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        let scale = self.orbit_distance * 0.0025;
        let delta = right * (-dx * scale) + up * (dy * scale);
        self.camera.eye += delta;
        self.camera.target += delta;
        self.apply_camera_to_frame()
    }

    /// Adjust spherical orbit distance (`wheel_delta > 0` zooms in, `< 0` zooms out).
    pub fn zoom_camera(&mut self, wheel_delta: f32) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        let factor = (1.0 - wheel_delta * 0.12).clamp(0.4, 2.0);
        self.orbit_distance = (self.orbit_distance * factor).clamp(0.8, 120.0);
        self.recompute_eye_from_orbit()
    }

    /// Highlight (or clear highlight on) a rendered 3D instance without altering pick geometry.
    pub fn set_highlighted_instance(&mut self, name: Option<&str>) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        self.highlighted_instance = name.map(str::to_string);
        self.rebuild_batches()
    }

    pub fn set_gizmo_enabled(&mut self, enabled: bool) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        if self.gizmo_enabled != enabled {
            self.gizmo_enabled = enabled;
            self.rebuild_batches()?;
        }
        Ok(())
    }

    pub fn set_instance_preview_offset(
        &mut self,
        instance_name: &str,
        delta: Vec3,
    ) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        if delta.length_squared() < 1e-8 {
            self.preview_offsets.remove(instance_name);
        } else {
            self.preview_offsets
                .insert(instance_name.to_string(), delta);
        }
        self.rebuild_batches()
    }

    pub fn clear_preview_offsets(&mut self) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        if !self.preview_offsets.is_empty() {
            self.preview_offsets.clear();
            self.rebuild_batches()?;
        }
        Ok(())
    }

    fn gizmo_anchor_and_len(&self) -> Option<(Vec3, f32)> {
        let sel = self.highlighted_instance.as_deref()?;
        let center = self
            .frozen
            .geometry
            .center(sel, &self.frozen.preview_offsets)?;
        Some((center, gizmo_length(&self.frozen.camera, center)))
    }

    pub fn gizmo_axis_screen_point(&self, axis: GizmoAxis3d) -> Option<[f32; 2]> {
        if !self.gizmo_enabled {
            return None;
        }
        let (center, len) = self.gizmo_anchor_and_len()?;
        let tip = center + axis.unit_dir() * (len * 0.65);
        self.frozen.project(tip)
    }

    pub fn hit_test_gizmo_3d(&self, logical_pt: [f32; 2]) -> Option<GizmoAxis3d> {
        if !self.gizmo_enabled || self.closed {
            return None;
        }
        let (center, len) = self.gizmo_anchor_and_len()?;
        let vp = self.frozen.viewport();
        let ray = ScreenRay::from_logical_pointer(
            &self.frozen.camera,
            vp,
            Vec2::new(logical_pt[0], logical_pt[1]),
        )
        .ok()??;
        let mut best: Option<(GizmoAxis3d, f32)> = None;
        for axis in [GizmoAxis3d::X, GizmoAxis3d::Y, GizmoAxis3d::Z] {
            let dir = axis.unit_dir();
            let (dist, s) =
                ray_segment_closest(ray.origin(), ray.direction(), center, dir, 0.05 * len, len);
            let _ = s;
            let threshold = (0.16 * len).max(0.14);
            if dist <= threshold && best.is_none_or(|(_, b_dist)| dist < b_dist) {
                best = Some((axis, dist));
            }
        }
        best.map(|(a, _)| a)
    }

    pub fn project_gizmo_drag_3d(
        &self,
        axis: GizmoAxis3d,
        start_pt: [f32; 2],
        cur_pt: [f32; 2],
    ) -> Option<Vec3> {
        let (center, _) = self.gizmo_anchor_and_len()?;
        let vp = self.frozen.viewport();
        let r0 = ScreenRay::from_logical_pointer(
            &self.frozen.camera,
            vp,
            Vec2::new(start_pt[0], start_pt[1]),
        )
        .ok()??;
        let r1 = ScreenRay::from_logical_pointer(
            &self.frozen.camera,
            vp,
            Vec2::new(cur_pt[0], cur_pt[1]),
        )
        .ok()??;
        let dir = axis.unit_dir();
        let s0 = ray_line_closest_param(r0.origin(), r0.direction(), center, dir);
        let s1 = ray_line_closest_param(r1.origin(), r1.direction(), center, dir);
        Some(dir * (s1 - s0))
    }

    fn rebuild_batches(&mut self) -> Result<(), View3dGpuError> {
        let mut batches = self
            .base_primitives
            .iter()
            .map(|prim| {
                let is_selected = self
                    .highlighted_instance
                    .as_deref()
                    .map(|sel| sel == prim.instance_name)
                    .unwrap_or(false);
                let delta = self
                    .preview_offsets
                    .get(&prim.instance_name)
                    .copied()
                    .unwrap_or(Vec3::ZERO);
                let matrix = Mat4::from_translation(delta) * prim.matrix;
                let (color, emissive) = if is_selected {
                    if prim.material_maps.is_empty() {
                        // Keep the original material legible under a warm selection light.
                        let [r, g, b, a] = prim.color;
                        (
                            [r * 0.65 + 0.35, g * 0.65 + 0.29, b * 0.65 + 0.18, a],
                            [
                                0.27 + prim.emissive[0] * 0.52,
                                0.19 + prim.emissive[1] * 0.52,
                                0.08 + prim.emissive[2] * 0.52,
                            ],
                        )
                    } else {
                        ([1.0, 0.96, 0.74, 1.0], [0.22, 0.16, 0.04])
                    }
                } else {
                    (prim.color, prim.emissive)
                };
                let item =
                    InstancedLitItem::admit(matrix, color, prim.metallic, prim.roughness, emissive)
                        .and_then(|it| it.with_normal_scale(prim.normal_scale))
                        .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
                InstancedLitBatch::admit(prim.key.clone(), vec![item])
                    .map_err(|e| View3dGpuError::Scene(e.to_string()))
                    .map(|b| {
                        b.with_material(prim.transparent, prim.blending, prim.material_maps.clone())
                            .with_view_space(prim.view_space)
                    })
            })
            .collect::<Result<Vec<_>, View3dGpuError>>()?;

        if self.gizmo_enabled {
            if let Some(sel) = self.highlighted_instance.as_deref() {
                if let Some(center) = self.geometry.center(sel, &self.preview_offsets) {
                    let len = gizmo_length(&self.camera, center);
                    let specs = [
                        (
                            Vec3::X,
                            Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2),
                            [0.98, 0.22, 0.22, 1.0],
                            [0.85, 0.12, 0.12],
                        ),
                        (
                            Vec3::Y,
                            Quat::IDENTITY,
                            [0.22, 0.96, 0.35, 1.0],
                            [0.12, 0.85, 0.20],
                        ),
                        (
                            Vec3::Z,
                            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                            [0.25, 0.55, 1.0, 1.0],
                            [0.15, 0.38, 0.95],
                        ),
                    ];
                    for (dir, rot, color, emissive) in specs {
                        let mat = Mat4::from_scale_rotation_translation(
                            Vec3::new(1.0, len, 1.0),
                            rot,
                            center + dir * (len * 0.5),
                        );
                        let item = InstancedLitItem::admit(mat, color, 0.1, 0.5, emissive)
                            .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
                        let batch = InstancedLitBatch::admit(self.gizmo_key.clone(), vec![item])
                            .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
                        batches.push(batch);
                    }
                }
            }
        }

        for vis in &self.dynamic_visuals {
            let Some(key) = self.dynamic_mesh_keys.get(&vis.kind) else {
                continue;
            };
            let rot = Quat::from_euler(
                EulerRot::XYZ,
                vis.rotation[0],
                vis.rotation[1],
                vis.rotation[2],
            );
            let mat = Mat4::from_scale_rotation_translation(
                Vec3::from_array(vis.scale),
                rot,
                Vec3::from_array(vis.position),
            );
            let item = InstancedLitItem::admit(
                mat,
                vis.color,
                vis.metallic,
                vis.roughness.clamp(0.05, 1.0),
                vis.emissive,
            )
            .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
            let mut batch = InstancedLitBatch::admit(key.clone(), vec![item])
                .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
            if vis.color[3] < 0.99 {
                batch = batch.with_material(true, BlendMode::Normal, MaterialMaps::default());
            }
            batches.push(batch);
        }

        self.frame.batches = batches;
        self.pipeline
            .set_lighting_env_frame(&self.gpu, Some(self.frame.clone()))
            .map_err(|e| View3dGpuError::Renderer(RendererError::ReportIo(e.to_string())))?;
        Ok(())
    }

    pub fn static_colliders(&self) -> &[ColliderBox3d] {
        &self.static_colliders
    }

    pub fn set_dynamic_visuals(
        &mut self,
        visuals: Vec<DynamicVisual3d>,
    ) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        if self.dynamic_visuals == visuals {
            return Ok(());
        }
        self.dynamic_visuals = visuals;
        self.rebuild_batches()
    }

    pub fn clear_dynamic_visuals(&mut self) -> Result<(), View3dGpuError> {
        if self.dynamic_visuals.is_empty() {
            return Ok(());
        }
        self.dynamic_visuals.clear();
        self.rebuild_batches()
    }

    pub fn set_atmosphere_override(
        &mut self,
        preset: Option<Atmosphere3dPreset>,
    ) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        if self.atmosphere_override == preset {
            return Ok(());
        }
        self.atmosphere_override = preset;
        self.apply_atmosphere_and_lights()
    }

    pub fn set_dynamic_point_light(
        &mut self,
        light: Option<([f32; 3], [f32; 3], f32)>,
    ) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        if self.dynamic_point_light == light {
            return Ok(());
        }
        self.dynamic_point_light = light;
        self.apply_atmosphere_and_lights()
    }

    fn apply_atmosphere_and_lights(&mut self) -> Result<(), View3dGpuError> {
        if let Some(preset) = self.atmosphere_override {
            let (
                hemi_sky,
                hemi_ground,
                hemi_energy,
                sun_dir,
                sun_color,
                sun_energy,
                turbidity,
                rayleigh,
                sky_exposure,
                fog_color,
                fog_density,
            ) = preset.atmosphere_params();
            self.frame.hemisphere = Some(
                HemisphereLightDef::admit(hemi_sky, hemi_ground, hemi_energy)
                    .map_err(|e| View3dGpuError::Scene(e.to_string()))?,
            );
            let sun = DirLightDef::admit(sun_dir, sun_color, sun_energy)
                .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
            self.frame.directionals = vec![sun];
            self.frame.sky = Some(
                SkyDef::admit(sun_dir, turbidity, rayleigh, 0.006, 0.8, sky_exposure)
                    .map_err(|e| View3dGpuError::Scene(e.to_string()))?,
            );
            self.frame.fog = Some(
                FogDef::admit("exp2", fog_color, 8.0, 90.0, fog_density, 0.0, 20.0)
                    .map_err(|e| View3dGpuError::Scene(e.to_string()))?,
            );
        } else {
            self.frame.hemisphere = self.base_hemisphere;
            self.frame.directionals = self.base_directionals.clone();
            self.frame.sky = self.base_sky;
            self.frame.fog = self.base_fog;
        }

        let mut points = self.base_points.clone();
        if let Some((pos, color, energy)) = self.dynamic_point_light {
            let pt = PointLightDef::admit(pos, color, energy.clamp(0.0, 8.0), 18.0, 2.0)
                .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
            points.push(pt);
        }
        self.frame.points = points;
        self.pipeline
            .set_lighting_env_frame(&self.gpu, Some(self.frame.clone()))
            .map_err(|e| View3dGpuError::Renderer(RendererError::ReportIo(e.to_string())))?;
        Ok(())
    }

    pub fn camera_eye_target(&self) -> ([f32; 3], [f32; 3]) {
        (self.camera.eye.to_array(), self.camera.target.to_array())
    }

    pub fn highlighted_instance(&self) -> Option<&str> {
        self.highlighted_instance.as_deref()
    }

    pub fn frozen_instance_center(&self, name: &str) -> Option<[f32; 3]> {
        self.frozen
            .geometry
            .center(name, &self.frozen.preview_offsets)
            .map(|center| center.to_array())
    }

    fn recompute_eye_from_orbit(&mut self) -> Result<(), View3dGpuError> {
        let cos_p = self.orbit_pitch.cos();
        let offset = Vec3::new(
            self.orbit_distance * cos_p * self.orbit_yaw.sin(),
            self.orbit_distance * self.orbit_pitch.sin(),
            self.orbit_distance * cos_p * self.orbit_yaw.cos(),
        );
        self.camera.eye = self.camera.target + offset;
        self.apply_camera_to_frame()
    }

    fn apply_camera_to_frame(&mut self) -> Result<(), View3dGpuError> {
        let vp = self.camera.view_proj();
        self.frame.eye_pos = self.camera.eye;
        self.frame.camera_vp = Some(vp);
        // The handles have a camera-relative length. Update the drawn axes
        // with the same camera that will be frozen for pointer hit testing.
        if self.gizmo_enabled && self.highlighted_instance.is_some() {
            return self.rebuild_batches();
        }
        self.pipeline
            .set_lighting_env_frame(&self.gpu, Some(self.frame.clone()))
            .map_err(|e| View3dGpuError::Renderer(RendererError::ReportIo(e.to_string())))?;
        Ok(())
    }

    pub fn target_view(&self) -> &agp::renderer::OffscreenTarget {
        &self.target
    }

    /// Render directly into `self.target` and synchronize `frozen` state to the exact rendered frame.
    pub fn render_gpu_frame(&mut self) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        let vp = self.camera.view_proj();
        self.frame.eye_pos = self.camera.eye;
        self.frame.camera_vp = Some(vp);
        self.pipeline.render_lighting_env(
            &self.gpu,
            self.target.view(),
            self.target.width,
            self.target.height,
            [0.025, 0.032, 0.048, 1.0],
            &vp,
            &self.store,
            &self.frame,
        )?;
        self.gpu.wait_idle();
        self.frozen = FrozenView3dFrame {
            camera: self.camera.clone(),
            width: self.target.width,
            height: self.target.height,
            scale: self.scale,
            revision_seq: self.revision_seq,
            geometry: Arc::clone(&self.geometry),
            preview_offsets: self.preview_offsets.clone(),
        };
        Ok(())
    }

    /// Render one live GPU frame and return PNG bytes + SHA-256 + pixel sample diversity.
    pub fn render_frame_png(&mut self) -> Result<View3dRenderCapture, View3dGpuError> {
        self.render_gpu_frame()?;
        let (png_bytes, rgba) = capture_png(&self.gpu, &self.target)?;
        let sha256 = sha256_hex(&png_bytes);
        let mut distinct = HashSet::new();
        let step_x = (rgba.width() / 64).max(1);
        let step_y = (rgba.height() / 64).max(1);
        for y in (0..rgba.height()).step_by(step_y as usize) {
            for x in (0..rgba.width()).step_by(step_x as usize) {
                let p = rgba.get_pixel(x, y).0;
                distinct.insert([p[0], p[1], p[2]]);
            }
        }
        Ok(View3dRenderCapture {
            png_bytes,
            sha256,
            distinct_rgb_samples: distinct.len(),
            width: self.frozen.width,
            height: self.frozen.height,
            instance_count: self.frozen.geometry.instances.len(),
        })
    }

    /// Project a named instance's world center into screen coordinates of the most recent GPU frame.
    pub fn screen_point_for_instance(&self, name: &str) -> Option<[f32; 2]> {
        let center = self
            .frozen
            .geometry
            .center(name, &self.frozen.preview_offsets)?;
        self.frozen.project(center)
    }

    /// Logical selection rectangle from the last rendered camera. Project only
    /// eight corners per frame, even for dense assets. Fall back to the pivot
    /// for a near-plane crossing instead of projecting behind the camera.
    pub fn selection_rect(&self, name: &str) -> Option<[f32; 4]> {
        let fallback = || {
            self.screen_point_for_instance(name)
                .map(|[x, y]| [x, y, 1., 1.])
        };
        let Some(&(lo, hi)) = self.frozen.geometry.bounds.get(name) else {
            return fallback();
        };
        let offset = self
            .frozen
            .preview_offsets
            .get(name)
            .copied()
            .unwrap_or_default();
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for x in [lo.x, hi.x] {
            for y in [lo.y, hi.y] {
                for z in [lo.z, hi.z] {
                    let Some(p) = self.frozen.project(Vec3::new(x, y, z) + offset) else {
                        return fallback();
                    };
                    let p = Vec2::from_array(p);
                    min = min.min(p);
                    max = max.max(p);
                }
            }
        }
        Some([
            min.x,
            min.y,
            (max.x - min.x).max(1.),
            (max.y - min.y).max(1.),
        ])
    }

    /// Perform CPU `raycast` against the EXACT camera, dimensions, and world transforms frozen at the last GPU render.
    pub fn pick_at_logical_point(
        &self,
        pointer_x: f32,
        pointer_y: f32,
        revision_seq: u64,
        ui_occluders: &[[f32; 4]],
    ) -> Result<View3dGpuPickOutcome, View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        if revision_seq != self.frozen.revision_seq {
            return Ok(View3dGpuPickOutcome::FrameRevisionMismatch {
                expected: self.frozen.revision_seq,
                got: revision_seq,
            });
        }
        let [width, height] = self.frozen.logical_size();
        if pointer_x < 0.0 || pointer_y < 0.0 || pointer_x >= width || pointer_y >= height {
            return Ok(View3dGpuPickOutcome::OutOfBounds);
        }
        for [ox, oy, ow, oh] in ui_occluders {
            if pointer_x >= *ox
                && pointer_x <= *ox + *ow
                && pointer_y >= *oy
                && pointer_y <= *oy + *oh
            {
                return Ok(View3dGpuPickOutcome::BlockedByUiOverlay);
            }
        }

        let vp = self.frozen.viewport();
        let Some(ray) = ScreenRay::from_logical_pointer(
            &self.frozen.camera,
            vp,
            Vec2::new(pointer_x, pointer_y),
        )
        .map_err(|e| View3dGpuError::Raycast(e.to_string()))?
        else {
            return Ok(View3dGpuPickOutcome::OutOfBounds);
        };

        let pick_meshes: Vec<(&FrozenView3dInstance, PickMesh<'_>)> = self
            .frozen
            .geometry
            .instances
            .iter()
            .filter(|i| i.pickable)
            .map(|inst| {
                let pm = PickMesh::new(&inst.mesh)
                    .map_err(|e| View3dGpuError::Raycast(e.to_string()))?;
                Ok((inst, pm))
            })
            .collect::<Result<Vec<_>, View3dGpuError>>()?;

        let mut query = RaycastQuery::new(ray);
        for (inst, pm) in &pick_meshes {
            let transform = match self.frozen.preview_offsets.get(&inst.instance_name) {
                Some(&delta) => Mat4::from_translation(delta) * inst.transform,
                None => inst.transform,
            };
            query
                .test_mesh(&inst.instance_name, Some(0), pm, transform)
                .map_err(|e| View3dGpuError::Raycast(e.to_string()))?;
        }
        let Some(hit) = query.finish() else {
            return Ok(View3dGpuPickOutcome::SkyOrEmpty);
        };
        let inst = self
            .frozen
            .geometry
            .instances
            .iter()
            .find(|i| i.instance_name == hit.node_id);
        let source_key = inst.and_then(|i| i.source_key.clone());
        Ok(View3dGpuPickOutcome::Hit {
            instance_name: hit.node_id.to_string(),
            source_key,
            distance: hit.distance,
            world_point: [hit.point.x, hit.point.y, hit.point.z],
        })
    }

    pub fn instance_names(&self) -> Vec<String> {
        self.frozen
            .geometry
            .instances
            .iter()
            .map(|i| i.instance_name.clone())
            .collect()
    }

    pub fn close(mut self) {
        self.release_inner();
    }

    fn release_inner(&mut self) {
        if !self.closed {
            self.closed = true;
            if let Some(tr) = &self.tracker {
                tr.active_sessions.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }
}

fn format_diags(diags: &[SourceDiagnostic]) -> String {
    diags
        .iter()
        .map(|d| format!("[{}] {}: {}", d.code, d.rel_path, d.message))
        .collect::<Vec<_>>()
        .join("; ")
}

fn build_projected_scene(
    files: &BTreeMap<String, String>,
    asset_files: &BTreeMap<String, Vec<u8>>,
    source_index: Option<&SourceIndex>,
    aspect: f32,
) -> Result<ProjectedGpuScene, View3dGpuError> {
    let verified = LanguagePort::verify_project(files)
        .map_err(|d| View3dGpuError::Compile(format_diags(&d)))?;
    let VerifiedKind::View3d {
        node_name,
        compilation,
        mut observed,
        ..
    } = verified.kind
    else {
        return Err(View3dGpuError::NotView3d);
    };

    let glb_bindings = crate::gltf_asset::parse_glb_bindings(files, asset_files);
    // Older GLB insertions omit pickable. AV reports false for both omission
    // and an explicit false, so use the checked scene rows to distinguish them.
    if let Some(scene) = observed
        .procedural
        .as_mut()
        .filter(|_| !glb_bindings.is_empty())
    {
        let implicit: HashSet<_> = compilation
            .description
            .components
            .iter()
            .filter(|node| node.name == node_name && node.module == scene.module)
            .flat_map(|node| &node.scene)
            .filter(|row| {
                glb_bindings.contains_key(&row.name)
                    && !row.attrs.iter().any(|(key, _)| key == "pickable")
            })
            .map(|row| row.name.as_str())
            .collect();
        for prim in &mut scene.primitives {
            if implicit.contains(prim.name.as_str()) {
                prim.pickable = true;
            }
        }
    }
    project_observed_scene(
        &node_name,
        &observed,
        &glb_bindings,
        asset_files,
        source_index,
        aspect,
    )
}

fn project_observed_scene(
    node_name: &str,
    observed: &ObservedLightingEnvScene,
    glb_bindings: &BTreeMap<String, String>,
    asset_files: &BTreeMap<String, Vec<u8>>,
    source_index: Option<&SourceIndex>,
    aspect: f32,
) -> Result<ProjectedGpuScene, View3dGpuError> {
    let camera = match &observed.camera {
        Some(cam) => Camera3d {
            eye: Vec3::from_array(cam.eye),
            target: Vec3::from_array(cam.target),
            up: Vec3::Y,
            projection: Projection::Perspective {
                fov_y_deg: cam.fov,
                aspect: aspect.max(0.1),
                near: 0.1,
                far: 200.0,
            },
        },
        None => Camera3d {
            eye: Vec3::new(0.0, 4.0, 10.0),
            target: Vec3::ZERO,
            up: Vec3::Y,
            projection: Projection::Perspective {
                fov_y_deg: 48.0,
                aspect: aspect.max(0.1),
                near: 0.1,
                far: 200.0,
            },
        },
    };
    let vp = camera.view_proj();

    let mut models: BTreeMap<(String, String), UploadedMeshSlot> = BTreeMap::new();
    let mut loaded_glb_cache: BTreeMap<String, crate::gltf_asset::LoadedGlbModel> = BTreeMap::new();
    let mut batches: Vec<InstancedLitBatch> = Vec::new();
    let mut instances: Vec<FrozenView3dInstance> = Vec::new();
    let mut base_primitives: Vec<BasePrimitiveVisual> = Vec::new();

    if let Some(proc_scene) = &observed.procedural {
        for prim in &proc_scene.primitives {
            let rot = Quat::from_euler(
                EulerRot::XYZ,
                prim.rotation[0],
                prim.rotation[1],
                prim.rotation[2],
            );
            let matrix = Mat4::from_scale_rotation_translation(
                Vec3::from_array(prim.scale),
                rot,
                Vec3::from_array(prim.position),
            );
            let blending = BlendMode::parse(&prim.blending)
                .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
            let source_key =
                source_index.and_then(|idx| find_instance_source_key(idx, node_name, &prim.name));

            if let Some(glb_rel) = glb_bindings.get(&prim.name) {
                let bytes = asset_files.get(glb_rel).ok_or_else(|| {
                    View3dGpuError::Scene(format!(
                        "missing GLB asset `{glb_rel}` bound to `{}`",
                        prim.name
                    ))
                })?;
                if !loaded_glb_cache.contains_key(glb_rel) {
                    let loaded = crate::gltf_asset::load_gltf_or_glb_bytes(bytes)
                        .map_err(View3dGpuError::Scene)?;
                    loaded_glb_cache.insert(glb_rel.clone(), loaded);
                }
                let loaded = loaded_glb_cache.get(glb_rel).unwrap();
                let model = Arc::new(loaded.model.clone());
                for (mesh_index, mesh_data) in model.meshes.iter().enumerate() {
                    let maps = loaded
                        .materials
                        .get(mesh_index)
                        .cloned()
                        .unwrap_or_default();
                    let force_uv = !maps.is_empty();
                    let key_name = if force_uv {
                        format!("{}#uv", mesh_data.name)
                    } else {
                        mesh_data.name.clone()
                    };
                    let key = (model.source_sha256.clone(), key_name);
                    models.entry(key.clone()).or_insert(UploadedMeshSlot {
                        model: Arc::clone(&model),
                        mesh_index,
                        force_uv,
                    });

                    let base = mesh_data.material.base_color;
                    let color = [base[0], base[1], base[2], base[3] * prim.opacity];
                    let metallic = mesh_data.material.metallic;
                    let roughness = mesh_data.material.roughness.clamp(0.05, 1.0);
                    let emissive = mesh_data
                        .visual
                        .as_ref()
                        .map(|v| v.emissive_factor)
                        .unwrap_or(prim.emissive);
                    let normal_scale = mesh_data
                        .visual
                        .as_ref()
                        .map(|v| v.normal_scale)
                        .unwrap_or(prim.normal_scale);

                    let item =
                        InstancedLitItem::admit(matrix, color, metallic, roughness, emissive)
                            .and_then(|it| it.with_normal_scale(normal_scale))
                            .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
                    batches.push(
                        InstancedLitBatch::admit(key.clone(), vec![item])
                            .map_err(|e| View3dGpuError::Scene(e.to_string()))?
                            .with_material(prim.transparent, blending, maps.clone())
                            .with_view_space(prim.view_space),
                    );
                    base_primitives.push(BasePrimitiveVisual {
                        instance_name: prim.name.clone(),
                        key,
                        matrix,
                        color,
                        metallic,
                        roughness,
                        emissive,
                        normal_scale,
                        transparent: prim.transparent,
                        blending,
                        view_space: prim.view_space,
                        material_maps: maps,
                    });
                    instances.push(FrozenView3dInstance {
                        instance_name: prim.name.clone(),
                        mesh: mesh_data.clone(),
                        transform: matrix,
                        world_center: Vec3::from_array(prim.position),
                        pickable: prim.pickable && !prim.view_space,
                        source_key: source_key.clone(),
                    });
                }
                continue;
            }

            let spec = spec_from_observed(&prim.spec).map_err(View3dGpuError::Scene)?;
            let model = Arc::new(
                generate_primitive(&spec).map_err(|e| View3dGpuError::Scene(e.to_string()))?,
            );
            let mesh_name = model.meshes[0].name.clone();
            let mesh_data = model.meshes[0].clone();
            let key = (model.source_sha256.clone(), mesh_name);
            models.entry(key.clone()).or_insert(UploadedMeshSlot {
                model: Arc::clone(&model),
                mesh_index: 0,
                force_uv: false,
            });

            let color = [prim.color[0], prim.color[1], prim.color[2], prim.opacity];
            let item = InstancedLitItem::admit(
                matrix,
                color,
                prim.metallic,
                prim.roughness,
                prim.emissive,
            )
            .and_then(|it| it.with_normal_scale(prim.normal_scale))
            .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
            batches.push(
                InstancedLitBatch::admit(key.clone(), vec![item])
                    .map_err(|e| View3dGpuError::Scene(e.to_string()))?
                    .with_material(prim.transparent, blending, MaterialMaps::default())
                    .with_view_space(prim.view_space),
            );
            base_primitives.push(BasePrimitiveVisual {
                instance_name: prim.name.clone(),
                key,
                matrix,
                color,
                metallic: prim.metallic,
                roughness: prim.roughness,
                emissive: prim.emissive,
                normal_scale: prim.normal_scale,
                transparent: prim.transparent,
                blending,
                view_space: prim.view_space,
                material_maps: MaterialMaps::default(),
            });

            instances.push(FrozenView3dInstance {
                instance_name: prim.name.clone(),
                mesh: mesh_data,
                transform: matrix,
                world_center: Vec3::from_array(prim.position),
                pickable: prim.pickable && !prim.view_space,
                source_key,
            });
        }
    }

    let hemisphere = observed
        .hemisphere
        .as_ref()
        .map(|h| HemisphereLightDef::admit(h.sky_color, h.ground_color, h.energy))
        .transpose()
        .map_err(|e| View3dGpuError::Scene(e.to_string()))?;

    let directionals = observed
        .directionals
        .iter()
        .map(|d| DirLightDef::admit(d.direction, d.color, d.energy))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| View3dGpuError::Scene(e.to_string()))?;

    let points = observed
        .points
        .iter()
        .map(|p| PointLightDef::admit(p.position, p.color, p.energy, p.distance, p.decay))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| View3dGpuError::Scene(e.to_string()))?;

    let spots = observed
        .spots
        .iter()
        .map(|s| {
            SpotLightDef::admit(
                s.position, s.target, s.color, s.energy, s.distance, s.decay, s.angle, s.penumbra,
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| View3dGpuError::Scene(e.to_string()))?;

    let sky = observed
        .sky
        .as_ref()
        .map(|s| {
            SkyDef::admit(
                s.sun_direction,
                s.turbidity,
                s.rayleigh,
                s.mie_coefficient,
                s.mie_directional_g,
                s.exposure,
            )
        })
        .transpose()
        .map_err(|e| View3dGpuError::Scene(e.to_string()))?;

    let env = observed
        .env
        .as_ref()
        .map(|e| {
            EnvLightDef::admit(
                &e.kind,
                e.intensity,
                e.sky_color,
                e.horizon_color,
                e.ground_color,
            )
        })
        .transpose()
        .map_err(|e| View3dGpuError::Scene(e.to_string()))?;

    let fog = observed
        .fog
        .as_ref()
        .map(|f| {
            FogDef::admit(
                &f.mode,
                f.color,
                f.near,
                f.far,
                f.density,
                f.height_min,
                f.height_max,
            )
        })
        .transpose()
        .map_err(|e| View3dGpuError::Scene(e.to_string()))?;

    let postfx = observed
        .postfx
        .as_ref()
        .map(|p| {
            PostFxDef::admit(
                &p.tonemapping,
                p.exposure,
                p.bloom_enabled,
                p.bloom_threshold,
                p.bloom_strength,
                p.bloom_radius,
            )
        })
        .transpose()
        .map_err(|e| View3dGpuError::Scene(e.to_string()))?;

    let frame = LightingEnvFrame::admit(
        camera.eye,
        Some(vp),
        hemisphere,
        directionals,
        points,
        spots,
        sky,
        env,
        fog,
        batches,
    )
    .map_err(|e| View3dGpuError::Scene(e.to_string()))?
    .with_postfx(postfx);

    let static_colliders = extract_colliders_from_scene(observed);

    Ok(ProjectedGpuScene {
        models,
        frame,
        camera,
        instances,
        base_primitives,
        static_colliders,
    })
}

fn upload_dynamic_primitive_meshes(
    gpu: &GpuDevice,
    store: &mut MeshStore,
) -> Result<BTreeMap<DynamicPrimitiveKind, (String, String)>, View3dGpuError> {
    let specs = [
        (
            DynamicPrimitiveKind::Box,
            PrimitiveKind::Box {
                width: 1.0,
                height: 1.0,
                depth: 1.0,
            },
        ),
        (
            DynamicPrimitiveKind::Sphere,
            PrimitiveKind::Sphere {
                radius: 0.5,
                width_segments: 20,
                height_segments: 14,
            },
        ),
        (
            DynamicPrimitiveKind::Cylinder,
            PrimitiveKind::Cylinder {
                radius_top: 0.5,
                radius_bottom: 0.5,
                height: 1.0,
                radial_segments: 20,
            },
        ),
        (
            DynamicPrimitiveKind::Capsule,
            PrimitiveKind::Capsule {
                radius: 0.25,
                length: 0.5,
                cap_segments: 6,
                radial_segments: 16,
            },
        ),
        (
            DynamicPrimitiveKind::Torus,
            PrimitiveKind::Torus {
                radius: 0.4,
                tube: 0.1,
                radial_segments: 14,
                tubular_segments: 22,
            },
        ),
    ];
    let mut keys = BTreeMap::new();
    for (dyn_kind, prim_kind) in specs {
        let mut spec = PrimitiveSpec::new(prim_kind);
        spec.color = [1.0, 1.0, 1.0];
        let model = generate_primitive(&spec).map_err(|e| View3dGpuError::Scene(e.to_string()))?;
        let key = (model.source_sha256.clone(), model.meshes[0].name.clone());
        store.get_or_upload_scene(gpu, &model, 0)?;
        keys.insert(dyn_kind, key);
    }
    Ok(keys)
}

fn upload_gizmo_axis_mesh(
    gpu: &GpuDevice,
    store: &mut MeshStore,
) -> Result<(String, String), View3dGpuError> {
    let spec = PrimitiveSpec {
        kind: PrimitiveKind::Cylinder {
            radius_top: 0.065,
            radius_bottom: 0.065,
            height: 1.0,
            radial_segments: 12,
        },
        color: [1.0, 1.0, 1.0],
        image: None,
        double_sided: false,
    };
    let model = generate_primitive(&spec).map_err(|e| View3dGpuError::Scene(e.to_string()))?;
    let key = (model.source_sha256.clone(), model.meshes[0].name.clone());
    store.get_or_upload_scene(gpu, &model, 0)?;
    Ok(key)
}

fn ray_line_closest_param(
    ray_origin: Vec3,
    ray_dir: Vec3,
    line_origin: Vec3,
    line_dir: Vec3,
) -> f32 {
    let r = ray_origin - line_origin;
    let a = ray_dir.dot(ray_dir);
    let b = ray_dir.dot(line_dir);
    let c = line_dir.dot(line_dir);
    let d = ray_dir.dot(r);
    let e = line_dir.dot(r);
    let denom = a * c - b * b;
    if denom.abs() < 1e-6 {
        0.0
    } else {
        (a * e - b * d) / denom
    }
}

fn ray_segment_closest(
    ray_origin: Vec3,
    ray_dir: Vec3,
    seg_origin: Vec3,
    seg_dir: Vec3,
    s_min: f32,
    s_max: f32,
) -> (f32, f32) {
    let s = ray_line_closest_param(ray_origin, ray_dir, seg_origin, seg_dir).clamp(s_min, s_max);
    let p_seg = seg_origin + seg_dir * s;
    let t = (p_seg - ray_origin).dot(ray_dir).max(0.0);
    let p_ray = ray_origin + ray_dir * t;
    (p_ray.distance(p_seg), s)
}

fn orbit_from_camera(cam: &Camera3d) -> (f32, f32, f32) {
    let offset = cam.eye - cam.target;
    let dist = offset.length().max(0.8);
    let pitch = (offset.y / dist).clamp(-1.0, 1.0).asin().clamp(-1.45, 1.45);
    let yaw = offset.x.atan2(offset.z);
    (yaw, pitch, dist)
}

fn find_instance_source_key(
    index: &SourceIndex,
    node_name: &str,
    inst_name: &str,
) -> Option<SourceKey> {
    index
        .entries
        .iter()
        .find(|e| match &e.kind {
            SourceEntryKind::SceneInstance { name, .. } => name == inst_name,
            _ => e.key.decl == node_name && e.key.instance_path.iter().any(|p| p == inst_name),
        })
        .map(|e| e.key.clone())
}

fn opt_seg(v: Option<i32>, default: u32) -> Result<u32, String> {
    match v {
        Some(n) => u32::try_from(n).map_err(|_| "segment count must be non-negative".into()),
        None => Ok(default),
    }
}

fn spec_from_observed(obs: &ObservedPrimitiveSpec) -> Result<PrimitiveSpec, String> {
    let kind = match obs.kind.as_str() {
        "box" => PrimitiveKind::Box {
            width: obs.width.unwrap_or(1.0),
            height: obs.height.unwrap_or(1.0),
            depth: obs.depth.unwrap_or(1.0),
        },
        "sphere" => PrimitiveKind::Sphere {
            radius: obs.radius.unwrap_or(0.5),
            width_segments: opt_seg(obs.width_segments.or(obs.segments), 24)?,
            height_segments: opt_seg(obs.height_segments.or(obs.segments), 16)?,
        },
        "cylinder" => {
            let default_r = obs.radius.unwrap_or(0.5);
            PrimitiveKind::Cylinder {
                radius_top: obs.radius_top.unwrap_or(default_r),
                radius_bottom: obs.radius_bottom.unwrap_or(default_r),
                height: obs.height.unwrap_or(1.0),
                radial_segments: opt_seg(obs.radial_segments.or(obs.segments), 24)?,
            }
        }
        "cone" => PrimitiveKind::Cone {
            radius: obs.radius.unwrap_or(0.5),
            height: obs.height.unwrap_or(1.0),
            radial_segments: opt_seg(obs.radial_segments.or(obs.segments), 24)?,
        },
        "capsule" => PrimitiveKind::Capsule {
            radius: obs.radius.unwrap_or(0.25),
            length: obs.height.unwrap_or(0.5),
            cap_segments: opt_seg(obs.cap_segments, 8)?,
            radial_segments: opt_seg(obs.radial_segments.or(obs.segments), 24)?,
        },
        "plane" => PrimitiveKind::Plane {
            width: obs.width.unwrap_or(1.0),
            height: obs.depth.or(obs.height).unwrap_or(1.0),
            width_segments: opt_seg(obs.width_segments.or(obs.segments), 1)?,
            height_segments: opt_seg(obs.height_segments.or(obs.segments), 1)?,
        },
        "torus" => PrimitiveKind::Torus {
            radius: obs.radius.unwrap_or(0.5),
            tube: obs.tube.unwrap_or(0.2),
            radial_segments: opt_seg(obs.radial_segments.or(obs.segments), 16)?,
            tubular_segments: opt_seg(obs.tubular_segments.or(obs.segments), 24)?,
        },
        other => return Err(format!("unknown primitive kind `{other}`")),
    };
    let mut spec = PrimitiveSpec::new(kind);
    spec.double_sided = obs.double_sided;
    Ok(spec)
}
