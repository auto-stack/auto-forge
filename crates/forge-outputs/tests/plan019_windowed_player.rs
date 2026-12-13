use forge_outputs::{
    assert_clean_output_tree, build_standalone_bundle, OutputBackend, OutputRequest, ProductShape,
    StandaloneBundleRequest, STANDALONE_BUNDLE_FORMAT,
};
use forge_project::{export_source_package, ForgeProject, SUPPORTED_SDK_VERSION};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use tempfile::TempDir;

const TOPDOWN_MAIN: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/main.at");
const TOPDOWN_RES: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/resources.at");
const TOPDOWN_TARGET: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/target.at");
const TOPDOWN_ATLAS: &[u8] =
    include_bytes!("../../../fixtures/plan003/topdown-2d/assets/atlas.png");
const TOPDOWN_LICENSE: &str =
    include_str!("../../../fixtures/plan003/topdown-2d/assets/LICENSE.txt");

const SCENE3D_DUAL_BEACON_SRC: &str = r#"use std.age_math3d.Mat4
use std.age_math3d.Vec3

fn orb_xform(i int, t float) Mat4 {
    let fi = i as float
    let pos = math3d.vec3((fi - 1.5) * 1.3, 0.35 * math3d.sin(t + fi), 0.0)
    return math3d.mat4_from_trs(pos, math3d.quat_identity(), math3d.vec3_one())
}

node DualBeaconScene {
    msg { Sunset }
    model {
        var sun_y float = 0.8
        var fog_far float = 26.0
        var pt_energy float = 3.5
        var north_y float = 0.25
        var south_y float = 0.0
    }
    on {
        .Sunset -> {
            .sun_y = 0.15
            .fog_far = 14.0
            .pt_energy = 8.0
            .north_y = 1.15
            .south_y = 0.65
        }
    }
    view-3d {
        camera3d cam {
            eye: (0.0, 2.8, 7.5)
            target: (0.0, 0.0, 0.0)
            fov: 48.0
        }
        hemisphereLight hemi {
            sky_color: (0.5, 0.75, 1.0)
            ground_color: (0.18, 0.14, 0.12)
            energy: 0.8
        }
        directionalLight sun {
            direction: (0.5, .sun_y, 0.6)
            color: (1.0, 0.95, 0.85)
            energy: 1.6
        }
        pointLight orb {
            position: (-1.5, 2.0, 1.5)
            color: (1.0, 0.35, 0.1)
            energy: .pt_energy
            distance: 12.0
            decay: 2.0
        }
        sky3d sky {
            sun_direction: (0.3, .sun_y, -0.8)
            turbidity: 4.0
            rayleigh: 2.0
            mie_coefficient: 0.005
            mie_directional_g: 0.8
            exposure: 0.55
        }
        fog3d mist {
            mode: "linear"
            color: (0.35, 0.45, 0.6)
            near: 4.0
            far: .fog_far
        }
        primitive3d beacon_north {
            kind: "cylinder"
            radius: 0.42
            height: 1.4
            position: (-2.2, .north_y, -0.4)
            color: (0.95, 0.55, 0.2)
            metallic: 0.4
            roughness: 0.3
        }
        primitive3d beacon_south {
            kind: "cylinder"
            radius: 0.42
            height: 1.4
            position: (2.2, .south_y, -0.4)
            color: (0.25, 0.75, 0.95)
            metallic: 0.4
            roughness: 0.3
        }
        instancedMesh pillars {
            kind: "cylinder"
            radius: 0.35
            height: 1.5
            count: 4
            time: 0.0
            transform: orb_xform
            color: (0.85, 0.85, 0.9)
            metallic: 0.5
            roughness: 0.3
        }
    }
}
"#;

fn counter_src() -> &'static str {
    r#"widget App {
    msg { AddTwo }

    model {
        var count int = 0
    }

    view {
        col {
            text `Counter: ${.count}`
            button "+2" { onclick: .AddTwo }
            style: "gap-3 p-4"
        }
    }

    on {
        .AddTwo -> { .count += 2 }
    }
}
"#
}

fn text_runtime_lib() -> PathBuf {
    if let Some(p) = std::env::var_os("ACE_TEXT_RUNTIME_LIB").map(PathBuf::from) {
        if p.is_file() {
            return p;
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
        "../../../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
    ] {
        let p = manifest_dir.join(rel);
        if p.is_file() {
            return p;
        }
    }
    panic!("ac_text_runtime.lib not found");
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn forge_player_exe() -> &'static Path {
    static PLAYER_BIN: OnceLock<PathBuf> = OnceLock::new();
    PLAYER_BIN
        .get_or_init(|| {
            if let Some(candidate) = std::env::current_exe()
                .ok()
                .and_then(|p| {
                    p.parent()
                        .and_then(|d| d.parent())
                        .map(|d| d.join("forge-player.exe"))
                })
                .filter(|p| p.is_file())
            {
                return candidate;
            }
            let root = workspace_root();
            let status = Command::new("cargo")
                .current_dir(&root)
                .args(["build", "-p", "forge-player"])
                .status()
                .expect("spawn cargo build -p forge-player");
            assert!(status.success(), "cargo build -p forge-player failed");

            let target_dir = std::env::var_os("CARGO_TARGET_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| root.join("target"));
            let bin = target_dir.join("debug/forge-player.exe");
            assert!(
                bin.is_file(),
                "forge-player.exe missing at {}",
                bin.display()
            );
            bin
        })
        .as_path()
}

fn assert_png_non_blank(png_path: &Path) {
    let bytes = fs::read(png_path).expect("read smoke PNG");
    assert!(bytes.len() > 64, "smoke PNG unexpectedly small");
    let img = image::load_from_memory(&bytes)
        .expect("decode smoke PNG")
        .to_rgba8();
    let raw = img.as_raw();
    let first = &raw[..4];
    assert!(
        raw.as_chunks::<4>()
            .0
            .iter()
            .any(|px| px.as_slice() != first),
        "rendered smoke PNG `{}` is uniform/blank",
        png_path.display()
    );
}

#[test]
fn v_player_windowed_widget_smoke() {
    // 1. Audit cargo tree -p forge-player for zero forbidden dependencies.
    let tree = Command::new("cargo")
        .current_dir(workspace_root())
        .args(["tree", "-p", "forge-player", "--prefix", "none"])
        .output()
        .expect("run cargo tree -p forge-player");
    assert!(tree.status.success(), "cargo tree failed");
    let stdout = String::from_utf8_lossy(&tree.stdout);
    for forbidden in [
        "forge-project ",
        "forge-runtime ",
        "forge-agent ",
        "forge-app ",
        "forge-outputs ",
        "forge-studio ",
        "ureq ",
        "auto-lang-cli ",
    ] {
        assert!(
            !stdout.contains(forbidden),
            "forge-player transitively pulled forbidden dependency `{forbidden}`"
        );
    }

    // 2. Package counter A2R bundle to a Chinese + space path, delete source, smoke-frames GPU render.
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("src_widget");
    fs::create_dir_all(proj_dir.join("src")).unwrap();
    fs::write(proj_dir.join("src/main.at"), counter_src()).unwrap();
    let proj = ForgeProject::open(&proj_dir).unwrap();
    let pkg_dir = tmp.path().join("pkg_widget");
    export_source_package(
        &proj,
        &BTreeMap::new(),
        &[
            "graphics".into(),
            "input".into(),
            "age.packages.v1".into(),
            "ac.runtime.text.v1".into(),
        ],
        &pkg_dir,
    )
    .unwrap();

    let bundle_dir = tmp.path().join("演示 作品 App/WidgetBundle");
    let bm = build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: pkg_dir.clone(),
            output_root: bundle_dir.clone(),
            backend: OutputBackend::A2r,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: vec![
                "graphics".into(),
                "input".into(),
                "age.packages.v1".into(),
                "ac.runtime.text.v1".into(),
            ],
            ac_text_runtime_lib: Some(text_runtime_lib()),
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "CounterApp".into(),
        player_exe_path: forge_player_exe().to_path_buf(),
        bundle_root: bundle_dir.clone(),
    })
    .unwrap();
    assert_eq!(bm.format, STANDALONE_BUNDLE_FORMAT);
    assert!(!bm.uses_av_fallback);
    assert_clean_output_tree(&bundle_dir).unwrap();

    fs::remove_dir_all(&proj_dir).unwrap();
    fs::remove_dir_all(&pkg_dir).unwrap();

    let exe = bundle_dir.join("CounterApp.exe");
    let png = tmp.path().join("widget_smoke.png");
    let report = tmp.path().join("widget_report.json");
    let out = Command::new(&exe)
        .current_dir(&bundle_dir)
        .args([
            "--smoke-frames",
            "2",
            "--smoke-out",
            png.to_str().unwrap(),
            "--report",
            report.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "widget --smoke-frames failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_png_non_blank(&png);

    let rep: Value = serde_json::from_str(&fs::read_to_string(&report).unwrap()).unwrap();
    assert_eq!(rep["passed"], Value::Bool(true));
    assert_eq!(rep["uses_av_fallback"], Value::Bool(false));
    assert_eq!(rep["shape"], Value::String("widget_app".into()));
    assert!(rep["texts"].to_string().contains("Counter: 2"));

    let verify = Command::new(&exe)
        .current_dir(&bundle_dir)
        .arg("--verify")
        .output()
        .unwrap();
    assert!(verify.status.success());
}

#[test]
fn v_player_windowed_topdown_smoke() {
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("src_td");
    fs::create_dir_all(proj_dir.join("src")).unwrap();
    fs::create_dir_all(proj_dir.join("assets")).unwrap();
    fs::write(proj_dir.join("src/main.at"), TOPDOWN_MAIN).unwrap();
    fs::write(proj_dir.join("src/resources.at"), TOPDOWN_RES).unwrap();
    fs::write(proj_dir.join("src/target.at"), TOPDOWN_TARGET).unwrap();
    fs::write(proj_dir.join("assets/atlas.png"), TOPDOWN_ATLAS).unwrap();
    fs::write(proj_dir.join("assets/LICENSE.txt"), TOPDOWN_LICENSE).unwrap();
    let proj = ForgeProject::open(&proj_dir).unwrap();
    let mut lic = BTreeMap::new();
    lic.insert(
        "assets/atlas.png".into(),
        ("CC0-1.0".into(), "age-examples/m3/topdown-2d".into()),
    );
    lic.insert(
        "assets/LICENSE.txt".into(),
        ("CC0-1.0".into(), "age-examples/m3/topdown-2d".into()),
    );
    let pkg_dir = tmp.path().join("pkg_td");
    export_source_package(
        &proj,
        &lic,
        &[
            "graphics".into(),
            "input".into(),
            "age.packages.v1".into(),
            "ac.runtime.text.v1".into(),
        ],
        &pkg_dir,
    )
    .unwrap();

    for (backend, name) in [
        (OutputBackend::Ac, "TopdownAc"),
        (OutputBackend::A2r, "TopdownA2r"),
    ] {
        let bundle_dir = tmp.path().join(format!("独立 2D/{name}"));
        let bm = build_standalone_bundle(&StandaloneBundleRequest {
            output_req: OutputRequest {
                source_package_dir: pkg_dir.clone(),
                output_root: bundle_dir.clone(),
                backend,
                sdk_identity: SUPPORTED_SDK_VERSION.into(),
                grants: vec![
                    "graphics".into(),
                    "input".into(),
                    "age.packages.v1".into(),
                    "ac.runtime.text.v1".into(),
                ],
                ac_text_runtime_lib: Some(text_runtime_lib()),
                rustc_path: None,
                simulate_publish_fault: false,
            },
            product_name: name.into(),
            player_exe_path: forge_player_exe().to_path_buf(),
            bundle_root: bundle_dir.clone(),
        })
        .unwrap();
        assert_eq!(bm.shape, ProductShape::Topdown2d);
        assert!(!bm.uses_av_fallback);
        assert_clean_output_tree(&bundle_dir).unwrap();

        let exe = bundle_dir.join(format!("{name}.exe"));
        let png = tmp.path().join(format!("{name}.png"));
        let report = tmp.path().join(format!("{name}.json"));
        let out = Command::new(&exe)
            .current_dir(&bundle_dir)
            .args([
                "--smoke-frames",
                "2",
                "--smoke-out",
                png.to_str().unwrap(),
                "--report",
                report.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "topdown `{name}` --smoke-frames failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_png_non_blank(&png);
        let rep: Value = serde_json::from_str(&fs::read_to_string(&report).unwrap()).unwrap();
        assert_eq!(rep["passed"], Value::Bool(true));
        assert!(rep["tick_world"].is_array());

        let verify = Command::new(&exe)
            .current_dir(&bundle_dir)
            .arg("--verify")
            .output()
            .unwrap();
        assert!(verify.status.success());
    }

    fs::remove_dir_all(&proj_dir).unwrap();
    fs::remove_dir_all(&pkg_dir).unwrap();
}

#[test]
fn v_player_windowed_scene3d_smoke() {
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("src_3d");
    fs::create_dir_all(proj_dir.join("src")).unwrap();
    fs::write(
        proj_dir.join("pac.at"),
        "name: \"dual-beacon-3d\"\nversion: \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(proj_dir.join("src/main.at"), SCENE3D_DUAL_BEACON_SRC).unwrap();
    let proj = ForgeProject::open(&proj_dir).unwrap();
    let pkg_dir = tmp.path().join("pkg_3d");
    export_source_package(
        &proj,
        &BTreeMap::new(),
        &["graphics".into(), "input".into()],
        &pkg_dir,
    )
    .unwrap();

    let bundle_dir = tmp.path().join("灯塔 3D 体验/DualBeacon");
    let bm = build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: pkg_dir.clone(),
            output_root: bundle_dir.clone(),
            backend: OutputBackend::A2r,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: vec!["graphics".into(), "input".into()],
            ac_text_runtime_lib: None,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "DualBeacon3D".into(),
        player_exe_path: forge_player_exe().to_path_buf(),
        bundle_root: bundle_dir.clone(),
    })
    .unwrap();
    assert_eq!(bm.shape, ProductShape::Scene3d);
    assert!(!bm.uses_av_fallback);
    assert_clean_output_tree(&bundle_dir).unwrap();

    fs::remove_dir_all(&proj_dir).unwrap();
    fs::remove_dir_all(&pkg_dir).unwrap();

    let exe = bundle_dir.join("DualBeacon3D.exe");
    let png = tmp.path().join("scene3d_smoke.png");
    let report = tmp.path().join("scene3d_report.json");
    let out = Command::new(&exe)
        .current_dir(&bundle_dir)
        .args([
            "--smoke-frames",
            "2",
            "--smoke-out",
            png.to_str().unwrap(),
            "--report",
            report.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "scene3d --smoke-frames failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_png_non_blank(&png);

    let rep: Value = serde_json::from_str(&fs::read_to_string(&report).unwrap()).unwrap();
    assert_eq!(rep["passed"], Value::Bool(true));
    assert_eq!(rep["uses_av_fallback"], Value::Bool(false));
    assert_eq!(rep["shape"], Value::String("scene3d".into()));

    let verify_rep = tmp.path().join("scene3d_verify.json");
    let verify = Command::new(&exe)
        .current_dir(&bundle_dir)
        .args(["--verify", "--report", verify_rep.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(verify.status.success());
    let vjson: Value = serde_json::from_str(&fs::read_to_string(&verify_rep).unwrap()).unwrap();
    assert_eq!(vjson["passed"], Value::Bool(true));
    assert_eq!(vjson["uses_av_fallback"], Value::Bool(false));
}
