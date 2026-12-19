use agp::renderer::capture::compare_png_region;
use forge_studio::{SmokeReport, StudioScriptAction};
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn auto_forge_bin() -> &'static str {
    env!("CARGO_BIN_EXE_auto-forge")
}

fn create_sample_project(dir: &Path, project_name: &str, color: &str) {
    fs::create_dir_all(dir.join("src/front")).unwrap();
    fs::write(
        dir.join("pac.at"),
        format!(
            r#"app {project_name} {{
    version: "0.1.0"
}}
"#
        ),
    )
    .unwrap();
    fs::write(
        dir.join("src/front/app.at"),
        format!(
            r#"// Sample Studio Project
widget App {{
    msg {{
        AppendA
    }}

    model {{
        var color str = "{color}"
        var title str = "Studio Notes"
        var hits int = 0
    }}

    view {{
        col {{
            text `${{.title}} [${{.color}}] hits=${{.hits}}`
            button "AppendA" {{ onclick: .AppendA }}
        }}
    }}

    on {{
        .AppendA -> {{
            .hits += 1
        }}
    }}
}}
"#
        ),
    )
    .unwrap();
}

#[test]
fn v_studio_smoke() {
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("notes_proj");
    create_sample_project(&proj_dir, "notes_smoke", "blue");

    let out_png = tmp.path().join("out/smoke.png");
    let report_json = tmp.path().join("out/report.json");

    let output = Command::new(auto_forge_bin())
        .args([
            "--project",
            proj_dir.to_str().unwrap(),
            "--smoke-frames",
            "4",
            "--smoke-out",
            out_png.to_str().unwrap(),
            "--report",
            report_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "auto-forge failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(out_png.is_file(), "smoke PNG must exist on disk");
    assert!(report_json.is_file(), "smoke report JSON must exist");

    let report: SmokeReport =
        serde_json::from_str(&fs::read_to_string(&report_json).unwrap()).unwrap();
    assert!(report.frames_rendered >= 4);
    assert!(!report.overlay_drawn_final);
    assert!(
        report.non_uniform_pixels && report.distinct_rgb_samples > 1,
        "GPU output must not be solid uniform pixels (samples={})",
        report.distinct_rgb_samples
    );
    assert!(!report.composite_png_sha256.is_empty());
    assert!(!report.adapter.name.is_empty());
    assert!(report.portal_upload_bytes > 0);
}

#[test]
fn v_studio_modes() {
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("modes_proj");
    create_sample_project(&proj_dir, "notes_modes", "blue");

    let script_path = tmp.path().join("script.json");
    let out_png = tmp.path().join("modes.png");
    let report_json = tmp.path().join("modes_report.json");

    let script = vec![
        StudioScriptAction::ClickProduct {
            norm_x: 0.25,
            norm_y: 0.45,
            label: None,
            event_name: Some("AppendA".into()),
        },
        StudioScriptAction::ClickOverlayButton {
            id: "mode-edit".into(),
        },
        StudioScriptAction::ClickProduct {
            norm_x: 0.25,
            norm_y: 0.45,
            label: Some("AppendA".into()),
            event_name: None,
        },
        StudioScriptAction::SetSelectedValue {
            value: "amber".into(),
            accept: true,
        },
        StudioScriptAction::ClickOverlayButton {
            id: "mode-play".into(),
        },
        StudioScriptAction::EditProperty {
            module: "app".into(),
            node: "App".into(),
            member: "model.color".into(),
            value: "red".into(),
            accept: true,
        },
        StudioScriptAction::HostEscape,
    ];
    fs::write(&script_path, serde_json::to_string_pretty(&script).unwrap()).unwrap();

    let output = Command::new(auto_forge_bin())
        .args([
            "--project",
            proj_dir.to_str().unwrap(),
            "--smoke-frames",
            "2",
            "--script",
            script_path.to_str().unwrap(),
            "--smoke-out",
            out_png.to_str().unwrap(),
            "--report",
            report_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "modes script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: SmokeReport =
        serde_json::from_str(&fs::read_to_string(&report_json).unwrap()).unwrap();
    assert_eq!(report.actions.len(), 7);

    // Step 0: Create click dispatches product event only.
    assert_eq!(report.actions[0].receiver, "product");
    assert_eq!(
        report.actions[0].product_events_after,
        report.actions[0].product_events_before + 1
    );

    // Step 1-2: Edit button + product pick selects source without triggering product action.
    assert_eq!(report.actions[1].receiver, "studio_overlay");
    assert_eq!(report.actions[1].mode_after, "Edit");
    assert_eq!(report.actions[2].receiver, "studio_overlay");
    assert_eq!(
        report.actions[2].product_events_after,
        report.actions[2].product_events_before
    );
    assert!(report.actions[2]
        .selected_node_after
        .as_deref()
        .is_some_and(|key| key.contains("button[AppendA]")));
    assert!(report.actions[3].error.is_none());
    assert!(fs::read_to_string(proj_dir.join("src/front/app.at"))
        .unwrap()
        .contains("button \"amber\" { onclick: .AppendA }"));

    // Step 4-5: Play mode hides creation overlay & rejects edits.
    assert_eq!(report.actions[4].mode_after, "Play");
    assert!(!report.actions[4].overlay_drawn);
    assert_eq!(report.actions[5].receiver, "rejected");
    assert!(report.actions[5].error.is_some());

    // Step 6: Host Escape returns to the clean product in Create mode.
    assert_eq!(report.actions[6].mode_after, "Create");
    assert!(!report.actions[6].overlay_drawn);
    assert!(!report.overlay_drawn_final);
}

#[test]
fn v_studio_edit_gpu() {
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("edit_gpu_proj");
    create_sample_project(&proj_dir, "edit_gpu", "blue");

    let before_png = tmp.path().join("before.png");
    let after_png = tmp.path().join("after.png");
    let script_path = tmp.path().join("edit_script.json");
    let report_json = tmp.path().join("edit_report.json");

    let script = vec![
        StudioScriptAction::CapturePng {
            path: before_png.clone(),
        },
        StudioScriptAction::ClickOverlayButton {
            id: "mode-edit".into(),
        },
        StudioScriptAction::EditProperty {
            module: "app".into(),
            node: "App".into(),
            member: "model.color".into(),
            value: "amber".into(),
            accept: true,
        },
        StudioScriptAction::CapturePng {
            path: after_png.clone(),
        },
    ];
    fs::write(&script_path, serde_json::to_string_pretty(&script).unwrap()).unwrap();

    let output = Command::new(auto_forge_bin())
        .args([
            "--project",
            proj_dir.to_str().unwrap(),
            "--smoke-frames",
            "2",
            "--script",
            script_path.to_str().unwrap(),
            "--report",
            report_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "edit gpu script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let before_bytes = fs::read(&before_png).unwrap();
    let after_bytes = fs::read(&after_png).unwrap();
    // The edited label occupies less than one percent of the full canvas.
    // Compare the 99th percentile within the title row where its color token appears.
    let (mean_diff, p99_diff) =
        compare_png_region(&before_bytes, &after_bytes, [0, 0, 220, 22]).unwrap();
    assert!(
        mean_diff > 0.0 && p99_diff > 0,
        "GPU PNG must reflect real visual delta across accepted edit (mean={mean_diff}, p99={p99_diff})"
    );

    let report: SmokeReport =
        serde_json::from_str(&fs::read_to_string(&report_json).unwrap()).unwrap();
    assert_ne!(report.actions[0].png_sha256, report.actions[3].png_sha256);
    assert_ne!(report.final_revision, "r1");

    // Reopen from disk confirms persisted accepted source.
    let disk_src = fs::read_to_string(proj_dir.join("src/front/app.at")).unwrap();
    assert!(disk_src.contains("\"amber\""));
}

#[test]
fn v_studio_fail_close() {
    let tmp = TempDir::new().unwrap();
    let missing_proj = tmp.path().join("does_not_exist_project");
    let guard_file = tmp.path().join("untouched.txt");
    fs::write(&guard_file, "keep-me").unwrap();

    let output = Command::new(auto_forge_bin())
        .args([
            "--project",
            missing_proj.to_str().unwrap(),
            "--smoke-frames",
            "2",
        ])
        .output()
        .unwrap();

    assert!(
        !output.status.success(),
        "invalid project directory must exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.trim().is_empty(),
        "expected clear diagnostic on stderr"
    );
    assert!(!missing_proj.exists(), "must not create bogus project dir");
    assert_eq!(fs::read_to_string(&guard_file).unwrap(), "keep-me");
}

#[test]
fn v_studio_view3d_smoke() {
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("view3d_proj");
    fs::create_dir_all(proj_dir.join("src")).unwrap();
    fs::write(
        proj_dir.join("src/main.at"),
        r#"node DuskIsland {
    view-3d {
        camera3d cam {
            eye: (0.0, 4.2, 11.5)
            target: (0.0, 1.0, 0.0)
            fov: 48.0
        }
        directionalLight sun {
            direction: (0.45, 0.45, 0.65)
            color: (1.0, 0.78, 0.48)
            energy: 1.7
        }
        primitive3d ground {
            kind: "box"
            width: 10.0
            height: 0.4
            depth: 10.0
            position: (0.0, -0.2, 0.0)
            scale: (1.0, 1.0, 1.0)
            color: (0.18, 0.28, 0.24)
            pickable: false
        }
        primitive3d lighthouse_a {
            kind: "cylinder"
            radius_top: 0.45
            radius_bottom: 0.65
            height: 1.0
            position: (-2.2, 1.0, 0.0)
            scale: (1.0, 2.0, 1.0)
            color: (0.90, 0.88, 0.85)
            pickable: true
        }
    }
}
"#,
    )
    .unwrap();

    let out_png = tmp.path().join("view3d.png");
    let report_json = tmp.path().join("view3d_report.json");
    let output = Command::new(auto_forge_bin())
        .args([
            "--project",
            proj_dir.to_str().unwrap(),
            "--smoke-frames",
            "3",
            "--smoke-out",
            out_png.to_str().unwrap(),
            "--report",
            report_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "auto-forge view-3d smoke failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(out_png.is_file());
    let report: SmokeReport =
        serde_json::from_str(&fs::read_to_string(&report_json).unwrap()).unwrap();
    assert!(report.frames_rendered >= 3);
    assert!(report.non_uniform_pixels);
}
