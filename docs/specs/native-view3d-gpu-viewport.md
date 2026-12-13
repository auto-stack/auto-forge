# Native `view-3d` GPU Viewport (`SD-VIEW3D-01`)

Status: implemented & verified in [PLAN-011](../plans/archive/011-native-view3d-and-gpu-3d-viewport.md).

## 1. Native `view-3d` Profile Compilation (`LanguagePort` & `SourceIndex`)

- `SourceIndex::build` (`crates/forge-project/src/source_map.rs`) and `LanguagePort::verify_view3d` (`crates/forge-runtime/src/language.rs`) recognize `view-3d` projects, skip package metadata `pac.at`, and invoke `compile_age_package` with:
  - `age3d.resource`, `age3d.scene-asset.v1`, `age3d.opaque-pbr.v1`, `age3d.procedural-instancing.v1`, `age3d.lighting-env.v1`, `age3d.interaction-camera.v1`, `age3d.materials-postfx.v1`
- `observe_lighting_env` projects checked `camera3d`, `hemisphereLight`, `directionalLight`, `pointLight`, `spotLight`, `sky3d`, `envLight`, `fog3d`, `postfx3d`, and `primitive3d` items into `VerifiedKind::View3d`.

## 2. Pure-AV Real GPU Viewport (`crates/forge-runtime/src/view3d_gpu.rs`)

- Upstream `PreparedLightingEnv` only exposes AC/A2R loaders; `View3dGpuSession` drives the pure-AV GPU path directly on shared `Arc<GpuDevice>` using `MeshStore`, `LightingEnvFrame::admit`, `MeshPipeline::new_scene`, and `render_lighting_env` into `OffscreenTarget::new_sampled`.
- **Same-frame `raycast` sync**: each GPU draw freezes `FrozenView3dFrame` (`camera`, `width`, `height`, `revision_seq`, world transforms, `SourceKey`s) and executes `agp::render3d::raycast` against that exact snapshot, enforcing UI occlusion rects and rejecting sky/empty misses without side effects.
- Invalid `reload_project` diagnostics fail closed while preserving the previous valid GPU scene; `close()` / `Drop` decrements `View3dGpuOwnerTracker` deterministically to zero.

## 3. Studio Integration (`crates/forge-studio/src/compositor.rs`)

When `profile == ProjectProfileKind::View3d`, `StudioCompositor` mounts `View3dGpuSession::open_project_with_gpu` onto the shared `Arc<GpuDevice>`, reloads when `project.revision.seq` advances, and composites the real 3D GPU texture under the Studio overlay via `PortalQuadPipeline`.
