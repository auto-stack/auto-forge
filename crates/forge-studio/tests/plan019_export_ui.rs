use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use tempfile::TempDir;

fn counter_src() -> &'static str {
    r#"widget App {
    msg { AddTwo }

    model {
        var count int = 0
    }

    view {
        col {
            text `Counter: ${.count}`
            button "+2" { onclick: .AddTwo }
            style: "gap-3 p-4"
        }
    }

    on {
        .AddTwo -> { .count += 2 }
    }
}
"#
}

fn unbound_slot_src() -> &'static str {
    r#"widget App {
    msg { EnterGame }

    model {
        var slot_bound bool = false
    }

    view {
        col {
            text "Status: Awaiting first scene"
            button "Enter Game" { onclick: .EnterGame }
        }
    }

    on {
        .EnterGame -> { .slot_bound = false }
    }
}
"#
}

fn forge_player_exe() -> &'static Path {
    static PLAYER_BIN: OnceLock<PathBuf> = OnceLock::new();
    PLAYER_BIN
        .get_or_init(|| {
            if let Some(candidate) = std::env::current_exe()
                .ok()
                .and_then(|p| {
                    p.parent()
                        .and_then(|d| d.parent())
                        .map(|d| d.join("forge-player.exe"))
                })
                .filter(|p| p.is_file())
            {
                return candidate;
            }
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
            assert!(bin.is_file(), "forge-player.exe missing");
            bin
        })
        .as_path()
}

fn assert_png_non_blank(png_path: &Path) {
    let bytes = fs::read(png_path).expect("read smoke PNG");
    assert!(bytes.len() > 64);
    let img = image::load_from_memory(&bytes)
        .expect("decode PNG")
        .to_rgba8();
    let raw = img.as_raw();
    let first = &raw[..4];
    assert!(raw
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px.as_slice() != first));
}

#[test]
fn v_studio_one_click_bundle_ui() {
    let player_bin = forge_player_exe().to_path_buf();

    // Part A: Unbound CreationSlot blocks export in UI with clear diagnostic & zero writes.
    {
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("unbound_proj");
        fs::create_dir_all(proj_dir.join("src")).unwrap();
        fs::write(proj_dir.join("src/main.at"), unbound_slot_src()).unwrap();

        let blocked_out_dir = tmp.path().join("blocked_bundle");
        fs::create_dir_all(&blocked_out_dir).unwrap();

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj_dir, 1280, 720).unwrap();
        rt.export_modal.player_exe_override = Some(player_bin.clone());
        rt.sync_surfaces();

        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::ClickOverlayButton {
                id: "export-bundle-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        assert!(rt.export_modal.open);
        assert!(
            !rt.export_modal.gate_diagnostics.is_empty(),
            "expected unbound CreationSlot pre-export diagnostic"
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-export-modal"))
            .is_some());

        for (step, act) in [
            StudioScriptAction::TypeInput {
                id: "export-dir-input".into(),
                text: blocked_out_dir.to_string_lossy().into_owned(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "export-build-btn".into(),
            },
        ]
        .iter()
        .enumerate()
        {
            comp.execute_workspace_script_step(step + 1, act, &mut rt)
                .unwrap();
        }
        assert!(rt.export_modal.last_error.is_some());
        assert!(rt.export_modal.last_built_exe.is_none());
        assert_eq!(
            fs::read_dir(&blocked_out_dir).unwrap().count(),
            0,
            "failed pre-export gate must write zero files into output_dir"
        );
        rt.session.close();
    }

    // Part B: Valid counter project exports standalone .exe via UI modal to Chinese+space dir & runs cold.
    {
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("counter_proj");
        fs::create_dir_all(proj_dir.join("src")).unwrap();
        fs::write(proj_dir.join("src/main.at"), counter_src()).unwrap();

        let dist_dir = tmp.path().join("成品 导出/CounterOneClick");

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj_dir, 1280, 720).unwrap();
        rt.export_modal.player_exe_override = Some(player_bin);
        rt.sync_surfaces();

        for (step, act) in [
            StudioScriptAction::ClickOverlayButton {
                id: "export-bundle-toggle".into(),
            },
            StudioScriptAction::TypeInput {
                id: "export-name-input".into(),
                text: "CounterOneClick".into(),
            },
            StudioScriptAction::TypeInput {
                id: "export-dir-input".into(),
                text: dist_dir.to_string_lossy().into_owned(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "export-backend-a2r".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "export-build-btn".into(),
            },
        ]
        .iter()
        .enumerate()
        {
            comp.execute_workspace_script_step(step, act, &mut rt)
                .unwrap();
        }

        assert!(
            rt.export_modal.last_error.is_none(),
            "unexpected bundle error: {:?}",
            rt.export_modal.last_error
        );
        let built_exe = rt
            .export_modal
            .last_built_exe
            .clone()
            .expect("built exe path recorded");
        assert!(
            built_exe.is_file(),
            "exported .exe missing at {}",
            built_exe.display()
        );
        assert!(dist_dir.join("bundle-manifest.json").is_file());
        rt.session.close();

        // Remove original source project completely and launch the exported .exe cold!
        fs::remove_dir_all(&proj_dir).unwrap();

        let smoke_png = tmp.path().join("oneclick_smoke.png");
        let run = Command::new(&built_exe)
            .current_dir(&dist_dir)
            .args([
                "--smoke-frames",
                "2",
                "--smoke-out",
                smoke_png.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "exported CounterOneClick.exe --smoke-frames failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_png_non_blank(&smoke_png);
    }
}
