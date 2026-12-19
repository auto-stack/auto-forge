use agp::host::iced_surface::SurfaceUi;
use forge_agent::{AgentError, ReplayProvider, ReplayStep};
use forge_app::{InteractionMode, PrototypeKind};
use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleManifest,
    StandaloneBundleRequest,
};
use forge_project::{export_source_package, verify_source_package, SUPPORTED_SDK_VERSION};
use forge_runtime::{Gameplay2dOutcome, ProjectProfileKind};
use forge_studio::launcher::LauncherMsg;
use forge_studio::{
    StudioCliArgs, StudioCompositor, StudioRuntime, StudioScriptAction, StudioShell,
};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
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

fn run_step(comp: &mut StudioCompositor, rt: &mut StudioRuntime, action: StudioScriptAction) {
    comp.execute_workspace_script_step(0, &action, rt).unwrap();
}

fn launcher_args(home: PathBuf, width: u32, height: u32) -> StudioCliArgs {
    StudioCliArgs {
        project: None,
        home: Some(home),
        smoke_frames: None,
        smoke_out: None,
        report: None,
        script: None,
        replay_provider: None,
        width,
        height,
    }
}

fn export_cold_bundle(
    rt: &StudioRuntime,
    pkg_dir: &Path,
    bundle_dir: &Path,
    player_exe: &Path,
    product_name: &str,
) -> StandaloneBundleManifest {
    let mut licenses = BTreeMap::new();
    for rel in rt.session.project.asset_files.keys() {
        licenses.insert(
            rel.clone(),
            ("MIT".to_string(), "plan038-acceptance".to_string()),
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
        product_name: product_name.to_string(),
        player_exe_path: player_exe.to_path_buf(),
        bundle_root: bundle_dir.to_path_buf(),
    })
    .unwrap()
}

#[test]
fn v_launcher_trial_clean_summary_and_offline_retry_guidance() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("中文 启动器");

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut shell = StudioShell::open_from_args(&launcher_args(home, 1280, 720)).unwrap();

        // 1) Clean Trial summary (zero raw `frame_y=0`, `last_node=-1`, `synced=1`, `states={...}`)
        shell
            .launcher_ui
            .update(LauncherMsg::SelectKind(PrototypeKind::Game2D));
        shell.launcher_ui.update(LauncherMsg::PromptChanged(
            "做一个叫 TorchKeep 的地牢寻宝冒险小游戏".into(),
        ));
        shell.launcher_ui.update(LauncherMsg::CreatePrototype);
        shell.process_pending_commands(&mut comp);
        shell.wait_launcher_jobs_for_test(Duration::from_secs(10));

        let trial = shell.launcher_ui.trial.as_ref().expect("trial card ready");
        for bad in ["frame_y=", "last_node=", "synced=", "states={", "r1 ready"] {
            assert!(
                !trial.observation_summary.contains(bad),
                "trial summary leaked debug token `{bad}`: {}",
                trial.observation_summary
            );
        }
        assert!(trial.observation_summary.contains("Theme:"));

        shell.launcher_ui.update(LauncherMsg::TrialInteract);
        shell.process_pending_commands(&mut comp);
        let interacted = shell.launcher_ui.trial.as_ref().unwrap();
        assert_eq!(interacted.interactions, 1);
        assert!(!interacted.observation_summary.contains("entries="));

        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        let (png_trial, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("05_launcher_clean_trial_card", &png_trial, 24);
        save_screenshot_if_requested("05_launcher_clean_trial_card.png", &png_trial);

        // 2) Simulated network/API failure -> inline error guidance + preserved prompt + Retry/Settings
        shell.launcher_ui.update(LauncherMsg::TrialDiscard);
        shell.process_pending_commands(&mut comp);

        let failing_provider = Arc::new(ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(
            |_job_id, _ctx, _cancel| {
                Err(AgentError::ProviderError(
                    "timeout: HTTP 401 unauthorized API key".into(),
                ))
            },
        ))]));
        shell.provider_override = Some(failing_provider);
        shell
            .launcher_ui
            .update(LauncherMsg::SelectKind(PrototypeKind::App));
        let keep_prompt = "做一个保留提示词的 FocusFlow 应用".to_string();
        shell
            .launcher_ui
            .update(LauncherMsg::PromptChanged(keep_prompt.clone()));
        shell.launcher_ui.update(LauncherMsg::CreatePrototype);
        shell.process_pending_commands(&mut comp);
        shell.wait_launcher_jobs_for_test(Duration::from_secs(10));

        assert!(shell.launcher_ui.trial.is_none());
        assert_eq!(shell.launcher_ui.prompt_draft, keep_prompt);
        let msg_lower = shell.launcher_ui.status_message.to_ascii_lowercase();
        assert!(
            msg_lower.contains("settings") && msg_lower.contains("retry"),
            "expected actionable offline/key guidance, got: {}",
            shell.launcher_ui.status_message
        );
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&shell.launcher_ui, Id::from("launcher-error-guidance"))
            .is_some());
        assert!(comp
            .studio_surface
            .widget_bounds(&shell.launcher_ui, Id::from("launcher-error-retry"))
            .is_some());
        assert!(comp
            .studio_surface
            .widget_bounds(&shell.launcher_ui, Id::from("launcher-error-settings"))
            .is_some());

        shell.close();
    });
}

fn create_cjk_template_project(
    comp: &mut StudioCompositor,
    cjk_home: &Path,
    kind: PrototypeKind,
    prompt: &str,
) -> PathBuf {
    let mut shell =
        StudioShell::open_from_args(&launcher_args(cjk_home.to_path_buf(), 1280, 720)).unwrap();
    shell.launcher_ui.update(LauncherMsg::SelectKind(kind));
    shell
        .launcher_ui
        .update(LauncherMsg::PromptChanged(prompt.to_string()));
    let slug = shell.launcher_ui.sanitized_project_slug();
    shell.launcher_ui.update(LauncherMsg::CreatePrototype);
    shell.process_pending_commands(comp);
    shell.wait_launcher_jobs_for_test(Duration::from_secs(15));
    assert!(shell.launcher_ui.trial.is_some());
    shell.launcher_ui.update(LauncherMsg::TrialAccept);
    shell.process_pending_commands(comp);
    assert!(!shell.is_launcher());
    shell.close();
    cjk_home.join("projects").join(slug)
}

#[test]
fn v_windows_cjk_space_paths_shortcuts_multires_and_dual_showcase() {
    spawn_8mb(|| {
        std::env::set_var("AUTOFORGE_NO_EXPLORER", "1");
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let cjk_root = tmp.path().join("中文工程 空间").join("测试 工作区");
        fs::create_dir_all(&cjk_root).unwrap();

        let mut comp = StudioCompositor::new(1024, 700, 1.0).unwrap();

        // === Part A: FocusFlow App in CJK+Space path + Multi-Res + Shortcuts + Export Open Folder ===
        let app_dir = create_cjk_template_project(
            &mut comp,
            &cjk_root,
            PrototypeKind::App,
            "做一个叫 FocusFlow 的番茄钟待办工作台桌面应用",
        );

        let mut app_rt = StudioRuntime::open(&app_dir, 1024, 700).unwrap();
        assert_eq!(app_rt.session.live.profile, ProjectProfileKind::UiWidget);

        // At 1024x700 commands are absent by default and fit when invoked.
        assert!(!app_rt.overlay_drawn());
        run_step(
            &mut comp,
            &mut app_rt,
            StudioScriptAction::SendKey {
                key: "F10".into(),
                ctrl: false,
            },
        );
        comp.render_frame(&mut app_rt, &[], &[], mouse::Cursor::Unavailable);
        for wid in [
            "return-home",
            "mode-create",
            "mode-edit",
            "mode-play",
            "workbench-toggle",
            "command-ai",
            "studio-studios-toggle",
            "export-bundle-toggle",
            "studio-settings-toggle",
        ] {
            let bounds = comp
                .studio_surface
                .widget_bounds(&app_rt.overlay_ui, Id::from(wid))
                .unwrap_or_else(|| panic!("expected `{wid}` visible at 1024x700"));
            assert!(
                bounds.x + bounds.width <= 1024.5,
                "`{wid}` clipped right edge at 1024px: {:?}",
                bounds
            );
        }
        run_step(&mut comp, &mut app_rt, StudioScriptAction::HostEscape);
        comp.render_frame(&mut app_rt, &[], &[], mouse::Cursor::Unavailable);
        let target = forge_studio::product_pick::components(&mut comp.product_surface, &app_rt)
            .into_iter()
            .find(|hit| hit.tag == "button")
            .expect("visible FocusFlow button");
        comp.route_window_left_click(
            &mut app_rt,
            [target.bounds.center_x(), target.bounds.center_y()],
            true,
        )
        .unwrap();
        comp.render_frame(&mut app_rt, &[], &[], mouse::Cursor::Unavailable);
        let props = comp
            .studio_surface
            .widget_bounds(&app_rt.overlay_ui, Id::from("inspector-toggle"))
            .expect("properties on the component toolkit");
        assert!(props.x >= 0.0 && props.x + props.width <= 1024.5);
        assert!(props.y >= 0.0 && props.y + props.height <= 700.5);
        run_step(&mut comp, &mut app_rt, StudioScriptAction::HostEscape);
        assert!(!app_rt.overlay_drawn());
        comp.render_frame(&mut app_rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_1024, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("01_multires_1024x700_focusflow", &png_1024, 24);
        save_screenshot_if_requested("01_multires_1024x700_focusflow.png", &png_1024);

        // Multi-res check 2: 1600x960
        run_step(
            &mut comp,
            &mut app_rt,
            StudioScriptAction::ResizeViewport {
                width: 1600,
                height: 960,
            },
        );
        comp.render_frame(&mut app_rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_1600, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("02_multires_1600x960_focusflow", &png_1600, 24);
        save_screenshot_if_requested("02_multires_1600x960_focusflow.png", &png_1600);

        // Global shortcuts verification on App: Ctrl+S, F5 Play/Stop, Settings Esc close
        run_step(
            &mut comp,
            &mut app_rt,
            StudioScriptAction::SendKey {
                key: "s".into(),
                ctrl: true,
            },
        );
        run_step(
            &mut comp,
            &mut app_rt,
            StudioScriptAction::SendKey {
                key: "F5".into(),
                ctrl: false,
            },
        );
        assert_eq!(app_rt.session.dispatcher.mode, InteractionMode::Play);
        run_step(
            &mut comp,
            &mut app_rt,
            StudioScriptAction::SendKey {
                key: "F5".into(),
                ctrl: false,
            },
        );
        assert_eq!(app_rt.session.dispatcher.mode, InteractionMode::Create);

        // Export Modal: set CJK+space output directory, trigger Build, inspect Open Output Folder & Self-Check
        let app_bundle_dir = cjk_root.join("导出 成品").join("FocusFlow 番茄钟");
        run_step(
            &mut comp,
            &mut app_rt,
            StudioScriptAction::ClickOverlayButton {
                id: "export-bundle-toggle".into(),
            },
        );
        assert!(app_rt.export_modal.open);
        app_rt.export_modal.product_name = "focusflow".into();
        app_rt.export_modal.backend = OutputBackend::Ac;
        app_rt.export_modal.output_dir = app_bundle_dir.to_string_lossy().into_owned();
        app_rt.export_modal.player_exe_override = Some(player_exe.clone());
        app_rt.sync_surfaces();

        run_step(
            &mut comp,
            &mut app_rt,
            StudioScriptAction::ClickOverlayButton {
                id: "export-build-btn".into(),
            },
        );
        app_rt.wait_background_jobs(Duration::from_secs(30));
        assert!(
            app_rt.export_modal.last_built_exe.is_some(),
            "FocusFlow export in CJK+space dir failed: {:?}",
            app_rt.export_modal.last_error
        );
        assert!(app_rt
            .export_modal
            .last_verify_status
            .as_deref()
            .unwrap_or("")
            .contains("Self-check PASS"));

        comp.render_frame(&mut app_rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&app_rt.overlay_ui, Id::from("export-open-dir-btn"))
            .is_some());
        run_step(
            &mut comp,
            &mut app_rt,
            StudioScriptAction::ClickOverlayButton {
                id: "export-open-dir-btn".into(),
            },
        );
        assert_eq!(
            app_rt.export_modal.last_opened_dir.as_deref(),
            Some(app_bundle_dir.as_path())
        );

        // Escape dismisses Export modal
        run_step(
            &mut comp,
            &mut app_rt,
            StudioScriptAction::SendKey {
                key: "Escape".into(),
                ctrl: false,
            },
        );
        assert!(!app_rt.export_modal.open);

        // Cold run focusflow.exe from CJK+space folder with Chinese task
        let ff_exe = app_bundle_dir.join("focusflow.exe");
        assert!(ff_exe.is_file());
        let ff_png = tmp.path().join("cjk_ff.png");
        let ff_rep = tmp.path().join("cjk_ff.json");
        let ff_out = Command::new(&ff_exe)
            .args([
                "--bundle-dir",
                &app_bundle_dir.to_string_lossy(),
                "--app-action",
                "@kv:set:new_tag=Focus",
                "--app-action",
                "@kv:set:new_task=完成中文路径验收测试",
                "--app-action",
                "@list:add:todos:new_task:new_tag",
                "--smoke-frames",
                "4",
                "--smoke-out",
                &ff_png.to_string_lossy(),
                "--report",
                &ff_rep.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .expect("launch focusflow.exe from CJK+space dir");
        assert!(
            ff_out.status.success(),
            "focusflow.exe in CJK+space dir failed: {}",
            String::from_utf8_lossy(&ff_out.stderr)
        );
        let ff_bytes = fs::read(&ff_png).unwrap();
        assert_png_rich("03_cjk_path_focusflow_cold", &ff_bytes, 24);
        save_screenshot_if_requested("03_cjk_path_focusflow_cold.png", &ff_bytes);

        // === Part B: TorchKeep 2D Game in CJK+Space path + F5/F3/Esc + Cold Victory ===
        let mut comp_2d = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let game_dir = create_cjk_template_project(
            &mut comp_2d,
            &cjk_root,
            PrototypeKind::Game2D,
            "做一个叫 TorchKeep 的地牢收集 2D 小游戏",
        );
        let mut game_rt = StudioRuntime::open(&game_dir, 1280, 720).unwrap();
        assert_eq!(game_rt.session.live.profile, ProjectProfileKind::Scene2D);

        // F5 starts Play, F3 toggles debug overlay, Escape exits Play
        run_step(
            &mut comp_2d,
            &mut game_rt,
            StudioScriptAction::SendKey {
                key: "F5".into(),
                ctrl: false,
            },
        );
        assert_eq!(game_rt.session.dispatcher.mode, InteractionMode::Play);
        run_step(
            &mut comp_2d,
            &mut game_rt,
            StudioScriptAction::SendKey {
                key: "F3".into(),
                ctrl: false,
            },
        );
        assert!(game_rt.play_debug.enabled);
        run_step(
            &mut comp_2d,
            &mut game_rt,
            StudioScriptAction::SendKey {
                key: "Escape".into(),
                ctrl: false,
            },
        );
        assert_eq!(game_rt.session.dispatcher.mode, InteractionMode::Create);

        let game_pkg = cjk_root.join("打包 源码").join("TorchKeep 源码");
        let game_bundle = cjk_root.join("导出 成品").join("TorchKeep 地牢");
        let game_manifest =
            export_cold_bundle(&game_rt, &game_pkg, &game_bundle, &player_exe, "torchkeep");
        assert!(game_manifest.gameplay_2d.is_some());
        let tk_exe = game_bundle.join("torchkeep.exe");
        assert!(tk_exe.is_file());

        let tk_verify = Command::new(&tk_exe)
            .args(["--verify", "--bundle-dir", &game_bundle.to_string_lossy()])
            .output()
            .expect("launch torchkeep.exe --verify from CJK+space dir");
        assert!(
            tk_verify.status.success(),
            "torchkeep.exe --verify in CJK+space dir failed: {}",
            String::from_utf8_lossy(&tk_verify.stderr)
        );

        let tk_png = tmp.path().join("cjk_tk_win.png");
        let tk_rep = tmp.path().join("cjk_tk_win.json");
        let tk_win = Command::new(&tk_exe)
            .args([
                "--bundle-dir",
                &game_bundle.to_string_lossy(),
                "--smoke-frames",
                "105",
                "--input-script",
                "0-41:d,42-65:w,66-96:d",
                "--smoke-out",
                &tk_png.to_string_lossy(),
                "--report",
                &tk_rep.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .expect("launch torchkeep.exe victory from CJK+space dir");
        assert!(
            tk_win.status.success(),
            "torchkeep.exe in CJK+space dir failed: {}",
            String::from_utf8_lossy(&tk_win.stderr)
        );
        let tk_json: Value = serde_json::from_slice(&fs::read(&tk_rep).unwrap()).unwrap();
        let tk_sum = tk_json["gameplay_summary"].as_str().unwrap_or("");
        assert!(
            tk_sum.contains("VICTORY") && tk_sum.contains("Score 1000"),
            "unexpected cold TorchKeep summary in CJK dir: {tk_sum}"
        );
        let tk_bytes = fs::read(&tk_png).unwrap();
        assert_png_rich("04_cjk_path_torchkeep_victory", &tk_bytes, 24);
        save_screenshot_if_requested("04_cjk_path_torchkeep_victory.png", &tk_bytes);

        let _ = Gameplay2dOutcome::Victory;
    });
}
