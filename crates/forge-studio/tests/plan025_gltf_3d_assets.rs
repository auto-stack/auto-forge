use forge_app::assets::AssetKind;
use forge_app::InteractionMode;
use forge_runtime::view3d_gpu::GizmoAxis3d;
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::workbench::WorkbenchTab;
use forge_studio::{StudioCompositor, StudioRuntime};
use serde_json::json;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn run_on_big_stack(name: &str, f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .expect("spawn test thread");
    handle.join().unwrap();
}

/// Build a self-contained binary `.glb` containing a unit cube (`POSITION`, `NORMAL`,
/// `TEXCOORD_0`, `u16` indices) and an embedded 4x4 multicolored PNG baseColor texture.
fn build_textured_cube_glb() -> Vec<u8> {
    let positions: [[f32; 3]; 24] = [
        // +Z front
        [-0.8, -0.8, 0.8],
        [0.8, -0.8, 0.8],
        [0.8, 0.8, 0.8],
        [-0.8, 0.8, 0.8],
        // -Z back
        [0.8, -0.8, -0.8],
        [-0.8, -0.8, -0.8],
        [-0.8, 0.8, -0.8],
        [0.8, 0.8, -0.8],
        // +X right
        [0.8, -0.8, 0.8],
        [0.8, -0.8, -0.8],
        [0.8, 0.8, -0.8],
        [0.8, 0.8, 0.8],
        // -X left
        [-0.8, -0.8, -0.8],
        [-0.8, -0.8, 0.8],
        [-0.8, 0.8, 0.8],
        [-0.8, 0.8, -0.8],
        // +Y top
        [-0.8, 0.8, 0.8],
        [0.8, 0.8, 0.8],
        [0.8, 0.8, -0.8],
        [-0.8, 0.8, -0.8],
        // -Y bottom
        [-0.8, -0.8, -0.8],
        [0.8, -0.8, -0.8],
        [0.8, -0.8, 0.8],
        [-0.8, -0.8, 0.8],
    ];
    let normals: [[f32; 3]; 24] = [
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, -1.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
    ];
    let uvs: [[f32; 2]; 24] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
        .into_iter()
        .cycle()
        .take(24)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let mut indices = Vec::with_capacity(36);
    for face in 0u16..6 {
        let base = face * 4;
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    // 4x4 high-contrast checkerboard RGBA PNG
    let mut rgba = Vec::with_capacity(4 * 4 * 4);
    for y in 0..4 {
        for x in 0..4 {
            if (x < 2) ^ (y < 2) {
                rgba.extend_from_slice(&[240, 48, 36, 255]);
            } else {
                rgba.extend_from_slice(&[36, 220, 240, 255]);
            }
        }
    }
    let png_bytes = agp::assets::encode_png_rgba(4, 4, &rgba).expect("encode 4x4 png");

    let mut bin = Vec::new();
    let pos_off = bin.len();
    for p in &positions {
        for f in p {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    let pos_len = bin.len() - pos_off;

    let nrm_off = bin.len();
    for n in &normals {
        for f in n {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    let nrm_len = bin.len() - nrm_off;

    let uv_off = bin.len();
    for t in &uvs {
        for f in t {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    let uv_len = bin.len() - uv_off;

    let idx_off = bin.len();
    for i in &indices {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let idx_len = bin.len() - idx_off;
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }

    let img_off = bin.len();
    bin.extend_from_slice(&png_bytes);
    let img_len = png_bytes.len();
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }

    let gltf_json = json!({
        "asset": { "version": "2.0", "generator": "autoforge-plan025-test" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0, "name": "CrateNode" }],
        "meshes": [{
            "name": "CrateMesh",
            "primitives": [{
                "attributes": {
                    "POSITION": 0,
                    "NORMAL": 1,
                    "TEXCOORD_0": 2
                },
                "indices": 3,
                "material": 0
            }]
        }],
        "materials": [{
            "name": "CrateMat",
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                "baseColorTexture": { "index": 0 },
                "metallicFactor": 0.15,
                "roughnessFactor": 0.45
            }
        }],
        "textures": [{ "sampler": 0, "source": 0 }],
        "samplers": [{ "magFilter": 9728, "minFilter": 9728 }],
        "images": [{ "bufferView": 4, "mimeType": "image/png" }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": pos_off, "byteLength": pos_len, "target": 34962 },
            { "buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_len, "target": 34962 },
            { "buffer": 0, "byteOffset": uv_off, "byteLength": uv_len, "target": 34962 },
            { "buffer": 0, "byteOffset": idx_off, "byteLength": idx_len, "target": 34963 },
            { "buffer": 0, "byteOffset": img_off, "byteLength": img_len }
        ],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": 24, "type": "VEC3", "min": [-0.8, -0.8, -0.8], "max": [0.8, 0.8, 0.8] },
            { "bufferView": 1, "componentType": 5126, "count": 24, "type": "VEC3" },
            { "bufferView": 2, "componentType": 5126, "count": 24, "type": "VEC2" },
            { "bufferView": 3, "componentType": 5123, "count": 36, "type": "SCALAR" }
        ]
    });
    let mut json_bytes = serde_json::to_vec(&gltf_json).unwrap();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(&0x4654_6C67u32.to_le_bytes()); // glTF
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // JSON
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // BIN
    glb.extend_from_slice(&bin);
    glb
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn minimal_view3d_source() -> &'static str {
    r#"// Scene3d View3D project
node GlbGallery {
    view-3d {
        camera3d cam {
            eye: (0.0, 2.2, 5.5)
            target: (0.0, 0.8, 0.0)
            fov: 48.0
        }
        hemisphereLight hemi {
            sky_color: (0.55, 0.65, 0.90)
            ground_color: (0.25, 0.22, 0.20)
            energy: 0.9
        }
        directionalLight sun {
            direction: (0.4, 0.8, 0.6)
            color: (1.0, 0.95, 0.85)
            energy: 2.0
        }
        primitive3d floor {
            kind: "box"
            width: 10.0
            height: 0.2
            depth: 10.0
            position: (0.0, -0.1, 0.0)
            scale: (1.0, 1.0, 1.0)
            color: (0.22, 0.26, 0.30)
            pickable: false
        }
    }
}
"#
}

#[test]
fn v_gltf_import_validates_rejects_corrupt_and_hot_reloads() {
    run_on_big_stack(
        "v_gltf_import_validates_rejects_corrupt_and_hot_reloads",
        || {
            let tmp = TempDir::new().unwrap();
            let proj_dir = tmp.path().join("glb_gallery");
            fs::create_dir_all(proj_dir.join("src")).unwrap();
            fs::write(proj_dir.join("src/main.at"), minimal_view3d_source()).unwrap();

            let bad_glb = tmp.path().join("corrupt.glb");
            fs::write(&bad_glb, b"not a valid glb binary").unwrap();
            let good_glb = tmp.path().join("pbr_crate.glb");
            fs::write(&good_glb, build_textured_cube_glb()).unwrap();

            let mut rt = StudioRuntime::open(&proj_dir, 960, 600).unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleWorkbench)
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(WorkbenchTab::Assets))
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::AssetKindChanged(AssetKind::Glb))
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::AssetRelPathChanged(
                "assets/pbr_crate.glb".into(),
            ))
            .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::AssetLicenseChanged("CC-BY-4.0".into()))
                .unwrap();

            // 1) Corrupt GLB must fail closed cleanly with ZERO disk writes.
            rt.handle_overlay_msg(StudioOverlayMsg::AssetSourceChanged(
                bad_glb.to_string_lossy().into_owned(),
            ))
            .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::ImportAsset)
                .unwrap();
            assert!(rt.workbench.asset_error.is_some());
            assert!(!proj_dir.join("assets/pbr_crate.glb").exists());

            // 2) Valid textured GLB imports cleanly into `assets/pbr_crate.glb`.
            rt.handle_overlay_msg(StudioOverlayMsg::AssetSourceChanged(
                good_glb.to_string_lossy().into_owned(),
            ))
            .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::ImportAsset)
                .unwrap();
            assert!(rt.workbench.asset_error.is_none());
            assert!(proj_dir.join("assets/pbr_crate.glb").is_file());
            assert_eq!(rt.workbench.assets.len(), 1);

            // 3) One-click `Insert 3D` adds `// @glb pbr_crate assets/pbr_crate.glb` + `primitive3d pbr_crate`.
            rt.handle_overlay_msg(StudioOverlayMsg::InsertGlbAsset(0))
                .unwrap();
            let main_src = fs::read_to_string(proj_dir.join("src/main.at")).unwrap();
            assert!(main_src.contains("// @glb pbr_crate assets/pbr_crate.glb"));
            assert!(main_src.contains("primitive3d pbr_crate"));

            // Render via real GPU compositor (`View3dGpuSession` picks up the bound GLB).
            let mut comp = StudioCompositor::new(960, 600, 1.0).unwrap();
            comp.sync_view3d(&rt).unwrap();
            let cap = comp.view3d.as_mut().unwrap().render_frame_png().unwrap();
            assert!(
                cap.distinct_rgb_samples > 20,
                "expected rich GLB PBR scene pixels, got {}",
                cap.distinct_rgb_samples
            );

            // 4) Undo cleanly removes the inserted 3D primitive.
            rt.handle_overlay_msg(StudioOverlayMsg::Undo).unwrap();
            let undone_src = fs::read_to_string(proj_dir.join("src/main.at")).unwrap();
            assert!(!undone_src.contains("primitive3d pbr_crate"));
            comp.clear_view3d();
            rt.session.close();
        },
    );
}

#[test]
fn v_gltf_pbr_textured_render_pick_and_gizmo_edit() {
    run_on_big_stack("v_gltf_pbr_textured_render_pick_and_gizmo_edit", || {
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("glb_pbr_edit");
        fs::create_dir_all(proj_dir.join("src")).unwrap();
        fs::create_dir_all(proj_dir.join("assets")).unwrap();
        fs::write(
            proj_dir.join("assets/crate_obj.glb"),
            build_textured_cube_glb(),
        )
        .unwrap();
        let src = r#"node GlbScene {
    view-3d {
        camera3d cam {
            eye: (0.0, 2.0, 5.2)
            target: (0.0, 1.0, 0.0)
            fov: 48.0
        }
        hemisphereLight hemi {
            sky_color: (0.55, 0.65, 0.90)
            ground_color: (0.25, 0.22, 0.20)
            energy: 0.95
        }
        directionalLight sun {
            direction: (0.35, 0.85, 0.65)
            color: (1.0, 0.98, 0.92)
            energy: 2.2
        }
        // @glb crate_obj assets/crate_obj.glb
        primitive3d crate_obj {
            kind: "box"
            width: 1.0
            height: 1.0
            depth: 1.0
            position: (0.0, 1.0, 0.0)
            scale: (1.0, 1.0, 1.0)
            color: (1.0, 1.0, 1.0)
            pickable: true
        }
    }
}
"#;
        fs::write(proj_dir.join("src/main.at"), src).unwrap();

        let mut rt = StudioRuntime::open(&proj_dir, 960, 600).unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::SetMode(InteractionMode::Edit))
            .unwrap();

        let mut comp = StudioCompositor::new(960, 600, 1.0).unwrap();
        comp.sync_view3d(&rt).unwrap();
        let cap = comp.view3d.as_mut().unwrap().render_frame_png().unwrap();
        assert!(
            cap.distinct_rgb_samples > 24,
            "expected textured PBR variation, got {}",
            cap.distinct_rgb_samples
        );

        // Pick center of the bound GLB crate via real raycast.
        let screen_pt = comp
            .view3d
            .as_ref()
            .unwrap()
            .screen_point_for_instance("crate_obj")
            .expect("crate_obj projects on screen");
        let rev = rt.session.project.revision.seq;
        let out = comp
            .view3d
            .as_ref()
            .unwrap()
            .pick_at_logical_point(screen_pt[0], screen_pt[1], rev, &[])
            .unwrap();
        let outcome_dbg = format!("{out:?}");
        assert!(outcome_dbg.contains("crate_obj"), "pick={outcome_dbg}");

        rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(
            WorkbenchTab::Hierarchy,
        ))
        .unwrap();
        let obj_idx = rt
            .workbench
            .hierarchy_nodes
            .iter()
            .position(|n| n.instance_name == "crate_obj")
            .expect("crate_obj in hierarchy");
        rt.handle_overlay_msg(StudioOverlayMsg::SelectHierarchyNode(obj_idx))
            .unwrap();

        comp.sync_view3d(&rt).unwrap();
        comp.view3d.as_mut().unwrap().render_gpu_frame().unwrap();
        let handle_pt = comp
            .view3d
            .as_ref()
            .unwrap()
            .gizmo_axis_screen_point(GizmoAxis3d::X)
            .expect("3D gizmo X axis handle visible on GLB instance");
        let end_pt = [handle_pt[0] + 64.0, handle_pt[1]];
        let next_pos = comp
            .drag_3d_gizmo_axis(&mut rt, GizmoAxis3d::X, handle_pt, end_pt)
            .unwrap();
        assert!(next_pos[0].abs() > 0.1, "expected X translation delta");

        let updated_src = fs::read_to_string(proj_dir.join("src/main.at")).unwrap();
        assert!(
            !updated_src.contains("position: (0.0, 1.0, 0.0)"),
            "expected updated position in src/main.at"
        );

        // Cleanly verify no sample corruption when copied or undone.
        let backup_dir = tmp.path().join("copy_check");
        copy_dir_recursive(&proj_dir, &backup_dir);
        assert!(backup_dir.join("assets/crate_obj.glb").is_file());

        rt.handle_overlay_msg(StudioOverlayMsg::Undo).unwrap();
        assert_eq!(
            fs::read_to_string(proj_dir.join("src/main.at")).unwrap(),
            src
        );

        comp.clear_view3d();
        rt.session.close();
    });
}
