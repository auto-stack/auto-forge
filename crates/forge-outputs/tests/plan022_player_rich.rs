use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleRequest,
};
use forge_project::{
    export_source_package, verify_source_package, ForgeProject, SUPPORTED_SDK_VERSION,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use tempfile::TempDir;

fn forge_player_exe() -> &'static Path {
    static PLAYER_BIN: OnceLock<PathBuf> = OnceLock::new();
    PLAYER_BIN
        .get_or_init(|| {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()
                .unwrap();
            let status = Command::new("cargo")
                .current_dir(&root)
                .args(["build", "-p", "forge-player"])
                .status()
                .expect("build forge-player");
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

#[test]
fn v_player_scene3d_send_and_camera_diff() {
    let player_bin = forge_player_exe().to_path_buf();
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("scene3d_proj");
    fs::create_dir_all(proj_dir.join("src")).unwrap();
    fs::write(
        proj_dir.join("pac.at"),
        "name: \"dual-beacon-3d\"\nversion: \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(proj_dir.join("src/main.at"), SCENE3D_DUAL_BEACON_SRC).unwrap();

    let pkg_dir = tmp.path().join("pkg");
    let project = ForgeProject::open(&proj_dir).unwrap();
    let mut licenses = BTreeMap::new();
    for rel in project.asset_files.keys() {
        licenses.insert(rel.clone(), ("CC0-1.0".into(), "fixture".into()));
    }
    let grants = vec!["graphics".to_string(), "input".to_string()];
    export_source_package(&project, &licenses, &grants, &pkg_dir).unwrap();
    verify_source_package(&pkg_dir).unwrap();

    let bundle_dir = tmp.path().join("dist/DualBeacon3D");
    let bundle = build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: pkg_dir,
            output_root: bundle_dir.clone(),
            backend: OutputBackend::A2r,
            sdk_identity: SUPPORTED_SDK_VERSION.to_string(),
            grants,
            ac_text_runtime_lib: None,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "DualBeacon3D".into(),
        player_exe_path: player_bin,
        bundle_root: bundle_dir.clone(),
    })
    .unwrap();
    let exe = bundle_dir.join(&bundle.exe_file);
    assert!(exe.is_file());

    let png_base = tmp.path().join("scene3d_base.png");
    let png_sunset = tmp.path().join("scene3d_sunset.png");

    let run_base = Command::new(&exe)
        .current_dir(&bundle_dir)
        .args([
            "--smoke-frames",
            "2",
            "--smoke-out",
            png_base.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        run_base.status.success(),
        "baseline failed: {}",
        String::from_utf8_lossy(&run_base.stderr)
    );

    let run_sunset = Command::new(&exe)
        .current_dir(&bundle_dir)
        .args([
            "--smoke-frames",
            "2",
            "--send",
            "Sunset",
            "--smoke-out",
            png_sunset.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        run_sunset.status.success(),
        "--send Sunset failed: {}",
        String::from_utf8_lossy(&run_sunset.stderr)
    );

    let img_a = image::open(&png_base).unwrap().to_rgba8();
    let img_b = image::open(&png_sunset).unwrap().to_rgba8();
    assert_eq!(img_a.dimensions(), img_b.dimensions());
    let changed_pixels = img_a
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(img_b.as_raw().as_chunks::<4>().0.iter())
        .filter(|(pa, pb)| pa != pb)
        .count();
    assert!(
        changed_pixels > 50,
        "expected visible Scene3d lighting/frame diff after `--send Sunset`, changed_pixels={changed_pixels}"
    );
}
