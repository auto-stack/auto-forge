use forge_agent::{
    AgentError, AgentPort, CancelToken, ContextSnapshot, Proposal, ProposalFilePatch,
    ProviderReply, StreamEvent,
};
use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleRequest,
};
use forge_project::{
    export_source_package, verify_source_package, FileEditKind, ForgeProject, SUPPORTED_SDK_VERSION,
};
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

fn run_on_big_stack(name: &str, f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .expect("spawn test thread");
    handle.join().unwrap();
}

fn target_debug_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("target")
        })
        .join("debug")
}

fn save_screenshot_if_requested(src_png: &Path, file_name: &str) {
    if let Some(dir) = std::env::var_os("AUTOFORGE_SAVE_SCREENSHOTS_DIR").map(PathBuf::from) {
        fs::create_dir_all(&dir).unwrap();
        fs::copy(src_png, dir.join(file_name)).unwrap();
    }
}

fn assert_png_rich(path: &Path, min_distinct_rgb: usize) {
    assert!(path.is_file(), "missing screenshot {}", path.display());
    let img = image::open(path).unwrap().to_rgba8();
    let (w, h) = img.dimensions();
    assert!(w >= 320 && h >= 240, "tiny screenshot {}x{}", w, h);
    let mut colors = HashSet::new();
    for px in img.pixels().step_by(29) {
        colors.insert([px[0], px[1], px[2]]);
    }
    assert!(
        colors.len() >= min_distinct_rgb,
        "screenshot `{}` lacked visual variety: {} colors < {}",
        path.display(),
        colors.len(),
        min_distinct_rgb
    );
}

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
                rgba.extend_from_slice(&[240, 82, 38, 255]);
            } else {
                rgba.extend_from_slice(&[42, 206, 240, 255]);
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
        "nodes": [{ "mesh": 0, "name": "WalkNode" }],
        "meshes": [{
            "name": "WalkMesh",
            "primitives": [{
                "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 },
                "indices": 3,
                "material": 0
            }]
        }],
        "materials": [{
            "name": "WalkMat",
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 1.0, 1.0, 1.0],
                "baseColorTexture": { "index": 0 },
                "metallicFactor": 0.2,
                "roughnessFactor": 0.45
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

fn find_text_runtime_lib() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ACE_TEXT_RUNTIME_LIB").map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
        "../../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
        "../../../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
        "../../target/runtime-release/ac_text_runtime.lib",
    ] {
        let p = manifest_dir.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn run_studio_cli(
    studio_exe: &Path,
    home_dir: &Path,
    project_dir: Option<&Path>,
    script_path: Option<&Path>,
    smoke_png: &Path,
    width: u32,
    height: u32,
) {
    let mut cmd = Command::new(studio_exe);
    cmd.args(["--home", home_dir.to_str().unwrap()]);
    if let Some(proj) = project_dir {
        cmd.args(["--project", proj.to_str().unwrap()]);
    }
    cmd.args([
        "--width",
        &width.to_string(),
        "--height",
        &height.to_string(),
        "--smoke-frames",
        "2",
        "--smoke-out",
        smoke_png.to_str().unwrap(),
    ]);
    if let Some(scr) = script_path {
        cmd.args(["--script", scr.to_str().unwrap()]);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "auto-forge.exe smoke failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn v_real_cli_binaries_e2e_app_2d_3d_export_and_cold_run() {
    let bin_dir = target_debug_dir();
    let studio_exe = bin_dir.join("auto-forge.exe");
    let player_exe = bin_dir.join("forge-player.exe");
    assert!(
        studio_exe.is_file(),
        "missing built {}",
        studio_exe.display()
    );
    assert!(
        player_exe.is_file(),
        "missing built {}",
        player_exe.display()
    );

    let tmp = TempDir::new().unwrap();
    let home_dir = tmp.path().join("studio_home");
    fs::create_dir_all(&home_dir).unwrap();

    // 1) Launcher (no project arg)
    let launcher_png = tmp.path().join("01-launcher.png");
    run_studio_cli(&studio_exe, &home_dir, None, None, &launcher_png, 1280, 760);
    assert_png_rich(&launcher_png, 16);
    save_screenshot_if_requested(&launcher_png, "01-launcher.png");

    // 2) App Studio (Workbench Files with .at syntax highlighting & line gutter)
    let app_dir = tmp.path().join("walk_app");
    fs::create_dir_all(app_dir.join("src")).unwrap();
    fs::write(
        app_dir.join("src/main.at"),
        r#"widget App {
    msg {
        AddAlpha
        AddBeta
        ResetAll
    }
    model {
        var draft str = ""
        var alpha int = 0
        var beta int = 0
        var note str = "empty"
    }
    view {
        col {
            text `Alpha=${.alpha} Beta=${.beta}`
            text `Note=${.note}`
            input "Type item label..." { bind: .draft }
            row {
                button "Add Alpha" { onclick: .AddAlpha }
                button "Add Beta" { onclick: .AddBeta }
                button "Reset All" { onclick: .ResetAll }
            }
        }
    }
    on {
        .AddAlpha -> {
            .alpha += 1
            .note = "alpha"
        }
        .AddBeta -> {
            .beta += 2
            .note = "beta"
        }
        .ResetAll -> {
            .alpha = 0
            .beta = 0
            .note = "reset"
        }
    }
}
"#,
    )
    .unwrap();
    let app_script = tmp.path().join("app_script.json");
    fs::write(
        &app_script,
        serde_json::to_vec(&json!([
            {"action": "click_overlay_button", "id": "mode-edit"},
            {"action": "click_overlay_button", "id": "workbench-toggle"},
            {"action": "click_overlay_button", "id": "workbench-tab-files"}
        ]))
        .unwrap(),
    )
    .unwrap();
    let app_studio_png = tmp.path().join("02-app-studio.png");
    run_studio_cli(
        &studio_exe,
        &home_dir,
        Some(&app_dir),
        Some(&app_script),
        &app_studio_png,
        1280,
        760,
    );
    assert_png_rich(&app_studio_png, 20);
    save_screenshot_if_requested(&app_studio_png, "02-app-studio.png");

    // 3) 2D Studio (PNG sprite + Edit mode + selected Hierarchy node -> X/Y 2D Gizmo)
    let game2d_dir = tmp.path().join("walk_2d");
    fs::create_dir_all(game2d_dir.join("src")).unwrap();
    fs::create_dir_all(game2d_dir.join("assets")).unwrap();
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/plan003/topdown-2d/src/main.at"),
        game2d_dir.join("src/main.at"),
    )
    .unwrap();
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/plan003/topdown-2d/src/resources.at"),
        game2d_dir.join("src/resources.at"),
    )
    .unwrap();
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/plan003/topdown-2d/src/target.at"),
        game2d_dir.join("src/target.at"),
    )
    .unwrap();
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/plan003/topdown-2d/assets/atlas.png"),
        game2d_dir.join("assets/atlas.png"),
    )
    .unwrap();
    let script_2d = tmp.path().join("script_2d.json");
    fs::write(
        &script_2d,
        serde_json::to_vec(&json!([
            {"action": "click_overlay_button", "id": "mode-edit"},
            {"action": "click_overlay_button", "id": "workbench-toggle"},
            {"action": "click_overlay_button", "id": "workbench-tab-hierarchy"},
            {"action": "click_overlay_button", "id": "hierarchy-node-1"}
        ]))
        .unwrap(),
    )
    .unwrap();
    let studio_2d_png = tmp.path().join("03-2d-studio-gizmo.png");
    run_studio_cli(
        &studio_exe,
        &home_dir,
        Some(&game2d_dir),
        Some(&script_2d),
        &studio_2d_png,
        1280,
        760,
    );
    assert_png_rich(&studio_2d_png, 20);
    save_screenshot_if_requested(&studio_2d_png, "03-2d-studio-gizmo.png");

    // 4) 3D Studio (bound PBR textured GLB + Edit mode + selected node -> RGB 3D Gizmo)
    let scene3d_dir = tmp.path().join("walk_3d");
    fs::create_dir_all(scene3d_dir.join("src")).unwrap();
    fs::create_dir_all(scene3d_dir.join("assets")).unwrap();
    fs::write(
        scene3d_dir.join("assets/showcase_cube.glb"),
        build_textured_cube_glb(),
    )
    .unwrap();
    fs::write(
        scene3d_dir.join("src/main.at"),
        r#"node Showcase3d {
    view-3d {
        camera3d cam {
            eye: (0.0, 2.2, 5.4)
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
        // @glb showcase_cube assets/showcase_cube.glb
        primitive3d showcase_cube {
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
"#,
    )
    .unwrap();
    let script_3d = tmp.path().join("script_3d.json");
    fs::write(
        &script_3d,
        serde_json::to_vec(&json!([
            {"action": "click_overlay_button", "id": "mode-edit"},
            {"action": "click_overlay_button", "id": "workbench-toggle"},
            {"action": "click_overlay_button", "id": "workbench-tab-hierarchy"},
            {"action": "click_overlay_button", "id": "hierarchy-node-3"}
        ]))
        .unwrap(),
    )
    .unwrap();
    let studio_3d_png = tmp.path().join("04-3d-studio-glb-gizmo.png");
    run_studio_cli(
        &studio_exe,
        &home_dir,
        Some(&scene3d_dir),
        Some(&script_3d),
        &studio_3d_png,
        1280,
        760,
    );
    assert_png_rich(&studio_3d_png, 24);
    save_screenshot_if_requested(&studio_3d_png, "04-3d-studio-glb-gizmo.png");

    // 5..7) Export all 3 shapes to standalone .exe bundles & cold-run their exes after deleting sources
    let ac_text_lib = find_text_runtime_lib();
    let caps = vec!["graphics".to_string(), "input".to_string()];

    // App standalone
    let app_proj = ForgeProject::open(&app_dir).unwrap();
    let app_pkg = tmp.path().join("pkg_app");
    export_source_package(&app_proj, &BTreeMap::new(), &caps, &app_pkg).unwrap();
    verify_source_package(&app_pkg).unwrap();
    let app_bundle = tmp.path().join("dist_app");
    build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: app_pkg,
            output_root: app_bundle.clone(),
            backend: OutputBackend::Ac,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: caps.clone(),
            ac_text_runtime_lib: ac_text_lib.clone(),
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "WalkApp".into(),
        player_exe_path: player_exe.clone(),
        bundle_root: app_bundle.clone(),
    })
    .unwrap();
    fs::remove_dir_all(&app_dir).unwrap();
    let p_app_png = tmp.path().join("05-player-app.png");
    let out_app = Command::new(app_bundle.join("WalkApp.exe"))
        .args([
            "--width",
            "960",
            "--height",
            "640",
            "--smoke-frames",
            "2",
            "--smoke-out",
            p_app_png.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out_app.status.success(),
        "WalkApp.exe failed: {}",
        String::from_utf8_lossy(&out_app.stderr)
    );
    assert_png_rich(&p_app_png, 6);
    save_screenshot_if_requested(&p_app_png, "05-player-app.png");

    // 2D standalone
    let g2d_proj = ForgeProject::open(&game2d_dir).unwrap();
    let mut g2d_lic = BTreeMap::new();
    g2d_lic.insert(
        "assets/atlas.png".into(),
        ("CC0-1.0".into(), "walkthrough".into()),
    );
    let g2d_pkg = tmp.path().join("pkg_2d");
    export_source_package(&g2d_proj, &g2d_lic, &caps, &g2d_pkg).unwrap();
    verify_source_package(&g2d_pkg).unwrap();
    let g2d_bundle = tmp.path().join("dist_2d");
    build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: g2d_pkg,
            output_root: g2d_bundle.clone(),
            backend: OutputBackend::Ac,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: caps.clone(),
            ac_text_runtime_lib: ac_text_lib.clone(),
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "Walk2D".into(),
        player_exe_path: player_exe.clone(),
        bundle_root: g2d_bundle.clone(),
    })
    .unwrap();
    fs::remove_dir_all(&game2d_dir).unwrap();
    let p_2d_png = tmp.path().join("06-player-2d.png");
    let out_2d = Command::new(g2d_bundle.join("Walk2D.exe"))
        .args([
            "--width",
            "960",
            "--height",
            "640",
            "--smoke-frames",
            "2",
            "--smoke-out",
            p_2d_png.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out_2d.status.success(),
        "Walk2D.exe failed: {}",
        String::from_utf8_lossy(&out_2d.stderr)
    );
    assert_png_rich(&p_2d_png, 8);
    save_screenshot_if_requested(&p_2d_png, "06-player-2d.png");

    // 3D GLB standalone
    let s3d_proj = ForgeProject::open(&scene3d_dir).unwrap();
    let mut s3d_lic = BTreeMap::new();
    s3d_lic.insert(
        "assets/showcase_cube.glb".into(),
        ("CC0-1.0".into(), "walkthrough".into()),
    );
    let s3d_pkg = tmp.path().join("pkg_3d");
    export_source_package(&s3d_proj, &s3d_lic, &caps, &s3d_pkg).unwrap();
    verify_source_package(&s3d_pkg).unwrap();
    let s3d_bundle = tmp.path().join("dist_3d");
    build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: s3d_pkg,
            output_root: s3d_bundle.clone(),
            backend: OutputBackend::Ac,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: caps,
            ac_text_runtime_lib: ac_text_lib,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "Walk3D".into(),
        player_exe_path: player_exe,
        bundle_root: s3d_bundle.clone(),
    })
    .unwrap();
    fs::remove_dir_all(&scene3d_dir).unwrap();
    let p_3d_png = tmp.path().join("07-player-3d-glb.png");
    let out_3d = Command::new(s3d_bundle.join("Walk3D.exe"))
        .args([
            "--width",
            "960",
            "--height",
            "640",
            "--smoke-frames",
            "2",
            "--smoke-out",
            p_3d_png.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out_3d.status.success(),
        "Walk3D.exe failed: {}",
        String::from_utf8_lossy(&out_3d.stderr)
    );
    assert_png_rich(&p_3d_png, 20);
    save_screenshot_if_requested(&p_3d_png, "07-player-3d-glb.png");
}

#[test]
fn v_studio_shortcuts_ctrl_s_undo_and_layout_bounds_non_overlapping() {
    run_on_big_stack(
        "v_studio_shortcuts_ctrl_s_undo_and_layout_bounds_non_overlapping",
        || {
            let tmp = TempDir::new().unwrap();
            let app_dir = tmp.path().join("shortcut_app");
            fs::create_dir_all(app_dir.join("src")).unwrap();
            let orig = r#"widget App {
    model { var count int = 0 }
    msg { Inc }
    on { .Inc -> { .count += 1 } }
    view {
        col {
            text `Val=${.count}`
            button "Inc" { onclick: .Inc }
        }
    }
}
"#;
            fs::write(app_dir.join("src/main.at"), orig).unwrap();

            let mut rt = StudioRuntime::open(&app_dir, 1280, 760).unwrap();
            let mut comp = StudioCompositor::new(1280, 760, 1.0).unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleWorkbench)
                .unwrap();
            let button = rt
                .workbench
                .hierarchy_nodes
                .iter()
                .position(|row| row.kind_tag == "UI/button")
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::SelectHierarchyNode(button))
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleInspector)
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleCommands)
                .unwrap();

            // The properties and AI panels are mutually exclusive.
            comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

            let toolbar = comp
                .studio_surface
                .widget_bounds(&rt.overlay_ui, Id::from("studio-toolbar"))
                .expect("studio-toolbar bounds");
            let wb = comp
                .studio_surface
                .widget_bounds(&rt.overlay_ui, Id::from("studio-workbench"))
                .expect("studio-workbench bounds");
            let insp = comp
                .studio_surface
                .widget_bounds(&rt.overlay_ui, Id::from("studio-inspector"))
                .expect("studio-inspector bounds");
            assert!(comp
                .studio_surface
                .widget_bounds(&rt.overlay_ui, Id::from("studio-ai-bar"))
                .is_none());

            assert!(toolbar.width > 400.0 && toolbar.height > 20.0);
            assert!(wb.width > 180.0 && wb.height > 100.0);
            assert!(insp.width > 180.0 && insp.height > 40.0);

            assert!(
                toolbar.y + toolbar.height <= wb.y + 1.0,
                "toolbar overlapped workbench: {:?} vs {:?}",
                toolbar,
                wb
            );
            assert!(
                wb.x + wb.width <= insp.x + 1.0,
                "workbench overlapped inspector: {:?} vs {:?}",
                wb,
                insp
            );
            assert!(toolbar.y + toolbar.height <= insp.y + 1.0);
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleCommands)
                .unwrap();
            comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
            let ai_bar = comp
                .studio_surface
                .widget_bounds(&rt.overlay_ui, Id::from("studio-ai-bar"))
                .expect("explicit AI bar");
            let wb = comp
                .studio_surface
                .widget_bounds(&rt.overlay_ui, Id::from("studio-workbench"))
                .expect("workbench alongside AI");
            assert!(ai_bar.width > 400.0 && ai_bar.height > 24.0);
            assert!(comp
                .studio_surface
                .widget_bounds(&rt.overlay_ui, Id::from("studio-inspector"))
                .is_none());
            assert!(
                wb.y + wb.height <= ai_bar.y + 1.0,
                "workbench overlapped ai_bar: {:?} vs {:?}",
                wb,
                ai_bar
            );
            assert!(toolbar.y + toolbar.height <= wb.y + 1.0);
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
                .unwrap();

            // Ctrl+S saves dirty editor buffer; Ctrl+Z undoes cleanly.
            let edited = orig.replace("Val=${.count}", "Saved=${.count}");
            rt.handle_overlay_msg(StudioOverlayMsg::SourceEditorChanged(edited.clone()))
                .unwrap();
            let t_save = comp
                .execute_workspace_script_step(
                    0,
                    &StudioScriptAction::SendKey {
                        key: "s".into(),
                        ctrl: true,
                    },
                    &mut rt,
                )
                .unwrap();
            assert!(t_save.error.is_none());
            assert_eq!(
                fs::read_to_string(app_dir.join("src/main.at")).unwrap(),
                edited
            );

            let t_undo = comp
                .execute_workspace_script_step(
                    1,
                    &StudioScriptAction::SendKey {
                        key: "z".into(),
                        ctrl: true,
                    },
                    &mut rt,
                )
                .unwrap();
            assert!(t_undo.error.is_none());
            assert_eq!(
                fs::read_to_string(app_dir.join("src/main.at")).unwrap(),
                orig
            );

            // Escape closes open Export Modal in Edit/Create mode.
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleExportModal)
                .unwrap();
            assert!(rt.export_modal.open);
            let _ = comp
                .execute_workspace_script_step(
                    2,
                    &StudioScriptAction::SendKey {
                        key: "Escape".into(),
                        ctrl: false,
                    },
                    &mut rt,
                )
                .unwrap();
            assert!(!rt.export_modal.open);

            rt.session.close();
        },
    );
}

struct FailingOnceThenFixedProvider {
    should_fail: bool,
    fixed_content: String,
}

impl AgentPort for FailingOnceThenFixedProvider {
    fn name(&self) -> &str {
        if self.should_fail {
            "failing-provider"
        } else {
            "recover-provider"
        }
    }

    fn propose(
        &self,
        job_id: &str,
        ctx: &ContextSnapshot,
        _user_prompt: &str,
        _cancel: &CancelToken,
        _on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderReply, AgentError> {
        if self.should_fail {
            return Err(AgentError::ProviderError(
                "simulated HTTP 503 upstream timeout".into(),
            ));
        }
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.to_string(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: "src/main.at".into(),
                kind: FileEditKind::Modify,
                new_content: self.fixed_content.clone(),
            }],
            assets: vec![],
            explanation: "Recovered retry applied".into(),
            requested_tools: vec![],
            requested_grants: vec![],
        }))
    }
}

#[test]
fn v_ai_provider_error_recovery_preserves_prompt_and_project() {
    run_on_big_stack(
        "v_ai_provider_error_recovery_preserves_prompt_and_project",
        || {
            let tmp = TempDir::new().unwrap();
            let app_dir = tmp.path().join("ai_recovery_app");
            fs::create_dir_all(app_dir.join("src")).unwrap();
            let orig = r#"widget App {
    model { var count int = 0 }
    msg { Inc }
    on { .Inc -> { .count += 1 } }
    view {
        col {
            text `Before=${.count}`
            button "Inc" { onclick: .Inc }
        }
    }
}
"#;
            fs::write(app_dir.join("src/main.at"), orig).unwrap();

            let mut rt = StudioRuntime::open(&app_dir, 1024, 640).unwrap();
            let orig_rev = rt.session.project.revision.seq;

            let fail_provider = Arc::new(FailingOnceThenFixedProvider {
                should_fail: true,
                fixed_content: String::new(),
            });
            rt.set_provider_override(fail_provider as Arc<dyn AgentPort>);

            let prompt_text = "Change label Before to After".to_string();
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::AiPromptChanged(prompt_text.clone()))
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::AskAi).unwrap();
            assert!(rt.authoring.scope_modal.is_some());
            rt.handle_overlay_msg(StudioOverlayMsg::ConfirmScope)
                .unwrap();
            rt.wait_background_jobs(Duration::from_secs(30));

            assert!(!rt.authoring.ai_in_flight);
            assert_eq!(rt.authoring.ai_prompt, prompt_text);
            assert!(rt.authoring.pending_proposal.is_none());
            assert!(
                rt.authoring.ai_status.contains("retry")
                    || rt.authoring.ai_status.contains("failed"),
                "status={}",
                rt.authoring.ai_status
            );
            assert_eq!(rt.session.project.revision.seq, orig_rev);
            assert_eq!(
                fs::read_to_string(app_dir.join("src/main.at")).unwrap(),
                orig
            );

            // Retry with healthy provider without retyping the preserved prompt.
            let fixed = orig.replace("Before=${.count}", "After=${.count}");
            let ok_provider = Arc::new(FailingOnceThenFixedProvider {
                should_fail: false,
                fixed_content: fixed.clone(),
            });
            rt.set_provider_override(ok_provider as Arc<dyn AgentPort>);
            rt.handle_overlay_msg(StudioOverlayMsg::AskAi).unwrap();
            assert!(rt.authoring.scope_modal.is_some());
            rt.handle_overlay_msg(StudioOverlayMsg::ConfirmScope)
                .unwrap();
            rt.wait_background_jobs(Duration::from_secs(30));

            assert!(rt.authoring.pending_proposal.is_some());
            rt.handle_overlay_msg(StudioOverlayMsg::AcceptAiProposal)
                .unwrap();
            assert_eq!(
                fs::read_to_string(app_dir.join("src/main.at")).unwrap(),
                fixed
            );
            rt.session.close();
        },
    );
}
