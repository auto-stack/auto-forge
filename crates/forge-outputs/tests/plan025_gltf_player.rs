use forge_app::assets::{AssetImportRequest, AssetKind, AssetWorkbench};
use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleRequest,
};
use forge_project::{
    export_source_package, verify_source_package, ForgeProject, SUPPORTED_SDK_VERSION,
};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tempfile::TempDir;

fn build_textured_cube_glb() -> Vec<u8> {
    let positions: [[f32; 3]; 24] = [
        [-0.9, -0.9, 0.9],
        [0.9, -0.9, 0.9],
        [0.9, 0.9, 0.9],
        [-0.9, 0.9, 0.9],
        [0.9, -0.9, -0.9],
        [-0.9, -0.9, -0.9],
        [-0.9, 0.9, -0.9],
        [0.9, 0.9, -0.9],
        [0.9, -0.9, 0.9],
        [0.9, -0.9, -0.9],
        [0.9, 0.9, -0.9],
        [0.9, 0.9, 0.9],
        [-0.9, -0.9, -0.9],
        [-0.9, -0.9, 0.9],
        [-0.9, 0.9, 0.9],
        [-0.9, 0.9, -0.9],
        [-0.9, 0.9, 0.9],
        [0.9, 0.9, 0.9],
        [0.9, 0.9, -0.9],
        [-0.9, 0.9, -0.9],
        [-0.9, -0.9, -0.9],
        [0.9, -0.9, -0.9],
        [0.9, -0.9, 0.9],
        [-0.9, -0.9, 0.9],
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
    let mut rgba = Vec::with_capacity(4 * 4 * 4);
    for y in 0..4 {
        for x in 0..4 {
            if (x < 2) ^ (y < 2) {
                rgba.extend_from_slice(&[245, 70, 40, 255]);
            } else {
                rgba.extend_from_slice(&[40, 200, 245, 255]);
            }
        }
    }
    let png_bytes = agp::assets::encode_png_rgba(4, 4, &rgba).expect("encode png");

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
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0, "name": "StandNode" }],
        "meshes": [{
            "name": "StandMesh",
            "primitives": [{
                "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 },
                "indices": 3,
                "material": 0
            }]
        }],
        "materials": [{
            "name": "StandMat",
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                "baseColorTexture": { "index": 0 },
                "metallicFactor": 0.2,
                "roughnessFactor": 0.4
            }
        }],
        "textures": [{ "source": 0 }],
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
            { "bufferView": 0, "componentType": 5126, "count": 24, "type": "VEC3", "min": [-0.9, -0.9, -0.9], "max": [0.9, 0.9, 0.9] },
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
    glb.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    glb.extend_from_slice(&bin);
    glb
}

fn find_forge_player_exe() -> PathBuf {
    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("target")
        });
    target_dir.join("debug").join("forge-player.exe")
}

#[test]
fn v_gltf_standalone_bundle_export_and_cold_player_render() {
    let player_exe = find_forge_player_exe();
    assert!(
        player_exe.is_file(),
        "forge-player.exe missing at {}; run `cargo build -p forge-player` first",
        player_exe.display()
    );

    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("glb_player_proj");
    fs::create_dir_all(proj_dir.join("src")).unwrap();
    let src = r#"node ColdGlbScene {
    view-3d {
        camera3d cam {
            eye: (0.0, 2.0, 5.2)
            target: (0.0, 0.8, 0.0)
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
        // @glb hero_cube assets/hero_cube.glb
        primitive3d hero_cube {
            kind: "box"
            width: 1.0
            height: 1.0
            depth: 1.0
            position: (0.0, 0.8, 0.0)
            scale: (1.0, 1.0, 1.0)
            color: (1.0, 1.0, 1.0)
        }
    }
}
"#;
    fs::write(proj_dir.join("src/main.at"), src).unwrap();

    let mut project = ForgeProject::open(&proj_dir).unwrap();
    let req = AssetImportRequest {
        rel_path: "assets/hero_cube.glb".into(),
        object_key: Some("assets/hero_cube.glb".into()),
        kind: AssetKind::Glb,
        bytes: build_textured_cube_glb(),
        license: "CC0-1.0".into(),
        commit_token: "plan025-player-import".into(),
    };
    AssetWorkbench::import_asset(&mut project, None, &req, None).unwrap();

    let pkg_dir = tmp.path().join("src_pkg");
    let mut licenses = BTreeMap::new();
    licenses.insert(
        "assets/hero_cube.glb".to_string(),
        ("CC0-1.0".to_string(), "generated test glb".to_string()),
    );
    let caps = vec!["graphics".to_string(), "input".to_string()];
    export_source_package(&project, &licenses, &caps, &pkg_dir).unwrap();
    verify_source_package(&pkg_dir).unwrap();

    let bundle_dir = tmp.path().join("dist_glb_3d");
    let manifest = build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: pkg_dir,
            output_root: bundle_dir.clone(),
            backend: OutputBackend::Ac,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: caps,
            ac_text_runtime_lib: None,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "GlbShowcase".into(),
        player_exe_path: player_exe,
        bundle_root: bundle_dir.clone(),
    })
    .unwrap();
    assert!(!manifest.uses_av_fallback);
    assert!(bundle_dir.join("assets/hero_cube.glb").is_file());
    assert_eq!(
        manifest.output_manifest.entry_module,
        "scene3d/descriptor.json"
    );
    assert!(!bundle_dir.join("src/main.at").exists());

    // Delete source project to guarantee cold execution.
    fs::remove_dir_all(&proj_dir).unwrap();

    let smoke_png = tmp.path().join("cold_glb_frame.png");
    let smoke_rep = tmp.path().join("cold_glb_report.json");
    let out = Command::new(bundle_dir.join("GlbShowcase.exe"))
        .arg("--smoke-frames")
        .arg("2")
        .arg("--width")
        .arg("640")
        .arg("--height")
        .arg("480")
        .arg("--smoke-out")
        .arg(&smoke_png)
        .arg("--report")
        .arg(&smoke_rep)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "cold GlbShowcase.exe failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(smoke_png.is_file());
    let img = image::open(&smoke_png).unwrap().to_rgba8();
    assert_eq!(img.dimensions(), (640, 480));
    let mut colors = std::collections::HashSet::new();
    for p in img.pixels().step_by(23) {
        colors.insert([p[0], p[1], p[2]]);
    }
    assert!(
        colors.len() > 24,
        "expected rich textured 3D render from cold exe, got {} samples",
        colors.len()
    );

    // A new bundle must not fall back to author code even if a stray file exists.
    fs::write(bundle_dir.join("main.at"), src).unwrap();
    fs::remove_file(bundle_dir.join("scene3d/descriptor.json")).unwrap();
    let broken = Command::new(bundle_dir.join("GlbShowcase.exe"))
        .arg("--verify")
        .output()
        .unwrap();
    let diagnostic = String::from_utf8_lossy(&broken.stderr);
    assert!(
        !broken.status.success() && diagnostic.contains("scene3d/descriptor.json"),
        "{diagnostic}"
    );
}
