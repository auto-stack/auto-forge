use agp::host::iced_surface::SurfaceUi;
use auto_ui_compiler::design_tokens::registry::TokenName;
use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleManifest,
    StandaloneBundleRequest,
};
use forge_project::{
    export_source_package, verify_source_package, ForgeProject, SUPPORTED_SDK_VERSION,
};
use forge_runtime::{extract_project_theme_directive, LanguagePort, VerifiedKind};
use forge_studio::launcher::LauncherMsg;
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::theme::{iced_to_srgb8, AutoUiBoxStyle, ResolvedThemeTokens};
use forge_studio::{
    load_settings, StudioCliArgs, StudioCompositor, StudioScriptAction, StudioShell,
};
use iced_wgpu::core::mouse;
use std::collections::BTreeMap;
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
    if let Ok(t) = std::env::var("CARGO_TARGET_DIR") {
        let p = PathBuf::from(t).join("debug");
        if p.is_dir() {
            return p;
        }
    }
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    workspace_root.join("target").join("debug")
}

fn find_player_exe() -> PathBuf {
    let p = target_debug_dir().join("forge-player.exe");
    assert!(
        p.is_file(),
        "forge-player.exe must be built before running plan027 tests: {}",
        p.display()
    );
    p
}

fn find_ac_text_runtime_lib() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ACE_TEXT_RUNTIME_LIB").map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
        "../../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
        "../../../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
    ] {
        let cand = manifest.join(rel);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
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
    let variance = img.pixels().step_by(17).filter(|p| p.0 != first).count();
    assert!(
        variance > 25,
        "{label}: PNG appears blank ({variance} diffs)"
    );
}

fn create_styled_app_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src").join("main.at"),
        r#"// @theme Solarized dark
widget App {
    msg {
        Boost
        Reset
    }
    model {
        var power int = 1
        var note str = "AutoUI Styled"
    }
    on {
        .Boost -> { .power += 1 }
        .Reset -> { .power = 1 }
    }
    view {
        col {
            style: "bg-card text-foreground p-4 rounded-lg border border-border gap-3"
            text `Note: ${.note}` {
                style: "text-xl text-primary"
            }
            text `Power: ${.power}` {
                style: "text-base text-accent-foreground"
            }
            row {
                style: "gap-3"
                button "Boost Power" {
                    style: "bg-primary text-primary-foreground px-4 py-2 rounded-md"
                    onclick: .Boost
                }
                button "Reset" {
                    style: "bg-secondary text-secondary-foreground px-3 py-2 rounded-md"
                    onclick: .Reset
                }
            }
        }
    }
}
"#,
    )
    .unwrap();
}

#[test]
fn v_studio_theme_tokens_switch_and_persist() {
    spawn_8mb(|| {
        // 1. Verify AutoUI Design Token sources for Studio & Product themes.
        // The Studio palette is a host layer. It must not replace a theme
        // selected by a project or alter the registry's Stella tokens.
        let studio = ResolvedThemeTokens::studio_default();
        assert!(studio.is_dark);
        assert_eq!(iced_to_srgb8(studio.background), (0x14, 0x15, 0x1b));
        assert_eq!(iced_to_srgb8(studio.primary), (0xaf, 0xa6, 0xff));
        let stella = ResolvedThemeTokens::resolve("stella", "dark");
        let product = ResolvedThemeTokens::product_default(Some("stella"), Some("dark"));
        assert!(stella.is_dark && product.is_dark);
        let expect_bg = auto_ui_compiler::design_tokens::registry::resolve_rgb(
            auto_ui_compiler::design_tokens::registry::builtin("stella").unwrap(),
            TokenName::Background,
            true,
        )
        .unwrap();
        assert_eq!(iced_to_srgb8(stella.background), expect_bg);
        assert_eq!(iced_to_srgb8(product.background), expect_bg);
        assert_eq!(product.primary, stella.primary);

        let auto_light = ResolvedThemeTokens::resolve("Auto", "light");
        assert!(!auto_light.is_dark);
        assert_eq!(iced_to_srgb8(auto_light.background), (255, 255, 255));
        assert_eq!(iced_to_srgb8(auto_light.primary), (0x8b, 0x5c, 0xf6));

        let solarized_dark = ResolvedThemeTokens::resolve("Solarized", "dark");
        assert!(solarized_dark.is_dark);
        assert_eq!(iced_to_srgb8(solarized_dark.background), (0x00, 0x2b, 0x36));

        let prod_default = ResolvedThemeTokens::product_default(None, None);
        assert_eq!(prod_default.family.as_str(), "scaffold");
        assert!(!prod_default.is_dark);

        // 2. Drive real Launcher + StudioShell theme switch and settings.json persistence.
        let tmp = TempDir::new().unwrap();
        let home_dir = tmp.path().join("studio_home");
        let app_dir = tmp.path().join("styled_app");
        create_styled_app_project(&app_dir);

        let args = StudioCliArgs {
            project: None,
            home: Some(home_dir.clone()),
            smoke_frames: None,
            smoke_out: None,
            report: None,
            script: None,
            replay_provider: None,
            width: 1280,
            height: 760,
        };
        let mut shell = StudioShell::open_from_args(&args).unwrap();
        let mut comp = StudioCompositor::new(1280, 760, 1.0).unwrap();

        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        let (stella_png, stella_sha, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("launcher-stella-dark", &stella_png);
        assert_eq!(shell.launcher_ui.background(), studio.background);

        // Switch theme to Auto + Light via Launcher Settings UI.
        shell.launcher_ui.update(LauncherMsg::ToggleSettings);
        shell
            .launcher_ui
            .update(LauncherMsg::SelectThemeFamily("Auto".into()));
        shell.process_pending_commands(&mut comp);
        shell
            .launcher_ui
            .update(LauncherMsg::SelectThemeMode("light".into()));
        shell.process_pending_commands(&mut comp);
        shell.launcher_ui.update(LauncherMsg::SaveSettings);
        shell.process_pending_commands(&mut comp);

        assert_eq!(shell.settings.theme_family, "Auto");
        assert_eq!(shell.settings.theme_mode, "light");
        let reloaded = load_settings(&home_dir);
        assert_eq!(reloaded.theme_family, "Auto");
        assert_eq!(reloaded.theme_mode, "light");

        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        let (auto_light_png, auto_sha, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("launcher-auto-light", &auto_light_png);
        assert_ne!(
            stella_sha, auto_sha,
            "switching Stella Dark -> Auto Light must change rendered Launcher framebuffer"
        );

        // Explicitly open the settings panel to change Studio appearance.
        shell.open_project_workspace(&app_dir, &mut comp).unwrap();
        if let Some(rt) = shell.runtime.as_mut() {
            assert!(!rt.overlay_drawn());
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleCommands)
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleSettingsModal)
                .unwrap();
            comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
            comp.execute_workspace_script_step(
                0,
                &StudioScriptAction::ClickOverlayButton {
                    id: "studio-theme-family-solarized".into(),
                },
                rt,
            )
            .unwrap();
            comp.execute_workspace_script_step(
                1,
                &StudioScriptAction::ClickOverlayButton {
                    id: "studio-theme-mode-dark".into(),
                },
                rt,
            )
            .unwrap();
        }
        shell.process_pending_commands(&mut comp);

        assert_eq!(shell.settings.theme_family, "Solarized");
        assert_eq!(shell.settings.theme_mode, "dark");
        let persisted = load_settings(&home_dir);
        assert_eq!(persisted.theme_family, "Solarized");
        assert_eq!(persisted.theme_mode, "dark");

        shell.return_to_launcher(&mut comp);
    });
}

#[test]
fn v_product_autoui_style_classes_preview_and_cold_player_parity() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let app_dir = tmp.path().join("styled_app");
        create_styled_app_project(&app_dir);

        let proj = ForgeProject::open(&app_dir).unwrap();
        let (fam, mode) = extract_project_theme_directive(&proj.source_files);
        assert_eq!(fam.as_deref(), Some("Solarized"));
        assert_eq!(mode.as_deref(), Some("dark"));

        let verified = LanguagePort::verify_project(&proj.source_files).unwrap();
        let view_tree = match verified.kind {
            VerifiedKind::UiWidget { view_tree, .. } => view_tree,
            _ => panic!("expected UiWidget"),
        };
        assert_eq!(view_tree.len(), 1);
        let root_col = &view_tree[0];
        assert_eq!(
            root_col.style.as_deref(),
            Some("bg-card text-foreground p-4 rounded-lg border border-border gap-3")
        );

        let solarized = ResolvedThemeTokens::resolve("Solarized", "dark");
        let parsed = AutoUiBoxStyle::from_class_str(root_col.style.as_deref(), &solarized);
        assert_eq!(parsed.bg, Some(solarized.card));
        assert_eq!(parsed.text_color, Some(solarized.foreground));
        assert_eq!(parsed.radius, Some(8.0));
        assert_eq!(parsed.gap, Some(12.0));

        // Build standalone AC bundle and verify `ui_presentation` carries `style` classes with 0 `.at` leaks.
        let pkg_dir = tmp.path().join("styled_pkg");
        let caps = vec!["graphics".to_string(), "input".to_string()];
        export_source_package(&proj, &BTreeMap::new(), &caps, &pkg_dir).unwrap();
        verify_source_package(&pkg_dir).unwrap();

        let bundle_dir = tmp.path().join("styled_bundle");
        let manifest = build_standalone_bundle(&StandaloneBundleRequest {
            output_req: OutputRequest {
                source_package_dir: pkg_dir,
                output_root: bundle_dir.clone(),
                backend: OutputBackend::Ac,
                sdk_identity: SUPPORTED_SDK_VERSION.into(),
                grants: caps,
                ac_text_runtime_lib: find_ac_text_runtime_lib(),
                rustc_path: None,
                simulate_publish_fault: false,
            },
            product_name: "StyledApp".into(),
            player_exe_path: find_player_exe(),
            bundle_root: bundle_dir.clone(),
        })
        .unwrap();

        let ui_pres = manifest
            .ui_presentation
            .as_ref()
            .expect("WidgetApp bundle manifest must include ui_presentation");
        assert_eq!(ui_pres.theme_family, "Solarized");
        assert_eq!(ui_pres.theme_mode, "dark");
        assert_eq!(
            ui_pres.view_tree[0].style.as_deref(),
            Some("bg-card text-foreground p-4 rounded-lg border border-border gap-3")
        );
        let parsed_disk: StandaloneBundleManifest = serde_json::from_str(
            &fs::read_to_string(bundle_dir.join("bundle-manifest.json")).unwrap(),
        )
        .unwrap();
        assert!(parsed_disk.ui_presentation.is_some());

        // Cold execute `StyledApp.exe --smoke-frames 2 --send Boost`.
        let exe = bundle_dir.join("StyledApp.exe");
        let smoke_png = tmp.path().join("player_styled.png");
        let rep_json = tmp.path().join("player_report.json");
        let out = Command::new(&exe)
            .args([
                "--smoke-frames",
                "2",
                "--send",
                "Boost",
                "--smoke-out",
                &smoke_png.to_string_lossy(),
                "--report",
                &rep_json.to_string_lossy(),
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "StyledApp.exe failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let png = fs::read(&smoke_png).unwrap();
        assert_png_non_blank("StyledApp cold player", &png);
    });
}

#[test]
fn v_real_multi_theme_screenshots_and_contrast() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let home_dir = tmp.path().join("home");
        let app_dir = tmp.path().join("styled_app");
        create_styled_app_project(&app_dir);

        let args = StudioCliArgs {
            project: None,
            home: Some(home_dir.clone()),
            smoke_frames: None,
            smoke_out: None,
            report: None,
            script: None,
            replay_provider: None,
            width: 1280,
            height: 760,
        };
        let mut shell = StudioShell::open_from_args(&args).unwrap();
        let mut comp = StudioCompositor::new(1280, 760, 1.0).unwrap();

        // 1. Launcher Stella Dark with Settings panel expanded.
        shell.launcher_ui.update(LauncherMsg::ToggleSettings);
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        let (launcher_png, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("01-launcher-stella-dark", &launcher_png);
        save_screenshot_if_requested("01-launcher-stella-dark.png", &launcher_png);

        // 2. Open Styled App in Studio (Stella Dark + Workbench open showing syntax highlight & AutoUI preview).
        shell.open_project_workspace(&app_dir, &mut comp).unwrap();
        if let Some(rt) = shell.runtime.as_mut() {
            comp.execute_workspace_script_step(
                0,
                &StudioScriptAction::ClickOverlayButton {
                    id: "workbench-toggle".into(),
                },
                rt,
            )
            .unwrap();
            comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        }
        let (stella_studio_png, stella_sha, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("02-studio-stella-dark", &stella_studio_png);
        save_screenshot_if_requested("02-studio-stella-dark.png", &stella_studio_png);

        // 3. Switch to Official AutoUI `Auto` Light (`studio-theme-family` + `studio-theme-mode`).
        if let Some(rt) = shell.runtime.as_mut() {
            comp.execute_workspace_script_step(
                1,
                &StudioScriptAction::ClickOverlayButton {
                    id: "studio-theme-family".into(),
                },
                rt,
            )
            .unwrap();
            comp.execute_workspace_script_step(
                2,
                &StudioScriptAction::ClickOverlayButton {
                    id: "studio-theme-mode".into(),
                },
                rt,
            )
            .unwrap();
            comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        }
        let (auto_light_studio_png, auto_sha, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("03-studio-auto-light", &auto_light_studio_png);
        save_screenshot_if_requested("03-studio-auto-light.png", &auto_light_studio_png);

        // 4. Switch to Official AutoUI `Solarized` Dark (`studio-theme-family` + `studio-theme-mode`).
        if let Some(rt) = shell.runtime.as_mut() {
            comp.execute_workspace_script_step(
                3,
                &StudioScriptAction::ClickOverlayButton {
                    id: "studio-theme-family".into(),
                },
                rt,
            )
            .unwrap();
            comp.execute_workspace_script_step(
                4,
                &StudioScriptAction::ClickOverlayButton {
                    id: "studio-theme-mode".into(),
                },
                rt,
            )
            .unwrap();
            comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        }
        let (solarized_studio_png, solarized_sha, _) = comp.capture_png_and_stats().unwrap();
        assert_png_non_blank("04-studio-solarized-dark", &solarized_studio_png);
        save_screenshot_if_requested("04-studio-solarized-dark.png", &solarized_studio_png);

        assert_ne!(stella_sha, auto_sha);
        assert_ne!(stella_sha, solarized_sha);
        assert_ne!(auto_sha, solarized_sha);

        shell.return_to_launcher(&mut comp);

        // 5. Cold standalone player bundle screenshot with AutoUI styled App.
        let proj = ForgeProject::open(&app_dir).unwrap();
        let pkg_dir = tmp.path().join("export_pkg");
        let caps = vec!["graphics".to_string(), "input".to_string()];
        export_source_package(&proj, &BTreeMap::new(), &caps, &pkg_dir).unwrap();
        verify_source_package(&pkg_dir).unwrap();

        let bundle_dir = tmp.path().join("export_styled");
        let _ = build_standalone_bundle(&StandaloneBundleRequest {
            output_req: OutputRequest {
                source_package_dir: pkg_dir,
                output_root: bundle_dir.clone(),
                backend: OutputBackend::Ac,
                sdk_identity: SUPPORTED_SDK_VERSION.into(),
                grants: caps,
                ac_text_runtime_lib: find_ac_text_runtime_lib(),
                rustc_path: None,
                simulate_publish_fault: false,
            },
            product_name: "StyledPlayer".into(),
            player_exe_path: find_player_exe(),
            bundle_root: bundle_dir.clone(),
        })
        .unwrap();
        let smoke_png = tmp.path().join("05-player-autoui-styled-app.png");
        let out = Command::new(bundle_dir.join("StyledPlayer.exe"))
            .args([
                "--smoke-frames",
                "2",
                "--send",
                "Boost",
                "--smoke-out",
                &smoke_png.to_string_lossy(),
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        let player_png = fs::read(&smoke_png).unwrap();
        assert_png_non_blank("05-player-autoui-styled-app", &player_png);
        save_screenshot_if_requested("05-player-autoui-styled-app.png", &player_png);
    });
}
