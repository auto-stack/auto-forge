//! PLAN-011: Native AGE `view-3d` GPU viewport session with strict same-frame
//! raycast synchronization (`agp::render3d::lighting_env` + `MeshPipeline` + `raycast`).

use crate::language::{LanguagePort, SourceDiagnostic, VerifiedKind};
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

#[derive(Clone)]
pub struct FrozenView3dInstance {
    pub instance_name: String,
    pub mesh: MeshData,
    pub transform: Mat4,
    pub world_center: Vec3,
    pub pickable: bool,
    pub source_key: Option<SourceKey>,
}

#[derive(Clone)]
struct FrozenView3dFrame {
    camera: Camera3d,
    width: u32,
    height: u32,
    revision_seq: u64,
    instances: Vec<FrozenView3dInstance>,
}

struct ProjectedGpuScene {
    models: BTreeMap<(String, String), Arc<ModelData>>,
    frame: LightingEnvFrame,
    camera: Camera3d,
    instances: Vec<FrozenView3dInstance>,
}

/// Real GPU-backed `view-3d` scene host synchronized frame-for-frame with `raycast`.
pub struct View3dGpuSession {
    gpu: Arc<GpuDevice>,
    target: OffscreenTarget,
    pipeline: MeshPipeline,
    store: MeshStore,
    frame: LightingEnvFrame,
    camera: Camera3d,
    revision_seq: u64,
    instances: Vec<FrozenView3dInstance>,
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
        let gpu = Arc::new(GpuDevice::new()?);
        Self::open_project_with_gpu(
            gpu,
            files,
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
        let w = width.max(64);
        let h = height.max(64);
        let projected = build_projected_scene(files, source_index, w as f32 / h as f32)?;

        let mut store = MeshStore::default();
        for model in projected.models.values() {
            store.get_or_upload_scene(&gpu, model, 0)?;
        }

        let mut pipeline = MeshPipeline::new_scene(&gpu, OffscreenTarget::FORMAT)?;
        pipeline
            .set_lighting_env_frame(&gpu, Some(projected.frame.clone()))
            .map_err(|e| View3dGpuError::Renderer(RendererError::ReportIo(e.to_string())))?;

        let target = OffscreenTarget::new_sampled(&gpu, w, h)?;
        let frozen = FrozenView3dFrame {
            camera: projected.camera.clone(),
            width: w,
            height: h,
            revision_seq,
            instances: projected.instances.clone(),
        };

        if let Some(tr) = tracker {
            tr.active_sessions.fetch_add(1, Ordering::SeqCst);
        }

        Ok(Self {
            gpu,
            target,
            pipeline,
            store,
            frame: projected.frame,
            camera: projected.camera,
            revision_seq,
            instances: projected.instances,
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
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        let aspect = self.target.width as f32 / self.target.height.max(1) as f32;
        let projected = build_projected_scene(files, source_index, aspect)?;

        let mut next_store = MeshStore::default();
        for model in projected.models.values() {
            next_store.get_or_upload_scene(&self.gpu, model, 0)?;
        }
        self.pipeline
            .set_lighting_env_frame(&self.gpu, Some(projected.frame.clone()))
            .map_err(|e| View3dGpuError::Renderer(RendererError::ReportIo(e.to_string())))?;

        self.store = next_store;
        self.frame = projected.frame;
        self.camera = projected.camera;
        self.instances = projected.instances;
        self.revision_seq = revision_seq;
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        let w = width.max(64);
        let h = height.max(64);
        self.target.resize(&self.gpu, w, h)?;
        if let Projection::Perspective {
            fov_y_deg,
            near,
            far,
            ..
        } = self.camera.projection
        {
            self.camera.projection = Projection::Perspective {
                fov_y_deg,
                aspect: w as f32 / h as f32,
                near,
                far,
            };
        }
        let vp = self.camera.view_proj();
        self.frame.eye_pos = self.camera.eye;
        self.frame.camera_vp = Some(vp);
        self.pipeline
            .set_lighting_env_frame(&self.gpu, Some(self.frame.clone()))
            .map_err(|e| View3dGpuError::Renderer(RendererError::ReportIo(e.to_string())))?;
        Ok(())
    }

    pub fn set_camera(&mut self, eye: [f32; 3], target: [f32; 3]) -> Result<(), View3dGpuError> {
        if self.closed {
            return Err(View3dGpuError::Closed);
        }
        self.camera.eye = Vec3::from_array(eye);
        self.camera.target = Vec3::from_array(target);
        let vp = self.camera.view_proj();
        self.frame.eye_pos = self.camera.eye;
        self.frame.camera_vp = Some(vp);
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
            revision_seq: self.revision_seq,
            instances: self.instances.clone(),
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
            instance_count: self.frozen.instances.len(),
        })
    }

    /// Project a named instance's world center into screen coordinates of the most recent GPU frame.
    pub fn screen_point_for_instance(&self, name: &str) -> Option<[f32; 2]> {
        let inst = self
            .frozen
            .instances
            .iter()
            .find(|i| i.instance_name == name)?;
        let clip = self.frozen.camera.view_proj() * inst.world_center.extend(1.0);
        if clip.w.abs() < 1e-6 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        if ndc.z < -1.0 || ndc.z > 1.0 {
            return None;
        }
        let x = (ndc.x * 0.5 + 0.5) * self.frozen.width as f32;
        let y = (0.5 - ndc.y * 0.5) * self.frozen.height as f32;
        Some([x, y])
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
        if pointer_x < 0.0
            || pointer_y < 0.0
            || pointer_x > self.frozen.width as f32
            || pointer_y > self.frozen.height as f32
        {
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

        let vp =
            Viewport3d::surface_size([self.frozen.width as f32, self.frozen.height as f32], 1.0);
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
            query
                .test_mesh(&inst.instance_name, Some(0), pm, inst.transform)
                .map_err(|e| View3dGpuError::Raycast(e.to_string()))?;
        }
        let Some(hit) = query.finish() else {
            return Ok(View3dGpuPickOutcome::SkyOrEmpty);
        };
        let inst = self
            .frozen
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
    source_index: Option<&SourceIndex>,
    aspect: f32,
) -> Result<ProjectedGpuScene, View3dGpuError> {
    let verified = LanguagePort::verify_project(files)
        .map_err(|d| View3dGpuError::Compile(format_diags(&d)))?;
    let VerifiedKind::View3d {
        node_name,
        observed,
        ..
    } = verified.kind
    else {
        return Err(View3dGpuError::NotView3d);
    };

    project_observed_scene(&node_name, &observed, source_index, aspect)
}

fn project_observed_scene(
    node_name: &str,
    observed: &ObservedLightingEnvScene,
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

    let mut models: BTreeMap<(String, String), Arc<ModelData>> = BTreeMap::new();
    let mut batches: Vec<InstancedLitBatch> = Vec::new();
    let mut instances: Vec<FrozenView3dInstance> = Vec::new();

    if let Some(proc_scene) = &observed.procedural {
        for prim in &proc_scene.primitives {
            let spec = spec_from_observed(&prim.spec).map_err(View3dGpuError::Scene)?;
            let model = Arc::new(
                generate_primitive(&spec).map_err(|e| View3dGpuError::Scene(e.to_string()))?,
            );
            let mesh_name = model.meshes[0].name.clone();
            let mesh_data = model.meshes[0].clone();
            let key = (model.source_sha256.clone(), mesh_name);
            models
                .entry(key.clone())
                .or_insert_with(|| Arc::clone(&model));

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
            let item = InstancedLitItem::admit(
                matrix,
                [prim.color[0], prim.color[1], prim.color[2], prim.opacity],
                prim.metallic,
                prim.roughness,
                prim.emissive,
            )
            .and_then(|it| it.with_normal_scale(prim.normal_scale))
            .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
            let blending = BlendMode::parse(&prim.blending)
                .map_err(|e| View3dGpuError::Scene(e.to_string()))?;
            batches.push(
                InstancedLitBatch::admit(key, vec![item])
                    .map_err(|e| View3dGpuError::Scene(e.to_string()))?
                    .with_material(prim.transparent, blending, MaterialMaps::default())
                    .with_view_space(prim.view_space),
            );

            let source_key =
                source_index.and_then(|idx| find_instance_source_key(idx, node_name, &prim.name));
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

    Ok(ProjectedGpuScene {
        models,
        frame,
        camera,
        instances,
    })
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
