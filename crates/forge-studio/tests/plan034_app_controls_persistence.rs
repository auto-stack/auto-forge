use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleManifest,
    StandaloneBundleRequest,
};
use forge_project::{export_source_package, verify_source_package, SUPPORTED_SDK_VERSION};
use forge_runtime::{AppDataStore, DEFAULT_APP_DATA_REL};
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
use image::{ImageBuffer, Rgba};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

fn spawn_8mb<F: FnOnce() + Send + 'static>(f: F) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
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

fn ensure_player_exe() -> PathBuf {
    let candidate = target_debug_dir().join("forge-player.exe");
    if candidate.is_file() {
        return candidate;
    }
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let status = Command::new("cargo")
        .current_dir(&workspace_root)
        .args(["build", "-p", "forge-player"])
        .status()
        .expect("run cargo build -p forge-player");
    assert!(status.success(), "cargo build -p forge-player failed");
    assert!(candidate.is_file(), "forge-player.exe missing");
    candidate
}

fn assert_png_rich(label: &str, png_bytes: &[u8], min_distinct_rgb: usize) {
    let img = image::load_from_memory(png_bytes)
        .unwrap_or_else(|e| panic!("{label}: invalid PNG: {e}"))
        .to_rgba8();
    let (w, h) = img.dimensions();
    assert!(w >= 320 && h >= 240, "{label}: tiny PNG {w}x{h}");
    let mut colors = HashSet::new();
    for px in img.pixels().step_by(29) {
        colors.insert([px[0], px[1], px[2]]);
    }
    assert!(
        colors.len() >= min_distinct_rgb,
        "{label}: screenshot lacked variety: {} < {}",
        colors.len(),
        min_distinct_rgb
    );
}

fn save_screenshot_if_requested(name: &str, png: &[u8]) {
    if let Ok(dir) = std::env::var("AUTOFORGE_SAVE_SCREENSHOTS_DIR") {
        let out_dir = PathBuf::from(dir);
        let _ = fs::create_dir_all(&out_dir);
        fs::write(out_dir.join(name), png).unwrap();
    }
}

fn create_taskflow_app_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets")).unwrap();

    let mut logo_img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(32, 32);
    for (x, y, px) in logo_img.enumerate_pixels_mut() {
        let dist = ((x as i32 - 16).pow(2) + (y as i32 - 16).pow(2)) as f32;
        if dist < 196.0 {
            *px = Rgba([0x26, 0x8b, 0xd2, 0xff]);
        } else {
            *px = Rgba([0x07, 0x36, 0x42, 0xff]);
        }
    }
    logo_img.save(dir.join("assets/logo.png")).unwrap();

    fs::write(
        dir.join("src/main.at"),
        r#"// @theme Solarized dark
widget TaskFlow {
    msg {
        SyncNow
    }
    model {
        var synced int = 1
    }
    on {
        .SyncNow -> { .synced += 1 }
    }
    view {
        col {
            style: "gap-3 p-2"
            row {
                style: "gap-3"
                image "Logo" {
                    src: "assets/logo.png"
                }
                text "TaskFlow · #{todos.done}/#{todos.total} Done (#{todos.pct}) · Filter: #{kv.filter}" {
                    style: "text-lg text-primary"
                }
                progress "Completion" {
                    bind: "@todos.ratio"
                    min: 0
                    max: 1
                }
            }
            tabs {
                options: "tasks|settings"
                page "Tasks" {
                    id: "tasks"
                    card {
                        row {
                            style: "gap-2"
                            input "Add a task..." {
                                bind: "new_task"
                                placeholder: "Write a task title..."
                            }
                            button "Add Task" {
                                style: "bg-primary text-primary-foreground px-3 py-1 rounded-md"
                                onclick: "@list:add:todos:new_task"
                            }
                            button "Sync" {
                                onclick: .SyncNow
                            }
                        }
                        select "Show" {
                            bind: "filter"
                            options: "All|Active|Done"
                        }
                        scrollable {
                            list {
                                source: "todos"
                            }
                        }
                    }
                }
                page "Settings" {
                    id: "settings"
                    card {
                        text "Workspace Preferences" {
                            style: "text-lg text-primary"
                        }
                        checkbox "Compact Layout" {
                            bind: "compact_mode"
                        }
                        switch "Desktop Notifications" {
                            bind: "notify_enabled"
                        }
                        slider "Font Scale" {
                            bind: "font_scale"
                            min: 12
                            max: 24
                        }
                        text "Compact Mode Active: dense task rows enabled." {
                            when: "compact_mode == true"
                            style: "text-sm text-accent-foreground"
                        }
                    }
                }
            }
        }
    }
}
"#,
    )
    .unwrap();
}

fn run_step(comp: &mut StudioCompositor, rt: &mut StudioRuntime, action: StudioScriptAction) {
    comp.execute_workspace_script_step(0, &action, rt).unwrap();
}

fn export_cold_bundle(
    rt: &StudioRuntime,
    pkg_dir: &Path,
    bundle_dir: &Path,
    player_exe: &Path,
) -> StandaloneBundleManifest {
    let mut licenses = BTreeMap::new();
    for rel in rt.session.project.asset_files.keys() {
        licenses.insert(
            rel.clone(),
            ("CC0-1.0".to_string(), "studio-project".to_string()),
        );
    }
    let grants = vec![
        "graphics".into(),
        "input".into(),
        "age.packages.v1".into(),
        "ac.runtime.text.v1".into(),
    ];
    export_source_package(&rt.session.project, &licenses, &grants, pkg_dir).unwrap();
    verify_source_package(pkg_dir).unwrap();
    let ac_lib = std::env::var_os("ACE_TEXT_RUNTIME_LIB").map(PathBuf::from);
    build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: pkg_dir.to_path_buf(),
            output_root: bundle_dir.to_path_buf(),
            backend: OutputBackend::Ac,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants,
            ac_text_runtime_lib: ac_lib,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "taskflow".to_string(),
        player_exe_path: player_exe.to_path_buf(),
        bundle_root: bundle_dir.to_path_buf(),
    })
    .unwrap()
}

#[test]
fn v_studio_todo_list_tabs_controls_and_persistence() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("taskflow_studio");
        create_taskflow_app_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();

        // Add two tasks dynamically, toggle one done, filter All
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::TypeInput {
                id: "product-input-new_task".into(),
                text: "Implement Wave 4 App Persistence".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::AppAction {
                command: "@list:add:todos:new_task".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::AppAction {
                command: "@list:add:todos:=Package Standalone Binary".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::AppAction {
                command: "@list:toggle:todos:3".into(),
            },
        );
        assert_eq!(rt.app_data.list_items("todos").len(), 4);
        assert_eq!(rt.app_data.completion_counts("todos"), (2, 4));
        assert!(proj.join(DEFAULT_APP_DATA_REL).is_file());

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_tasks, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("studio_todo_tasks_page", &png_tasks, 25);
        save_screenshot_if_requested("01_studio_todo_tasks_page.png", &png_tasks);

        // Switch to Settings tab, toggle compact_mode + font_scale slider
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::AppAction {
                command: "@page:settings".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::AppAction {
                command: "@kv:set:compact_mode=true".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::AppAction {
                command: "@kv:set:font_scale=20".into(),
            },
        );

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_settings, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("studio_todo_settings_page", &png_settings, 25);
        save_screenshot_if_requested("02_studio_todo_settings_page.png", &png_settings);

        // Reload AppDataStore from disk to verify persistence
        let disk_store = AppDataStore::load_or_default(&proj.join(DEFAULT_APP_DATA_REL));
        assert_eq!(disk_store.list_items("todos").len(), 4);
        assert_eq!(disk_store.get_str("active_page"), Some("settings"));
        assert!(disk_store.get_bool("compact_mode", false));
        assert!((disk_store.get_f32("font_scale", 14.0) - 20.0).abs() < 0.01);
    });
}

#[test]
fn v_cold_player_todo_app_crud_restart_persistence_and_screenshots() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("taskflow_cold");
        create_taskflow_app_project(&proj);

        let comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let _ = &comp;
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();
        if let Ok(bytes) = fs::read(proj.join("assets/logo.png")) {
            rt.session
                .project
                .asset_files
                .insert("assets/logo.png".to_string(), bytes);
        }
        rt.app_data.save(&proj.join(DEFAULT_APP_DATA_REL)).unwrap();
        if let Ok(bytes) = fs::read(proj.join(DEFAULT_APP_DATA_REL)) {
            rt.session
                .project
                .asset_files
                .insert(DEFAULT_APP_DATA_REL.to_string(), bytes);
        }

        let pkg_dir = tmp.path().join("pkg");
        let bundle_dir = tmp.path().join("bundle");
        let manifest = export_cold_bundle(&rt, &pkg_dir, &bundle_dir, &player_exe);
        assert!(bundle_dir.join("app_data.json").is_file());
        assert!(bundle_dir.join("assets/logo.png").is_file());

        let pres = manifest.ui_presentation.expect("ui_presentation");
        assert!(!pres.view_tree.is_empty());

        let exe_path = bundle_dir.join(&manifest.exe_file);
        let shared_data = tmp.path().join("persistent_user_data.json");

        // Cold Launch #1: Add a task cleanly, toggle done, capture Tasks page
        let png1 = tmp.path().join("cold_tasks.png");
        let rep1 = tmp.path().join("cold_rep1.json");
        let out1 = Command::new(&exe_path)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--data-file",
                &shared_data.to_string_lossy(),
                "--app-action",
                "@list:add:todos:=Cold Launch Persisted Task",
                "--app-action",
                "@list:toggle:todos:3",
                "--smoke-frames",
                "4",
                "--smoke-out",
                &png1.to_string_lossy(),
                "--report",
                &rep1.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .expect("launch cold taskflow #1");
        assert!(
            out1.status.success(),
            "cold launch 1 failed: {}",
            String::from_utf8_lossy(&out1.stderr)
        );
        let rep1_json: Value = serde_json::from_slice(&fs::read(&rep1).unwrap()).unwrap();
        assert_eq!(rep1_json["passed"], true);
        let b1 = fs::read(&png1).unwrap();
        assert_png_rich("cold_todo_tasks", &b1, 22);
        save_screenshot_if_requested("03_cold_todo_tasks.png", &b1);

        // Cold Launch #2: Separate process reads same --data-file, switches to Settings page
        let png2 = tmp.path().join("cold_settings.png");
        let rep2 = tmp.path().join("cold_rep2.json");
        let out2 = Command::new(&exe_path)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--data-file",
                &shared_data.to_string_lossy(),
                "--app-action",
                "@page:settings",
                "--app-action",
                "@kv:set:compact_mode=true",
                "--app-action",
                "@kv:set:font_scale=22",
                "--smoke-frames",
                "4",
                "--smoke-out",
                &png2.to_string_lossy(),
                "--report",
                &rep2.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .expect("launch cold taskflow #2");
        assert!(
            out2.status.success(),
            "cold launch 2 failed: {}",
            String::from_utf8_lossy(&out2.stderr)
        );
        let rep2_json: Value = serde_json::from_slice(&fs::read(&rep2).unwrap()).unwrap();
        assert_eq!(rep2_json["passed"], true);
        let b2 = fs::read(&png2).unwrap();
        assert_png_rich("cold_todo_settings", &b2, 22);
        save_screenshot_if_requested("04_cold_todo_settings.png", &b2);

        // Verify persisted data survives across cold process restarts
        let persisted = AppDataStore::load_or_default(&shared_data);
        assert!(
            persisted
                .list_items("todos")
                .iter()
                .any(|it| it.title == "Cold Launch Persisted Task" && it.done),
            "persisted list item missing after restart: {:?}",
            persisted.lists
        );
        assert_eq!(persisted.get_str("active_page"), Some("settings"));
        assert!(persisted.get_bool("compact_mode", false));
        assert!((persisted.get_f32("font_scale", 16.0) - 22.0).abs() < 0.01);

        // Verify --verify exits clean too
        let verify = Command::new(&exe_path)
            .args([
                "--verify",
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--data-file",
                &shared_data.to_string_lossy(),
            ])
            .output()
            .expect("cold verify");
        assert!(verify.status.success());
    });
}
