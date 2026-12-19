use agp::renderer::capture::compare_png;
use forge_app::{TargetBandsMs, TelemetryCollector, TelemetrySample};
use forge_outputs::{
    assert_clean_output_tree, build_a2r_output, build_ac_output,
    verify_scene3d_three_backend_parity, OutputBackend, OutputRequest, ProductShape,
    Scene3dColdRunner, THREE_BACKEND_RECEIPT_FORMAT,
};
use forge_project::{export_source_package, ForgeProject, SUPPORTED_SDK_VERSION};
use forge_runtime::view3d_gpu::View3dGpuSession;
use forge_runtime::{PreviewGrants, PreviewRequest, PreviewSession, ViewportTransform};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tempfile::TempDir;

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

fn create_scene3d_source_package(work_dir: &Path, pkg_dir: &Path) {
    fs::create_dir_all(work_dir.join("src")).unwrap();
    fs::write(
        work_dir.join("pac.at"),
        "name: \"dual-beacon-3d\"\nversion: \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src").join("main.at"),
        SCENE3D_DUAL_BEACON_SRC,
    )
    .unwrap();

    let project = ForgeProject::open(work_dir).unwrap();
    let licenses = BTreeMap::new();
    let caps = vec!["graphics".to_string(), "input".to_string()];
    export_source_package(&project, &licenses, &caps, pkg_dir).unwrap();
}

fn find_files_with_ext(root: &Path, ext: &str) -> Vec<PathBuf> {
    let mut hits = Vec::new();
    if !root.exists() {
        return hits;
    }
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            hits.extend(find_files_with_ext(&path, ext));
        } else if path.extension().and_then(|s| s.to_str()) == Some(ext) {
            hits.push(path);
        }
    }
    hits
}

fn copy_dir_all(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let ft = entry.file_type().unwrap();
        let target = dst.join(entry.file_name());
        if ft.is_dir() {
            copy_dir_all(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn v_out3d_ac() {
    let tmp = TempDir::new().unwrap();
    let work_dir = tmp.path().join("work");
    let pkg_dir = tmp.path().join("src_pkg");
    let ac_out = tmp.path().join("ac_out");
    create_scene3d_source_package(&work_dir, &pkg_dir);

    let manifest = build_ac_output(&OutputRequest {
        source_package_dir: pkg_dir.clone(),
        output_root: ac_out.clone(),
        backend: OutputBackend::Ac,
        sdk_identity: SUPPORTED_SDK_VERSION.into(),
        grants: vec!["graphics".into(), "input".into()],
        ac_text_runtime_lib: None,
        rustc_path: None,
        simulate_publish_fault: false,
    })
    .unwrap();

    assert_eq!(manifest.backend, OutputBackend::Ac);
    assert_eq!(manifest.shape, ProductShape::Scene3d);
    assert_eq!(manifest.abi, "ac.mod/1");
    assert_eq!(manifest.entry_module, "scene3d/descriptor.json");
    assert!(find_files_with_ext(&ac_out, "at").is_empty());
    assert!(!manifest.uses_av_fallback);
    assert_clean_output_tree(&ac_out).unwrap();
    assert!(!find_files_with_ext(&ac_out, "dll").is_empty());

    // Delete original source package & project before cold execution.
    fs::remove_dir_all(&work_dir).unwrap();
    fs::remove_dir_all(&pkg_dir).unwrap();

    let mut runner = Scene3dColdRunner::open_ac(&ac_out).unwrap();
    assert_eq!(runner.backend(), "ac");
    assert!(runner.module_sha256().is_some());

    let png0 = runner.capture_png("ac-cold-0").unwrap();
    runner.send("Sunset").unwrap();
    runner.advance(0.25).unwrap();
    let png1 = runner.capture_png("ac-cold-1").unwrap();
    let (_, max_diff) = compare_png(&png0, &png1).unwrap();
    assert!(
        max_diff > 0,
        "AC Scene3d Sunset + advance must visibly change rendered frame"
    );
    runner.close().unwrap();
}

#[test]
fn v_out3d_a2r() {
    let tmp = TempDir::new().unwrap();
    let work_dir = tmp.path().join("work");
    let pkg_dir = tmp.path().join("src_pkg");
    let a2r_out = tmp.path().join("a2r_out");
    create_scene3d_source_package(&work_dir, &pkg_dir);

    let manifest = build_a2r_output(&OutputRequest {
        source_package_dir: pkg_dir.clone(),
        output_root: a2r_out.clone(),
        backend: OutputBackend::A2r,
        sdk_identity: SUPPORTED_SDK_VERSION.into(),
        grants: vec!["graphics".into(), "input".into()],
        ac_text_runtime_lib: None,
        rustc_path: None,
        simulate_publish_fault: false,
    })
    .unwrap();

    assert_eq!(manifest.backend, OutputBackend::A2r);
    assert_eq!(manifest.shape, ProductShape::Scene3d);
    assert_eq!(manifest.abi, "a2r.mod/1");
    assert_eq!(manifest.entry_module, "scene3d/descriptor.json");
    assert!(find_files_with_ext(&a2r_out, "at").is_empty());
    assert!(!manifest.uses_av_fallback);
    assert_clean_output_tree(&a2r_out).unwrap();
    assert!(find_files_with_ext(&a2r_out, "rs").is_empty());
    assert!(!find_files_with_ext(&a2r_out, "dll").is_empty());

    // Delete original source package & project before cold execution.
    fs::remove_dir_all(&work_dir).unwrap();
    fs::remove_dir_all(&pkg_dir).unwrap();

    let mut runner = Scene3dColdRunner::open_a2r(&a2r_out).unwrap();
    assert_eq!(runner.backend(), "a2r");
    assert!(runner.module_sha256().is_some());

    let png0 = runner.capture_png("a2r-cold-0").unwrap();
    runner.send("Sunset").unwrap();
    runner.advance(0.25).unwrap();
    let png1 = runner.capture_png("a2r-cold-1").unwrap();
    let (_, max_diff) = compare_png(&png0, &png1).unwrap();
    assert!(
        max_diff > 0,
        "A2R Scene3d Sunset + advance must visibly change rendered frame"
    );
    runner.close().unwrap();
}

#[test]
fn v_out3d_three_parity() {
    let tmp = TempDir::new().unwrap();
    let work_dir = tmp.path().join("work");
    let pkg_dir = tmp.path().join("src_pkg");
    let ac_out = tmp.path().join("ac_out");
    let a2r_out = tmp.path().join("a2r_out");
    create_scene3d_source_package(&work_dir, &pkg_dir);

    build_ac_output(&OutputRequest {
        source_package_dir: pkg_dir.clone(),
        output_root: ac_out.clone(),
        backend: OutputBackend::Ac,
        sdk_identity: SUPPORTED_SDK_VERSION.into(),
        grants: vec!["graphics".into(), "input".into()],
        ac_text_runtime_lib: None,
        rustc_path: None,
        simulate_publish_fault: false,
    })
    .unwrap();

    build_a2r_output(&OutputRequest {
        source_package_dir: pkg_dir.clone(),
        output_root: a2r_out.clone(),
        backend: OutputBackend::A2r,
        sdk_identity: SUPPORTED_SDK_VERSION.into(),
        grants: vec!["graphics".into(), "input".into()],
        ac_text_runtime_lib: None,
        rustc_path: None,
        simulate_publish_fault: false,
    })
    .unwrap();

    let report =
        verify_scene3d_three_backend_parity(&pkg_dir, &ac_out, &a2r_out, &["Sunset"], 0.25, 1)
            .unwrap();

    assert_eq!(report.format, THREE_BACKEND_RECEIPT_FORMAT);
    assert!(report.initial_av_vs_ac_max_diff <= 1);
    assert!(report.initial_av_vs_a2r_max_diff <= 1);
    assert!(report.post_event_av_vs_ac_max_diff <= 1);
    assert!(report.post_event_av_vs_a2r_max_diff <= 1);
    assert!(report.initial_vs_post_event_diff > 0);
    assert_eq!(report.records.len(), 3);
    assert!(report.records.iter().all(|r| !r.uses_av_fallback));
    println!(
        "3D PARITY RECEIPT: init(ac={}, a2r={}) post(ac={}, a2r={}) delta={}",
        report.initial_av_vs_ac_max_diff,
        report.initial_av_vs_a2r_max_diff,
        report.post_event_av_vs_ac_max_diff,
        report.post_event_av_vs_a2r_max_diff,
        report.initial_vs_post_event_diff
    );
}

#[test]
fn v_telemetry_report() {
    let tmp = TempDir::new().unwrap();
    let device = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let mut collector = TelemetryCollector::new();

    // 1. App (`widget App`) creation + first interaction loop timing
    {
        let t0 = Instant::now();
        let counter_fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("plan001")
            .join("counter");
        let app_dir = tmp.path().join("app_proj");
        copy_dir_all(&counter_fixture, &app_dir);
        let proj = ForgeProject::open(&app_dir).unwrap();
        let first_interactive_ms = t0.elapsed().as_millis() as u64;

        let mut sess = PreviewSession::start(
            PreviewRequest {
                project_id: proj.revision.project_id.clone(),
                revision_seq: proj.revision.seq,
                candidate_files: proj.source_files.clone(),
                candidate_assets: proj.asset_files.clone(),
                viewport: ViewportTransform::default(),
                grants: PreviewGrants::default_minimal(),
            },
            None,
        )
        .unwrap();
        let first_scene_ms = t0.elapsed().as_millis() as u64;

        let _ = sess.dispatch_event("Inc", &[]).unwrap();
        let playable_loop_ms = t0.elapsed().as_millis() as u64;

        collector.record_sample(TelemetrySample::from_measurements(
            "WidgetApp",
            &device,
            "local-counter-widget",
            "offline-local",
            "warm",
            first_interactive_ms,
            first_scene_ms,
            playable_loop_ms,
            None,
        ));
    }

    // 2. 2D Topdown creation + open timing
    {
        let t0 = Instant::now();
        let td_fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("plan003")
            .join("topdown-2d");
        let td_dir = tmp.path().join("td_proj");
        copy_dir_all(&td_fixture, &td_dir);
        let proj = ForgeProject::open(&td_dir).unwrap();
        let first_interactive_ms = t0.elapsed().as_millis() as u64;
        let _src_count = proj.source_files.len();
        let first_scene_ms = t0.elapsed().as_millis() as u64;
        let pkg_dir = tmp.path().join("td_pkg");
        let mut td_licenses = BTreeMap::new();
        for rel in proj.asset_files.keys() {
            td_licenses.insert(
                rel.clone(),
                ("CC0-1.0".to_string(), "PLAN-003 fixture".to_string()),
            );
        }
        let td_caps = vec!["graphics".to_string(), "input".to_string()];
        export_source_package(&proj, &td_licenses, &td_caps, &pkg_dir).unwrap();
        let playable_loop_ms = t0.elapsed().as_millis() as u64;

        collector.record_sample(TelemetrySample::from_measurements(
            "Topdown2d",
            &device,
            "local-topdown-2d",
            "offline-local",
            "cold",
            first_interactive_ms,
            first_scene_ms,
            playable_loop_ms,
            None,
        ));
    }

    // 3. 3D Native (`view-3d`) open + GPU render + pickable loop timing
    {
        let t0 = Instant::now();
        let work_dir = tmp.path().join("s3d_proj");
        fs::create_dir_all(work_dir.join("src")).unwrap();
        fs::write(
            work_dir.join("pac.at"),
            "name: \"telemetry-3d\"\nversion: \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(
            work_dir.join("src").join("main.at"),
            SCENE3D_DUAL_BEACON_SRC,
        )
        .unwrap();
        let proj = ForgeProject::open(&work_dir).unwrap();
        let first_interactive_ms = t0.elapsed().as_millis() as u64;

        let mut v3d = View3dGpuSession::open_project(
            &proj.source_files,
            Some(&proj.source_index),
            proj.revision.seq,
            160,
            120,
            None,
        )
        .unwrap();
        let _cap0 = v3d.render_frame_png().unwrap();
        let first_scene_ms = t0.elapsed().as_millis() as u64;
        let _pick = v3d
            .pick_at_logical_point(40.0, 60.0, proj.revision.seq, &[])
            .unwrap();
        let playable_loop_ms = t0.elapsed().as_millis() as u64;

        collector.record_sample(TelemetrySample::from_measurements(
            "Scene3d",
            &device,
            "local-view3d-gpu",
            "offline-local",
            "cold",
            first_interactive_ms,
            first_scene_ms,
            playable_loop_ms,
            None,
        ));
    }

    // 4. Injected failure sample: must never count as passing even if durations are small.
    collector.record_sample(TelemetrySample::from_measurements(
        "Scene3d",
        &device,
        "remote-https-timeout-sim",
        "live-https",
        "cold",
        120,
        450,
        900,
        Some("simulated upstream timeout during generation".into()),
    ));

    let report_path = tmp.path().join("telemetry-report.json");
    let report = collector.write_report(&report_path).unwrap();
    assert_eq!(report.format, "forge.telemetry/1");
    assert_eq!(report.sample_count, 4);
    assert_eq!(report.passed_count, 3);
    assert_eq!(report.failed_count, 1);
    assert_eq!(report.samples[0].target_bands_ms, TargetBandsMs::default());
    assert!(!report.samples[3].meets_target_bands);
    assert!(report.samples[3]
        .failure_reason
        .as_deref()
        .is_some_and(|r| r.contains("timeout")));
    assert!(report_path.is_file());
    println!(
        "TELEMETRY REPORT SUMMARY: {}",
        serde_json::to_string_pretty(&report).unwrap()
    );
}
