# glTF / GLB 3D Asset Import & PBR Rendering

> Spec ID: `SD-GLTF3D-01` (established by `PLAN-025`)

## 1. Strict `.glb` / `.gltf` Validation & Import (`AssetKind::Glb`)
- `AssetKind::Glb` is admitted by `forge-app::assets::AssetWorkbench::validate_asset_bytes` using `forge-runtime::gltf_asset::validate_glb_or_gltf_bytes` (`gltf 1.4`) prior to any `Changeset` disk mutation.
- Corrupt, empty, non-triangle, or geometry-free payloads fail closed with a clear error message and zero writes under `assets/`.
- Imported assets require an authorized `assets/<rel_path>` destination and non-empty license/provenance string, participating in atomic transactional `Undo`.

## 2. PBR Decoding & `view-3d` Declarative Binding (`forge-runtime::gltf_asset`)
- `load_gltf_or_glb_bytes` decodes binary `.glb` and self-contained embedded/data-URI `.gltf` models into `agp::assets::{ModelData, MeshData, MeshVisual, ImageData}` and `agp::render3d::lighting_env::MaterialMaps`, baking hierarchical node transforms, computing vertex normals when omitted, mapping `R8`/`R8G8`/`R8G8B8`/`R8G8B8A8`/`R16`/`R32F` images to `RGBA8`, and wiring `albedo` (`sRGB`), `normal`, `roughness`/`metallic`, and `emissive` textures.
- `parse_glb_bindings` binds a declared `primitive3d <instance>` either via explicit `// @glb <instance> <assets/...>` directive or convention fallback matching `assets/<instance>.glb` / `.gltf`.

## 3. Studio GPU Viewport & `Workbench -> Assets` `Insert 3D`
- `View3dGpuSession::{open_project_with_assets, open_project_with_gpu_and_assets, reload_project_with_assets}` upload bound GLB sub-meshes (`MeshStore::get_or_upload_scene_with_uv` when PBR maps are attached) and render them with `MaterialMaps`.
- Bound `primitive3d` instances retain full Studio selection, Inspector properties, raycast picking (`pickable: !prim.view_space`), highlight, and 3D Gizmo translation across all sub-meshes.
- `Workbench -> Assets` provides the `GLB` kind pill (`asset-kind-glb`), `*.glb;*.gltf` native dialog filtering, and one-click `"Insert 3D"` (`asset-insert-3d-{idx}`) in `view-3d` projects that transactionally appends `// @glb` + `primitive3d` into `src/main.at` without emitting AC-incompatible attributes (`pickable: true`).

## 4. Cold Standalone Player (`forge-player.exe`) Parity & Isolation
- `forge-player` includes a self-contained `glb_loader` built directly on `gltf 1.4` and `agp`, maintaining ZERO dependencies on `forge-project`, `forge-runtime`, `forge-agent`, `forge-app`, `forge-outputs`, `forge-studio`, `ureq`, or `auto-lang-cli`.
- `Scene3dBackend::apply_glb_overrides` preserves native AC/A2R compiled transforms while swapping bound `primitive3d` batches cleanly after `mount`, `send`, `advance`, and `resize`.
