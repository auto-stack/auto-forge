use agp::host::iced_surface::SurfaceUi;
use forge_agent::{CancelToken, ProviderReply};
use forge_app::PrototypeKind;
use forge_runtime::{
    Atmosphere3dPreset, ForgeFxLightingDoc, ForgeGameplay3dDoc, Fx2dPresetKind, DEFAULT_FX_DOC_REL,
    DEFAULT_GAMEPLAY3D_REL,
};
use forge_studio::launcher::{prepare_launcher_prototype, LauncherCommand, LauncherMsg};
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::{
    load_settings, LauncherSettings, StudioCliArgs, StudioCompositor, StudioRuntime,
    StudioScriptAction, StudioShell,
};
use iced_wgpu::core::widget::Id;
use iced_wgpu::core::{mouse, Event};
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
    // Product content may start below the first 30 rows without a toolbar.
    let variance = img.pixels().step_by(17).filter(|p| p.0 != first).count();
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
fn launcher_cancel_preserves_effective_provider_until_save() {
    spawn_8mb(|| {
        let home = TempDir::new().unwrap();
        let mut shell = StudioShell::open_from_args(&default_cli_args(home.path().into())).unwrap();
        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let click = |comp: &mut StudioCompositor, shell: &mut StudioShell, id: &'static str| {
            comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
            let bounds = comp
                .studio_surface
                .widget_bounds(&shell.launcher_ui, Id::from(id))
                .unwrap();
            comp.render_launcher_frame(
                &mut shell.launcher_ui,
                &[
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                    Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                ],
                mouse::Cursor::Available(bounds.center()),
            );
            shell.process_pending_commands(comp);
        };
        // Only select the provider. Never send a prompt or invoke its network transport.
        let check = |shell: &StudioShell, enabled| {
            let ui = &shell.launcher_ui;
            assert!(!ui.show_settings);
            assert_eq!(ui.prefer_remote_provider, enabled);
            assert_eq!(
                ui.prefer_remote_provider,
                shell.settings.prefer_remote_provider
            );
            assert_eq!(ui.model, shell.settings.model);
            assert_eq!(ui.base_url, shell.settings.base_url);
            assert_eq!(ui.api_key_env, shell.settings.api_key_env);
            assert_eq!(load_settings(home.path()), shell.settings);
            let prepared = prepare_launcher_prototype(ui, &shell.settings, None).unwrap();
            assert_eq!(
                prepared.provider.name(),
                if enabled && ui.remote_available {
                    "real-http-openai-sse"
                } else {
                    "offline-starter-agent"
                }
            );
        };
        click(&mut comp, &mut shell, "launcher-settings-toggle");
        shell.launcher_ui.update(LauncherMsg::BaseUrlChanged(
            " https://example.invalid/v1 ".into(),
        ));
        shell
            .launcher_ui
            .update(LauncherMsg::ModelChanged(" test-model ".into()));
        shell
            .launcher_ui
            .update(LauncherMsg::ApiKeyEnvChanged(" CARGO_PKG_NAME ".into()));
        click(&mut comp, &mut shell, "settings-prefer-remote");
        click(&mut comp, &mut shell, "settings-save");
        check(&shell, true);
        assert_eq!(shell.launcher_ui.model, "test-model");

        click(&mut comp, &mut shell, "launcher-settings-toggle");
        shell.launcher_ui.update(LauncherMsg::BaseUrlChanged(
            "https://unsaved.invalid".into(),
        ));
        shell
            .launcher_ui
            .update(LauncherMsg::ModelChanged("unsaved".into()));
        shell
            .launcher_ui
            .update(LauncherMsg::ApiKeyEnvChanged("UNSAVED".into()));
        shell
            .launcher_ui
            .update(LauncherMsg::ProjectNameChanged("unsaved".into()));
        click(&mut comp, &mut shell, "settings-prefer-remote");
        assert!(!shell.launcher_ui.prefer_remote_provider);
        click(&mut comp, &mut shell, "launcher-settings-close");
        check(&shell, true);
        assert!(shell.launcher_ui.project_name.is_empty());

        click(&mut comp, &mut shell, "launcher-settings-toggle");
        click(&mut comp, &mut shell, "settings-prefer-remote");
        click(&mut comp, &mut shell, "settings-save");
        check(&shell, false);
        for close in [
            LauncherMsg::CloseModals,
            LauncherMsg::ToggleSettings,
            LauncherMsg::ToggleProjects,
        ] {
            shell.launcher_ui.update(LauncherMsg::ToggleSettings);
            shell.launcher_ui.update(LauncherMsg::TogglePreferRemote);
            shell.launcher_ui.update(close);
            check(&shell, false);
        }
    });
}

#[test]
fn offline_weather_preserves_template_lights_and_beacon_position() {
    let home = TempDir::new().unwrap();
    let mut shell = StudioShell::open_from_args(&default_cli_args(home.path().into())).unwrap();
    for (kind, prompt, path) in [
        (PrototypeKind::Game2D, "雨", DEFAULT_FX_DOC_REL),
        (PrototypeKind::Game3D, "夜", DEFAULT_GAMEPLAY3D_REL),
    ] {
        shell.launcher_ui.update(LauncherMsg::SelectKind(kind));
        shell
            .launcher_ui
            .update(LauncherMsg::PromptChanged(prompt.into()));
        let launch = prepare_launcher_prototype(&shell.launcher_ui, &shell.settings, None).unwrap();
        assert_eq!(launch.provider.name(), "offline-starter-agent");
        let cancel = CancelToken::new();
        let prep = shell
            .prototype_coordinator
            .prepare_prototype_async(&launch.req, &cancel)
            .unwrap();
        let ProviderReply::Proposed(proposal) = launch
            .provider
            .propose(
                &launch.req.request_id,
                &prep.ctx,
                &prep.prompt_for_model,
                &cancel,
                &mut |_| {},
            )
            .unwrap()
        else {
            panic!("no starter proposal");
        };
        let before = &prep.template_assets[path];
        let after = &proposal
            .edits
            .iter()
            .find(|e| e.rel_path == path)
            .unwrap()
            .new_content;
        if kind == PrototypeKind::Game2D {
            let template: ForgeFxLightingDoc = serde_json::from_slice(before).unwrap();
            let fx: ForgeFxLightingDoc = serde_json::from_str(after).unwrap();
            assert!(template.lights.is_empty());
            assert_eq!(fx.lights, template.lights);
            assert_eq!(fx.preset, Fx2dPresetKind::Rain);
        } else {
            let template: ForgeGameplay3dDoc = serde_json::from_slice(before).unwrap();
            let game: ForgeGameplay3dDoc = serde_json::from_str(after).unwrap();
            assert_eq!(
                game.goal_beacon.unwrap().pos,
                template.goal_beacon.unwrap().pos
            );
            assert_eq!(game.atmosphere, Atmosphere3dPreset::Night);
        }
    }
}

#[test]
fn v_launcher_responsive_cards_and_creation() {
    spawn_8mb(|| {
        let mut comp = StudioCompositor::new(1280, 800, 1.0).unwrap();
        let tmp = TempDir::new().unwrap();
        let settings = LauncherSettings::default_for_home(tmp.path());
        let mut ui = forge_studio::LauncherSurfaceUi::new(&settings, &[]);
        let click = [
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ];
        for (width, height) in [(1280, 800), (960, 640), (720, 520)] {
            comp.resize(width, height, 1.0).unwrap();
            comp.render_launcher_frame(&mut ui, &[], mouse::Cursor::Unavailable);
            let mut bounds = |id: &'static str| {
                let r = comp
                    .studio_surface
                    .widget_bounds(&ui, Id::from(id))
                    .unwrap_or_else(|| panic!("missing {id} at {width}×{height}"));
                assert!(
                    r.x >= 0.0
                        && r.y >= 0.0
                        && r.width > 0.0
                        && r.height > 0.0
                        && r.x + r.width <= width as f32
                        && r.y + r.height <= height as f32,
                    "{id} outside {width}×{height}: {r:?}"
                );
                r
            };
            let cards = ["kind-app", "kind-game2d", "kind-game3d"].map(&mut bounds);
            let prompt = bounds("launcher-prompt");
            let create = bounds("launcher-create");
            let projects = bounds("launcher-projects-toggle");
            let settings = bounds("launcher-settings-toggle");
            assert!(projects.x + projects.width < settings.x);
            assert!(settings.y + settings.height < cards[0].y);
            for [left, right] in [[cards[0], cards[1]], [cards[1], cards[2]]] {
                assert!(left.x + left.width < right.x);
                assert!((left.y - right.y).abs() < 1.0);
                assert!((left.width - right.width).abs() <= 1.0);
                assert!((left.height - right.height).abs() <= 1.0);
            }
            assert!(cards[0].width >= 180.0 && cards[0].height >= 130.0);
            assert!(cards[0].y + cards[0].height < prompt.y.min(create.y));
            assert!(prompt.x + prompt.width < create.x);
            assert!((prompt.center_y() - create.center_y()).abs() <= 1.0);
            assert!(create.width >= 90.0 && create.height >= 32.0);
            if std::env::var_os("AUTOFORGE_SAVE_SCREENSHOTS_DIR").is_some() {
                let (png, _, _) = comp.capture_png_and_stats().unwrap();
                save_screenshot_if_requested(&format!("launcher-{width}x{height}.png"), &png);
            }

            // Send real pointer events through the canvas and caption layers.
            for (card, kind) in [
                (cards[1], PrototypeKind::Game2D),
                (cards[2], PrototypeKind::Game3D),
                (cards[0], PrototypeKind::App),
            ] {
                comp.render_launcher_frame(
                    &mut ui,
                    &click,
                    mouse::Cursor::Available(card.center()),
                );
                assert_eq!(ui.selected_kind, kind, "click at {width}×{height}");
            }
            comp.render_launcher_frame(&mut ui, &click, mouse::Cursor::Available(create.center()));
            assert_eq!(
                ui.pending_cmd.take(),
                Some(LauncherCommand::CreatePrototype)
            );
            for (trigger, id, expected) in [
                (settings, "settings-save", LauncherCommand::SaveSettings),
                (
                    projects,
                    "launcher-open-btn",
                    LauncherCommand::OpenExistingProject(PathBuf::new()),
                ),
            ] {
                comp.render_launcher_frame(
                    &mut ui,
                    &click,
                    mouse::Cursor::Available(trigger.center()),
                );
                comp.render_launcher_frame(&mut ui, &[], mouse::Cursor::Unavailable);
                let target = comp
                    .studio_surface
                    .widget_bounds(&ui, Id::from(id))
                    .unwrap();
                assert!(
                    target.x >= 0.
                        && target.x + target.width <= width as f32
                        && target.y >= 0.
                        && target.y + target.height <= height as f32,
                    "{id} outside {width}×{height}: {target:?}"
                );
                comp.render_launcher_frame(
                    &mut ui,
                    &click,
                    mouse::Cursor::Available(target.center()),
                );
                assert_eq!(ui.pending_cmd.take(), Some(expected));
                ui.update(LauncherMsg::CloseModals);
            }
        }
    });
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

        // The default product owns the full frame and consumes no overlay hit area.
        assert!(!rt.overlay_drawn());
        assert!(comp.overlay_occluder_rects(&rt).is_empty());
        assert!(!rt.workbench.open);
        assert!(!rt.overlay_ui.inspector_visible());
        assert!(!rt.product_ui.workbench_open);
        assert!(!rt.product_ui.inspector_visible);
        for hidden_id in [
            "studio-toolkit",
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

        rt.handle_overlay_msg(StudioOverlayMsg::ToggleInspector)
            .unwrap();
        assert!(!rt.overlay_ui.inspector_visible());
        assert!(!rt.overlay_drawn());

        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::SendKey {
                key: "F10".into(),
                ctrl: false,
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        for visible_id in [
            "studio-toolbar",
            "return-home",
            "mode-create",
            "mode-edit",
            "mode-play",
            "workbench-toggle",
            "export-bundle-toggle",
            "studio-settings-toggle",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(visible_id))
                    .is_some(),
                "expected `{visible_id}` after invoking commands"
            );
        }
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-ai-bar"))
            .is_none());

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
        assert!(!rt.overlay_drawn());

        // Ctrl+K must expose the same export entry as F10.
        comp.execute_workspace_script_step(
            3,
            &StudioScriptAction::SendKey {
                key: "k".into(),
                ctrl: true,
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("export-bundle-toggle"))
            .is_some());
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
        assert!(!rt.overlay_drawn());

        // Open and close the global workbench independently of any selection.
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleCommands)
            .unwrap();
        comp.execute_workspace_script_step(
            5,
            &StudioScriptAction::ClickOverlayButton {
                id: "workbench-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-workbench"))
            .is_some());
        assert!(!rt.overlay_ui.inspector_visible());
        comp.execute_workspace_script_step(6, &StudioScriptAction::HostEscape, &mut rt)
            .unwrap();
        assert!(!rt.overlay_drawn());

        // Only the component toolkit exposes properties. A selection alone
        // should not open either of the full authoring panels.
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let button = forge_studio::product_pick::components(&mut comp.product_surface, &rt)
            .into_iter()
            .find(|hit| hit.tag == "button")
            .unwrap();
        comp.route_window_left_click(
            &mut rt,
            [button.bounds.center_x(), button.bounds.center_y()],
            true,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert_eq!(rt.product_events_dispatched, 0);
        assert!(!rt.overlay_ui.inspector_visible());
        for id in ["studio-toolkit", "inspector-toggle"] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(id))
                    .is_some(),
                "missing {id}"
            );
        }
        for id in [
            "studio-toolbar",
            "studio-inspector",
            "studio-workbench",
            "studio-ai-bar",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(id))
                    .is_none(),
                "unexpected {id}"
            );
        }
        comp.execute_workspace_script_step(
            7,
            &StudioScriptAction::ClickOverlayButton {
                id: "inspector-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-inspector"))
            .is_some());
        comp.execute_workspace_script_step(8, &StudioScriptAction::HostEscape, &mut rt)
            .unwrap();
        assert!(rt.session.selection.is_none());
        assert!(!rt.overlay_drawn());
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
            .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-ai-bar"))
            .is_some());
        comp.execute_workspace_script_step(9, &StudioScriptAction::HostEscape, &mut rt)
            .unwrap();
        assert!(!rt.overlay_drawn());
        assert!(comp.overlay_occluder_rects(&rt).is_empty());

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
        assert!(!rt.overlay_drawn());
        comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        let (p4, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("04-studio-minimal-default", &p4);
        save_screenshot_if_requested("04-studio-minimal-default.png", &p4);

        // 5. Studio Settings modal via menu
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleCommands)
            .unwrap();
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
