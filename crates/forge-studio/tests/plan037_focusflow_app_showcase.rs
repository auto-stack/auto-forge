use agp::host::iced_surface::SurfaceUi;
use forge_agent::protocol::{Proposal, ProposalFilePatch};
use forge_agent::{ProviderReply, ReplayProvider, ReplayStep};
use forge_app::PrototypeKind;
use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleManifest,
    StandaloneBundleRequest,
};
use forge_project::{
    export_source_package, verify_source_package, FileEditKind, SUPPORTED_SDK_VERSION,
};
use forge_runtime::{AppDataStore, ProjectProfileKind, DEFAULT_APP_DATA_REL};
use forge_studio::launcher::LauncherMsg;
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::{
    StudioCliArgs, StudioCompositor, StudioRuntime, StudioScriptAction, StudioShell,
};
use iced_wgpu::core::mouse;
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

fn launcher_args(home: PathBuf) -> StudioCliArgs {
    StudioCliArgs {
        project: None,
        home: Some(home),
        smoke_frames: None,
        smoke_out: None,
        report: None,
        script: None,
        replay_provider: None,
        width: 1280,
        height: 720,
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
            ("MIT".to_string(), "focusflow-showcase".to_string()),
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
fn v_app_data_timers_search_and_tag_ergonomics() {
    let tmp = TempDir::new().unwrap();
    let data_path = tmp.path().join("app_data.json");
    let mut store = AppDataStore::default();
    let mut drafts = BTreeMap::new();

    assert!(store.dispatch_action("@timer:start:pomodoro:180", &mut drafts));
    assert!(store.has_running_timers());
    assert!(store.tick_timers(60.0).is_empty());
    assert_eq!(store.timer_mmss("pomodoro"), "02:00");
    assert_eq!(store.tick_timers(125.0), vec!["pomodoro"]);
    assert!(!store.has_running_timers());
    assert_eq!(store.timers["pomodoro"].completed_count, 1);
    assert_eq!(store.get_str("sessions_done"), Some("1"));

    assert!(store.dispatch_action("@kv:inc:sessions_done:2", &mut drafts));
    assert_eq!(store.get_str("sessions_done"), Some("3"));

    drafts.insert("new_task".into(), "Write weekly review".into());
    store.set_str("new_tag", "Work");
    assert!(store.dispatch_action("@list:add:todos:new_task:new_tag", &mut drafts));
    assert_eq!(store.list_items("todos")[2].tag, "Work");

    store.set_str("search", "weekly");
    assert_eq!(store.filtered_list_items("todos").len(), 1);
    store.set_str("search", "");
    store.set_str("tag_filter", "Work");
    assert_eq!(store.filtered_list_items("todos").len(), 1);

    assert!(store.dispatch_action("@list:cycle_tag:todos:3", &mut drafts));
    assert_ne!(store.list_items("todos")[2].tag, "Work");
    store.save(&data_path).unwrap();

    let reloaded = AppDataStore::load_or_default(&data_path);
    assert_eq!(reloaded.get_str("sessions_done"), Some("3"));
    assert_eq!(reloaded.timers["pomodoro"].completed_count, 1);
    assert_eq!(reloaded.list_items("todos").len(), 3);
}

#[test]
fn v_focusflow_e2e_prompt_studio_export_and_restart_persistence() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("studio_home");

        // 1) One-sentence Chinese Prompt -> Launcher creates FocusFlow App
        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut shell = StudioShell::open_from_args(&launcher_args(home.clone())).unwrap();
        shell
            .launcher_ui
            .update(LauncherMsg::SelectKind(PrototypeKind::App));
        shell.launcher_ui.update(LauncherMsg::PromptChanged(
            "做一个叫 FocusFlow 的番茄钟待办工作台桌面应用，支持25分钟倒计时、关键词搜索与标签筛选"
                .into(),
        ));
        let slug = shell.launcher_ui.sanitized_project_slug();
        assert!(
            slug.contains("focusflow"),
            "expected derived FocusFlow slug, got {slug}"
        );

        shell.launcher_ui.update(LauncherMsg::CreatePrototype);
        shell.process_pending_commands(&mut comp);
        shell.wait_launcher_jobs_for_test(Duration::from_secs(10));
        assert!(shell.launcher_ui.trial.is_some());

        shell.launcher_ui.update(LauncherMsg::TrialInteract);
        shell.process_pending_commands(&mut comp);
        shell.launcher_ui.update(LauncherMsg::TrialAccept);
        shell.process_pending_commands(&mut comp);
        assert!(!shell.is_launcher());

        let proj_dir = home.join("projects").join(&slug);
        assert!(proj_dir.join(DEFAULT_APP_DATA_REL).is_file());
        assert!(proj_dir.join("assets/logo.png").is_file());

        let rt = shell.runtime.as_mut().unwrap();
        assert_eq!(rt.session.live.profile, ProjectProfileKind::UiWidget);

        // 2) AI Bar incremental iteration: customize window title, FocusFlow theme & focus stats summary
        let ff_provider = Arc::new(ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(
            |job_id, ctx, _cancel| {
                let updated_at = r#"// @theme Solarized dark
// FocusFlow — Pomodoro & Task Workbench
widget App {
    msg {
        SyncNow
    }
    model {
        var title str = "FocusFlow — Focus & Tasks"
        var theme str = "Solarized dark"
        var synced int = 1
    }
    on {
        .SyncNow -> { .synced += 1 }
    }
    view {
        col {
            style: "gap-3 p-3"
            row {
                style: "gap-3"
                image "Logo" {
                    src: "assets/logo.png"
                }
                text "FocusFlow · #{todos.done}/#{todos.total} Done (#{todos.pct}) · Sessions #{kv.sessions_done}" {
                    style: "text-lg text-primary"
                }
                progress "Tasks" {
                    bind: "@todos.ratio"
                    min: 0
                    max: 1
                }
            }
            card {
                row {
                    style: "gap-3"
                    text "Pomodoro #{timer.pomodoro.mmss} (#{timer.pomodoro.state}) · Completed #{timer.pomodoro.completed}" {
                        style: "text-lg text-primary"
                    }
                    progress "Focus" {
                        bind: "@timer.pomodoro.ratio"
                        min: 0
                        max: 1
                    }
                    button "Start" {
                        style: "bg-primary text-primary-foreground px-3 py-1 rounded-md"
                        onclick: "@timer:start:pomodoro:1500"
                    }
                    button "Pause" {
                        onclick: "@timer:pause:pomodoro"
                    }
                    button "Reset" {
                        onclick: "@timer:reset:pomodoro:1500"
                    }
                }
            }
            tabs {
                options: "tasks|settings"
                page "Tasks" {
                    id: "tasks"
                    card {
                        row {
                            style: "gap-2"
                            input "Add item..." {
                                bind: "new_task"
                                placeholder: "Add FocusFlow task & press Enter..."
                                on_submit: "@list:add:todos:new_task:new_tag"
                            }
                            select "Tag" {
                                bind: "new_tag"
                                options: "Focus|Work|Study|Personal|UI|App"
                            }
                            button "Add" {
                                style: "bg-primary text-primary-foreground px-3 py-1 rounded-md"
                                onclick: "@list:add:todos:new_task:new_tag"
                            }
                            button "Sync" {
                                onclick: .SyncNow
                            }
                        }
                        row {
                            style: "gap-2"
                            input "Search..." {
                                bind: "search"
                                placeholder: "Search tasks or tags..."
                            }
                            select "Show" {
                                bind: "filter"
                                options: "All|Active|Done"
                            }
                            select "TagFilter" {
                                bind: "tag_filter"
                                options: "All|Focus|Work|Study|Personal|UI|App"
                            }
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
                        text "FocusFlow Preferences" {
                            style: "text-lg text-primary"
                        }
                        checkbox "Compact Layout" {
                            bind: "compact_mode"
                        }
                        switch "Timer Sound Chime" {
                            bind: "notify_enabled"
                        }
                        slider "Font Scale" {
                            bind: "font_scale"
                            min: 12
                            max: 24
                        }
                    }
                }
            }
            text "Tab: #{kv.active_page} · Filter: #{kv.filter} · Tag: #{kv.tag_filter}" {
                style: "text-muted"
            }
        }
    }
}
"#
                .to_string();
                let mut seed = AppDataStore::default();
                seed.set_str("new_tag", "Focus");
                let mut drafts = BTreeMap::new();
                drafts.insert("new_task".into(), "Draft FocusFlow deep-work block".into());
                seed.dispatch_action("@list:add:todos:new_task:new_tag", &mut drafts);
                let seed_json = serde_json::to_string_pretty(&seed).unwrap();
                Ok(ProviderReply::Proposed(Proposal {
                    job_id: job_id.into(),
                    base_revision: ctx.base_revision.clone(),
                    context_hash: ctx.context_hash.clone(),
                    scope: ctx.scope.clone(),
                    edits: vec![
                        ProposalFilePatch {
                            rel_path: "src/front/app.at".into(),
                            kind: FileEditKind::Modify,
                            new_content: updated_at,
                        },
                        ProposalFilePatch {
                            rel_path: DEFAULT_APP_DATA_REL.into(),
                            kind: FileEditKind::Modify,
                            new_content: seed_json,
                        },
                    ],
                    assets: Vec::new(),
                    explanation: "Upgrade FocusFlow title, Pomodoro stats, and tag/search controls"
                        .into(),
                    requested_tools: Vec::new(),
                    requested_grants: Vec::new(),
                }))
            },
        ))]));
        rt.set_provider_override(ff_provider);
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::AiPromptChanged(
            "升级 FocusFlow 标题、番茄专注统计卡片以及按标签与关键词筛选能力".into(),
        ))
        .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::AskAi).unwrap();
        assert!(rt.authoring.scope_modal.is_some());
        rt.handle_overlay_msg(StudioOverlayMsg::ConfirmScope)
            .unwrap();
        rt.wait_background_jobs(Duration::from_secs(10));
        assert!(
            rt.authoring.pending_proposal.is_some(),
            "FocusFlow AI Bar proposal expected; status={}",
            rt.authoring.ai_status
        );
        rt.handle_overlay_msg(StudioOverlayMsg::AcceptAiProposal)
            .unwrap();
        assert_eq!(rt.app_data.list_items("todos").len(), 3);

        run_step(&mut comp, rt, StudioScriptAction::HostEscape);
        assert!(!rt.overlay_drawn());
        comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_edit, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("01_studio_focusflow_workbench", &png_edit, 28);
        save_screenshot_if_requested("01_studio_focusflow_workbench.png", &png_edit);

        // 3) Studio interactive ergonomics: start Pomodoro, advance 600s, add & tag-cycle & search
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::AppAction {
                command: "@timer:start:pomodoro:1500".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::TickAppTimers { secs: 600.0 },
        );
        assert_eq!(rt.app_data.timer_mmss("pomodoro"), "15:00");
        assert!((rt.app_data.timer_ratio("pomodoro") - 0.40).abs() < 0.02);

        run_step(
            &mut comp,
            rt,
            StudioScriptAction::AppAction {
                command: "@kv:set:new_tag=Work".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::AppAction {
                command: "@kv:set:new_task=Prepare Q1 Roadmap".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::AppAction {
                command: "@list:add:todos:new_task:new_tag".into(),
            },
        );
        assert_eq!(rt.app_data.list_items("todos").len(), 4);
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::AppAction {
                command: "@list:cycle_tag:todos:1".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::AppAction {
                command: "@kv:set:search=Roadmap".into(),
            },
        );
        assert_eq!(rt.app_data.filtered_list_items("todos").len(), 1);

        comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_timer_search, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich(
            "02_studio_focusflow_timer_and_search",
            &png_timer_search,
            28,
        );
        save_screenshot_if_requested(
            "02_studio_focusflow_timer_and_search.png",
            &png_timer_search,
        );

        // Reset search & timer cleanly before bundling
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::AppAction {
                command: "@kv:set:search=".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::AppAction {
                command: "@timer:reset:pomodoro:1500".into(),
            },
        );
        let data_disk = proj_dir.join(DEFAULT_APP_DATA_REL);
        rt.app_data.save(&data_disk).unwrap();
        rt.session.project.asset_files.insert(
            DEFAULT_APP_DATA_REL.to_string(),
            fs::read(&data_disk).unwrap(),
        );

        // 4) Export standalone focusflow.exe bundle & verify inherited title/theme/icon/seed data
        let pkg_dir = tmp.path().join("focusflow_pkg");
        let bundle_dir = tmp.path().join("focusflow_bundle");
        let manifest = export_cold_bundle(rt, &pkg_dir, &bundle_dir, &player_exe, "focusflow");
        let ui_meta = manifest
            .ui_presentation
            .as_ref()
            .expect("FocusFlow bundle must carry ui_presentation");
        assert_eq!(
            ui_meta.window_title.as_deref(),
            Some("FocusFlow — Focus & Tasks")
        );
        assert_eq!(ui_meta.icon_path.as_deref(), Some("assets/logo.png"));
        assert!(bundle_dir.join("app_data.json").is_file());
        assert!(bundle_dir.join("assets/logo.png").is_file());

        let exe_path = bundle_dir.join(&manifest.exe_file);
        assert!(exe_path.is_file());

        // 5) Cold Run 1 with external --data-file: add task, finish 120s Pomodoro -> persists
        let persisted_file = tmp.path().join("user_focusflow_data.json");
        let run1_png = tmp.path().join("ff_run1.png");
        let run1_rep = tmp.path().join("ff_run1.json");
        let run1 = Command::new(&exe_path)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--data-file",
                &persisted_file.to_string_lossy(),
                "--app-action",
                "@kv:set:new_tag=Focus",
                "--app-action",
                "@kv:set:new_task=Ship FocusFlow EXE",
                "--app-action",
                "@list:add:todos:new_task:new_tag",
                "--app-action",
                "@timer:start:pomodoro:120",
                "--tick-secs",
                "120",
                "--smoke-frames",
                "4",
                "--smoke-out",
                &run1_png.to_string_lossy(),
                "--report",
                &run1_rep.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .expect("launch focusflow.exe run1");
        assert!(
            run1.status.success(),
            "focusflow run1 failed: {}",
            String::from_utf8_lossy(&run1.stderr)
        );
        let run1_json: Value = serde_json::from_slice(&fs::read(&run1_rep).unwrap()).unwrap();
        let run1_sum = run1_json["app_summary"].as_str().unwrap_or("");
        assert!(
            run1_sum.contains("Sessions 1") && run1_sum.contains("Visible 5/5"),
            "unexpected FocusFlow run1 app_summary: {run1_sum}"
        );
        let persisted_after_run1 = AppDataStore::load_or_default(&persisted_file);
        assert_eq!(persisted_after_run1.list_items("todos").len(), 5);
        assert_eq!(persisted_after_run1.timers["pomodoro"].completed_count, 1);
        assert_eq!(persisted_after_run1.get_str("sessions_done"), Some("1"));
        let run1_bytes = fs::read(&run1_png).unwrap();
        assert_png_rich("03_player_focusflow_cold_run1", &run1_bytes, 24);
        save_screenshot_if_requested("03_player_focusflow_cold_run1.png", &run1_bytes);

        // 6) Cold Run 2 (process restart against SAME persisted.json): verify persisted data + keyword search
        let run2_png = tmp.path().join("ff_run2.png");
        let run2_rep = tmp.path().join("ff_run2.json");
        let run2 = Command::new(&exe_path)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--data-file",
                &persisted_file.to_string_lossy(),
                "--app-action",
                "@kv:set:search=FocusFlow EXE",
                "--smoke-frames",
                "4",
                "--smoke-out",
                &run2_png.to_string_lossy(),
                "--report",
                &run2_rep.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .expect("launch focusflow.exe run2");
        assert!(
            run2.status.success(),
            "focusflow run2 failed: {}",
            String::from_utf8_lossy(&run2.stderr)
        );
        let run2_json: Value = serde_json::from_slice(&fs::read(&run2_rep).unwrap()).unwrap();
        let run2_sum = run2_json["app_summary"].as_str().unwrap_or("");
        assert!(
            run2_sum.contains("Sessions 1") && run2_sum.contains("Visible 1/5"),
            "unexpected FocusFlow run2 persisted/search summary: {run2_sum}"
        );
        let run2_bytes = fs::read(&run2_png).unwrap();
        assert_png_rich("04_player_focusflow_restart_persist", &run2_bytes, 24);
        save_screenshot_if_requested("04_player_focusflow_restart_persist.png", &run2_bytes);

        shell.close();
    });
}
