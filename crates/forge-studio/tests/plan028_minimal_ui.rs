use agp::host::iced_surface::SurfaceUi;
use forge_studio::launcher::LauncherMsg;
use forge_studio::{
    load_settings, LauncherSettings, StudioCliArgs, StudioCompositor, StudioRuntime,
    StudioScriptAction, StudioShell,
};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
use std::fs;
use std::path::{Path, PathBuf};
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

fn default_cli_args(home: PathBuf) -> StudioCliArgs {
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

fn save_screenshot_if_requested(name: &str, png: &[u8]) {
    if let Ok(dir) = std::env::var("AUTOFORGE_SAVE_SCREENSHOTS_DIR") {
        let out_dir = PathBuf::from(dir);
        let _ = fs::create_dir_all(&out_dir);
        let _ = fs::write(out_dir.join(name), png);
    }
}

fn assert_png_non_blank(label: &str, png: &[u8]) {
    let img = image::load_from_memory(png)
        .unwrap_or_else(|e| panic!("{label}: invalid PNG: {e}"))
        .to_rgba8();
    assert!(img.width() > 0 && img.height() > 0, "{label}: empty dims");
    let first = img.get_pixel(0, 0).0;
    let variance = img.pixels().take(40_000).filter(|p| p.0 != first).count();
    assert!(
        variance > 25,
        "{label}: PNG appears blank ({variance} diffs)"
    );
}

fn create_app_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src").join("main.at"),
        r#"// @theme Auto light
widget App {
    msg {
        Inc
    }
    model {
        var count int = 0
    }
    on {
        .Inc -> { .count += 1 }
    }
    view {
        col {
            style: "bg-card text-foreground p-4 rounded-lg border border-border gap-3"
            text `Count: ${.count}` {
                style: "text-xl text-primary"
            }
            button "Increment" {
                style: "bg-primary text-primary-foreground px-4 py-2 rounded-md"
                onclick: .Inc
            }
        }
    }
}
"#,
    )
    .unwrap();
}

#[test]
fn v_launcher_minimal_default_and_menu_modals() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("home");
        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut shell = StudioShell::open_from_args(&default_cli_args(home)).unwrap();

        // 1. Default screen: only 3-way selector + prompt + Create + menu buttons.
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        for visible_id in [
            "kind-app",
            "kind-game2d",
            "kind-game3d",
            "launcher-prompt",
            "launcher-create",
            "launcher-projects-toggle",
            "launcher-settings-toggle",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&shell.launcher_ui, Id::from(visible_id))
                    .is_some(),
                "expected `{visible_id}` visible on default Launcher"
            );
        }
        for hidden_id in [
            "launcher-project-name",
            "launcher-open-path",
            "launcher-recents",
            "settings-base-url",
            "settings-model",
            "settings-save",
            "launcher-settings-modal",
            "launcher-projects-modal",
            "recent-0",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&shell.launcher_ui, Id::from(hidden_id))
                    .is_none(),
                "did NOT expect `{hidden_id}` visible on default Launcher"
            );
        }

        // 2. Open Settings modal via menu and dismiss via CloseModals (Escape equivalent).
        shell.launcher_ui.update(LauncherMsg::ToggleSettings);
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        assert!(shell.launcher_ui.show_settings);
        for id in [
            "launcher-settings-modal",
            "launcher-project-name",
            "settings-base-url",
            "settings-save",
            "launcher-settings-close",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&shell.launcher_ui, Id::from(id))
                    .is_some(),
                "expected `{id}` inside Launcher Settings modal"
            );
        }
        shell.launcher_ui.update(LauncherMsg::CloseModals);
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        assert!(!shell.launcher_ui.show_settings);
        assert!(comp
            .studio_surface
            .widget_bounds(&shell.launcher_ui, Id::from("launcher-prompt"))
            .is_some());

        // 3. Open Projects modal via menu and dismiss.
        shell.launcher_ui.update(LauncherMsg::ToggleProjects);
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        assert!(shell.launcher_ui.show_projects);
        for id in [
            "launcher-projects-modal",
            "launcher-open-path",
            "launcher-recents",
            "launcher-projects-close",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&shell.launcher_ui, Id::from(id))
                    .is_some(),
                "expected `{id}` inside Launcher Projects modal"
            );
        }
        shell.launcher_ui.update(LauncherMsg::CloseModals);
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        assert!(!shell.launcher_ui.show_projects);

        // 4. Create project with ONLY kind + prompt (no manual folder name required).
        shell
            .launcher_ui
            .update(LauncherMsg::PromptChanged("Ocean Beacon Notes".into()));
        shell.launcher_ui.update(LauncherMsg::CreatePrototype);
        shell.process_pending_commands(&mut comp);
        shell.wait_launcher_jobs_for_test(Duration::from_secs(60));
        assert!(shell.launcher_ui.trial.is_some());

        shell.launcher_ui.update(LauncherMsg::TrialAccept);
        shell.process_pending_commands(&mut comp);
        let rt = shell.runtime.expect("created project must open in Studio");
        let root_name = rt
            .session
            .project
            .roots
            .root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        assert_eq!(root_name, "ocean_beacon_notes");
        rt.session.close();
    });
}

#[test]
fn v_studio_minimal_default_and_menu_windows() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("home");
        let proj = tmp.path().join("minimal_studio");
        create_app_project(&proj);

        let settings = LauncherSettings::default_for_home(&home);
        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open_with_options(&proj, 1280, 720, settings, None).unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        // Default Studio: Workbench & Inspector closed; Settings & Export modals closed.
        assert!(!rt.workbench.open);
        assert!(!rt.overlay_ui.inspector_visible());
        assert!(!rt.product_ui.workbench_open);
        assert!(!rt.product_ui.inspector_visible);
        for visible_id in [
            "studio-toolbar",
            "studio-ai-bar",
            "return-home",
            "mode-create",
            "mode-edit",
            "mode-play",
            "workbench-toggle",
            "inspector-toggle",
            "export-bundle-toggle",
            "studio-settings-toggle",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(visible_id))
                    .is_some(),
                "expected `{visible_id}` visible in default Studio"
            );
        }
        for hidden_id in [
            "studio-workbench",
            "studio-inspector",
            "studio-settings-modal",
            "studio-export-modal",
            "ai-scope-single",
            "ai-cancel-btn",
            "export-ac",
            "export-a2r",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(hidden_id))
                    .is_none(),
                "did NOT expect `{hidden_id}` visible in default Studio"
            );
        }

        // Open Settings modal from top menu and switch AutoUI theme.
        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::ClickOverlayButton {
                id: "studio-settings-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(rt.overlay_ui.settings_open);
        for id in [
            "studio-settings-modal",
            "studio-theme-family-auto",
            "studio-theme-mode-light",
            "ai-scope-collection",
            "studio-settings-close",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(id))
                    .is_some(),
                "expected `{id}` inside Studio Settings modal"
            );
        }
        comp.execute_workspace_script_step(
            1,
            &StudioScriptAction::ClickOverlayButton {
                id: "studio-theme-family-auto".into(),
            },
            &mut rt,
        )
        .unwrap();
        assert_eq!(rt.settings.theme_family, "Auto");
        comp.execute_workspace_script_step(2, &StudioScriptAction::HostEscape, &mut rt)
            .unwrap();
        assert!(!rt.overlay_ui.settings_open);

        // Open Export modal from menu: quick targets Export AC / A2R now live inside it.
        comp.execute_workspace_script_step(
            3,
            &StudioScriptAction::ClickOverlayButton {
                id: "export-bundle-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("export-ac"))
            .is_some());
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("export-a2r"))
            .is_some());
        comp.execute_workspace_script_step(4, &StudioScriptAction::HostEscape, &mut rt)
            .unwrap();
        assert!(!rt.export_modal.open);

        // Open Tools & Inspector explicitly via menu buttons.
        comp.execute_workspace_script_step(
            5,
            &StudioScriptAction::ClickOverlayButton {
                id: "workbench-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.execute_workspace_script_step(
            6,
            &StudioScriptAction::ClickOverlayButton {
                id: "inspector-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-workbench"))
            .is_some());
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-inspector"))
            .is_some());

        rt.session.close();
    });
}

#[test]
fn v_real_minimal_ui_screenshots() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("home");
        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut shell = StudioShell::open_from_args(&default_cli_args(home.clone())).unwrap();

        // 1. Default minimalist Launcher
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        let (p1, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("01-launcher-minimal-default", &p1);
        save_screenshot_if_requested("01-launcher-minimal-default.png", &p1);

        // 2. Launcher Settings modal via menu
        shell.launcher_ui.update(LauncherMsg::ToggleSettings);
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        let (p2, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("02-launcher-settings-modal", &p2);
        save_screenshot_if_requested("02-launcher-settings-modal.png", &p2);

        // 3. Launcher Projects modal via menu
        shell.launcher_ui.update(LauncherMsg::ToggleProjects);
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        let (p3, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("03-launcher-projects-modal", &p3);
        save_screenshot_if_requested("03-launcher-projects-modal.png", &p3);

        // 4. Default minimalist Studio (create app with only prompt)
        shell.launcher_ui.update(LauncherMsg::CloseModals);
        shell
            .launcher_ui
            .update(LauncherMsg::PromptChanged("Ocean Beacon Notes".into()));
        shell.launcher_ui.update(LauncherMsg::CreatePrototype);
        shell.process_pending_commands(&mut comp);
        shell.wait_launcher_jobs_for_test(Duration::from_secs(60));
        shell.launcher_ui.update(LauncherMsg::TrialAccept);
        shell.process_pending_commands(&mut comp);

        let rt = shell.runtime.as_mut().expect("opened in Studio");
        comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        let (p4, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("04-studio-minimal-default", &p4);
        save_screenshot_if_requested("04-studio-minimal-default.png", &p4);

        // 5. Studio Settings modal via menu
        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::ClickOverlayButton {
                id: "studio-settings-toggle".into(),
            },
            rt,
        )
        .unwrap();
        comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        let (p5, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("05-studio-settings-modal", &p5);
        save_screenshot_if_requested("05-studio-settings-modal.png", &p5);

        let _ = load_settings(&home);
        if let Some(rt) = shell.runtime.take() {
            rt.session.close();
        }
    });
}
