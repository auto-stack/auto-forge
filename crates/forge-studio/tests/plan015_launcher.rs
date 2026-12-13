use forge_studio::{load_settings, recent_store_path, SmokeReport, StudioScriptAction};
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn auto_forge_bin() -> &'static str {
    env!("CARGO_BIN_EXE_auto-forge")
}

fn create_view3d_sample(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("pac.at"),
        "name: \"beacon-3d-switch\"\nversion: \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.at"),
        r#"node SunsetView {
    msg { Pulse }
    model {
        var sun_y float = 0.7
    }
    on {
        .Pulse -> { .sun_y = 0.25 }
    }
    view-3d {
        camera3d cam {
            eye: (0.0, 2.5, 6.5)
            target: (0.0, 0.0, 0.0)
            fov: 45.0
        }
        directionalLight sun {
            direction: (0.4, .sun_y, 0.5)
            color: (1.0, 0.95, 0.88)
            energy: 1.5
        }
        primitive3d beacon {
            kind: "cylinder"
            radius: 0.45
            height: 1.4
            position: (0.0, 0.0, 0.0)
            color: (0.95, 0.65, 0.25)
        }
    }
}
"#,
    )
    .unwrap();
}

fn create_widget_sample(dir: &Path) {
    fs::create_dir_all(dir.join("src/front")).unwrap();
    fs::write(
        dir.join("pac.at"),
        "app counter_switch {\n    version: \"0.1.0\"\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/front/app.at"),
        r#"widget App {
    msg { Inc }
    model {
        var color str = "green"
        var count int = 0
    }
    view {
        col {
            text `Counter=${.count} [${.color}]`
            button "Inc" { onclick: .Inc }
        }
    }
    on {
        .Inc -> { .count += 1 }
    }
}
"#,
    )
    .unwrap();
}

#[test]
fn v_launcher_no_project_smoke() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("studio_home");
    let out_png = tmp.path().join("launcher.png");
    let report_json = tmp.path().join("report.json");

    let output = Command::new(auto_forge_bin())
        .args([
            "--home",
            home.to_str().unwrap(),
            "--smoke-frames",
            "2",
            "--smoke-out",
            out_png.to_str().unwrap(),
            "--report",
            report_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "auto-forge launcher smoke failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(out_png.is_file());
    let report: SmokeReport =
        serde_json::from_str(&fs::read_to_string(&report_json).unwrap()).unwrap();
    assert_eq!(report.final_mode, "Launcher");
    assert!(report.non_uniform_pixels);
    assert!(report.distinct_rgb_samples > 1);
}

#[test]
fn v_launcher_create_app_2d_3d() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let script_path = tmp.path().join("create_three.json");
    let report_json = tmp.path().join("report.json");

    let actions = vec![
        // 1. Create App prototype
        StudioScriptAction::ClickLauncherButton {
            id: "kind-app".into(),
        },
        StudioScriptAction::TypeInput {
            id: "launcher-project-name".into(),
            text: "ocean_notes".into(),
        },
        StudioScriptAction::TypeInput {
            id: "launcher-prompt".into(),
            text: "ocean notes organizer".into(),
        },
        StudioScriptAction::ClickLauncherButton {
            id: "launcher-create".into(),
        },
        StudioScriptAction::ClickLauncherButton {
            id: "launcher-trial-accept".into(),
        },
        StudioScriptAction::ReturnHome,
        // 2. Create Game2D prototype
        StudioScriptAction::ClickLauncherButton {
            id: "kind-game2d".into(),
        },
        StudioScriptAction::TypeInput {
            id: "launcher-project-name".into(),
            text: "green_village".into(),
        },
        StudioScriptAction::TypeInput {
            id: "launcher-prompt".into(),
            text: "forest green village 2d".into(),
        },
        StudioScriptAction::ClickLauncherButton {
            id: "launcher-create".into(),
        },
        StudioScriptAction::ClickLauncherButton {
            id: "launcher-trial-accept".into(),
        },
        StudioScriptAction::ReturnHome,
        // 3. Create Game3D prototype
        StudioScriptAction::ClickLauncherButton {
            id: "kind-game3d".into(),
        },
        StudioScriptAction::TypeInput {
            id: "launcher-project-name".into(),
            text: "amber_beacon".into(),
        },
        StudioScriptAction::TypeInput {
            id: "launcher-prompt".into(),
            text: "amber sunset 3d island".into(),
        },
        StudioScriptAction::ClickLauncherButton {
            id: "launcher-create".into(),
        },
        StudioScriptAction::ClickLauncherButton {
            id: "launcher-trial-accept".into(),
        },
    ];
    fs::write(&script_path, serde_json::to_vec_pretty(&actions).unwrap()).unwrap();

    let out_png = tmp.path().join("final_3d_proto.png");
    let output = Command::new(auto_forge_bin())
        .args([
            "--home",
            home.to_str().unwrap(),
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
        "launcher create 3 kinds failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: SmokeReport =
        serde_json::from_str(&fs::read_to_string(&report_json).unwrap()).unwrap();
    assert_eq!(report.final_mode, "Create");
    assert!(report.non_uniform_pixels);
    for t in &report.actions {
        assert!(
            t.error.is_none(),
            "unexpected error at step {}: {:?}",
            t.step,
            t.error
        );
    }

    let projects_root = home.join("projects");
    assert!(projects_root.join("ocean_notes/src/front/app.at").is_file());
    assert!(projects_root
        .join("green_village/src/front/app.at")
        .is_file());
    assert!(projects_root
        .join("amber_beacon/src/front/app.at")
        .is_file());
}

#[test]
fn v_launcher_recent_switch_release() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let widget_dir = tmp.path().join("widget_proj");
    let view3d_dir = tmp.path().join("view3d_proj");
    create_widget_sample(&widget_dir);
    create_view3d_sample(&view3d_dir);

    // First run opens `view3d_proj` so it enters RecentProjectsStore.
    let out1 = Command::new(auto_forge_bin())
        .args([
            "--home",
            home.to_str().unwrap(),
            "--project",
            view3d_dir.to_str().unwrap(),
            "--smoke-frames",
            "2",
        ])
        .output()
        .unwrap();
    assert!(out1.status.success());

    // Second run starts with `widget_proj`, returns Home -> clicks recent-0 (`view3d_proj`) -> returns Home -> clicks recent-1 (`widget_proj`)!
    let png_3d = tmp.path().join("switched_3d.png");
    let png_widget = tmp.path().join("switched_widget.png");
    let script_path = tmp.path().join("switch_script.json");
    let report_json = tmp.path().join("switch_report.json");
    let actions = vec![
        StudioScriptAction::ClickOverlayButton {
            id: "return-home".into(),
        },
        StudioScriptAction::ClickLauncherButton {
            id: "recent-1".into(),
        },
        StudioScriptAction::CapturePng {
            path: png_3d.clone(),
        },
        StudioScriptAction::ReturnHome,
        StudioScriptAction::ClickLauncherButton {
            id: "recent-1".into(),
        },
        StudioScriptAction::CapturePng {
            path: png_widget.clone(),
        },
    ];
    fs::write(&script_path, serde_json::to_vec_pretty(&actions).unwrap()).unwrap();

    let out2 = Command::new(auto_forge_bin())
        .args([
            "--home",
            home.to_str().unwrap(),
            "--project",
            widget_dir.to_str().unwrap(),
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
        out2.status.success(),
        "switch script failed: stderr={}",
        String::from_utf8_lossy(&out2.stderr)
    );

    assert!(png_3d.is_file());
    assert!(png_widget.is_file());
    assert_ne!(fs::read(&png_3d).unwrap(), fs::read(&png_widget).unwrap());

    let recents_raw = fs::read_to_string(recent_store_path(&home)).unwrap();
    assert!(recents_raw.contains("widget_proj"));
    assert!(recents_raw.contains("view3d_proj"));
}

#[test]
fn v_launcher_settings_isolation() {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home_isolated");
    let script_path = tmp.path().join("settings_script.json");
    let report_json = tmp.path().join("settings_report.json");

    let actions = vec![
        StudioScriptAction::ClickLauncherButton {
            id: "launcher-settings-toggle".into(),
        },
        StudioScriptAction::TypeInput {
            id: "settings-base-url".into(),
            text: "https://example.invalid/v3".into(),
        },
        StudioScriptAction::TypeInput {
            id: "settings-model".into(),
            text: "custom-model-test".into(),
        },
        StudioScriptAction::TypeInput {
            id: "settings-api-key-env".into(),
            text: "MY_CUSTOM_KEY_ENV".into(),
        },
        StudioScriptAction::ClickLauncherButton {
            id: "settings-save".into(),
        },
        StudioScriptAction::TypeInput {
            id: "launcher-project-name".into(),
            text: "clean_proj".into(),
        },
        StudioScriptAction::TypeInput {
            id: "launcher-prompt".into(),
            text: "ocean notes".into(),
        },
        StudioScriptAction::ClickLauncherButton {
            id: "launcher-create".into(),
        },
        StudioScriptAction::ClickLauncherButton {
            id: "launcher-trial-accept".into(),
        },
    ];
    fs::write(&script_path, serde_json::to_vec_pretty(&actions).unwrap()).unwrap();

    let output = Command::new(auto_forge_bin())
        .args([
            "--home",
            home.to_str().unwrap(),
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
        "settings isolation failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );

    let loaded = load_settings(&home);
    assert_eq!(loaded.base_url, "https://example.invalid/v3");
    assert_eq!(loaded.model, "custom-model-test");
    assert_eq!(loaded.api_key_env, "MY_CUSTOM_KEY_ENV");

    // Verify zero settings/URL/model strings leaked into created project files.
    let proj_root = home.join("projects").join("clean_proj");
    let app_at = fs::read_to_string(proj_root.join("src/front/app.at")).unwrap();
    assert!(!app_at.contains("example.invalid"));
    assert!(!app_at.contains("MY_CUSTOM_KEY_ENV"));
    assert!(!proj_root.join("settings.json").exists());
}
