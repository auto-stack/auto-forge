use agp::audio::AudioEngine;
use forge_studio::canvas2d::find_sprite_for_shape;
use forge_studio::studio_app::{ProductMsg, StudioOverlayMsg};
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
use image::{ImageBuffer, Rgba};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use tempfile::TempDir;

fn run_on_big_stack<F>(name: &str, f: F)
where
    F: FnOnce() + Send + 'static,
{
    std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .expect("spawn test thread")
        .join()
        .expect("test thread panicked");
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

fn write_multi_controls_widget(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/main.at"),
        r#"widget App {
    msg {
        AddAlpha
        AddBeta
        ResetAll
    }
    model {
        var draft str = ""
        var alpha int = 0
        var beta int = 0
        var note str = "empty"
    }
    view {
        col {
            text `Alpha=${.alpha} Beta=${.beta}`
            text `Note=${.note}`
            input "Type item label..." { bind: .draft }
            row {
                button "Add Alpha" { onclick: .AddAlpha }
                button "Add Beta" { onclick: .AddBeta }
                button "Reset All" { onclick: .ResetAll }
            }
        }
    }
    on {
        .AddAlpha -> {
            .alpha += 1
            .note = "alpha"
        }
        .AddBeta -> {
            .beta += 2
            .note = "beta"
        }
        .ResetAll -> {
            .alpha = 0
            .beta = 0
            .note = "reset"
        }
    }
}
"#,
    )
    .unwrap();
}

fn write_checkerboard_png(path: &Path) {
    let mut img = ImageBuffer::<Rgba<u8>, Vec<u8>>::new(16, 16);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = if (x + y) % 2 == 0 {
            Rgba([245, 70, 50, 255])
        } else {
            Rgba([45, 210, 245, 255])
        };
    }
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).unwrap();
    }
    img.save(path).unwrap();
}

fn write_custom_hero_gem_2d(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    write_checkerboard_png(&dir.join("assets/atlas.png"));
    fs::write(
        dir.join("pac.at"),
        "name: \"hero-gem-quest\"\nversion: \"0.1.0\"\nscene: \"2d\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/resources.at"),
        r#"let atlas = image2d.png("assets/atlas.png")
let idle_south = frame2d.at(atlas, 0, 0, 16, 16)
"#,
    )
    .unwrap();
    fs::write(
        dir.join("src/target.at"),
        r#"node Gem {
    model {
        hits int = 0
    }
    msg {
        Touch
    }
    on {
        .Touch -> {
            .hits += 1
        }
    }
    view-2d {
        shape2d body {
            kind: quad
            size: (1.0, 1.0)
            visible: true
        }
    }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.join("src/main.at"),
        r#"use resources: atlas, idle_south
use target: Gem

pub fn load_atlas() i32 {
    let img Image2D = image2d.png("assets/atlas.png")
    return img.byte_length
}

node Hero {
    model {
        last_node i32 = -1
        speed f32 = 8.0
        touches i32 = 0
    }
    msg {
        RouteTouch
    }
    on RouteTouch {
        let px f32 = row.world(1, 0)
        let py f32 = row.world(1, 1)
        let s Cast2D = query2d.segment(1, true, px, py, px, py + 2.2)
        if s.node >= 0 {
            let sent i32 = instance.dispatch(s.node, "Touch")
            touches = touches + sent
        }
    }
    on Life.Tick {
        let ix f32 = input.x()
        let iy f32 = input.y()
        let dt f32 = tick.dt()
        let dx f32 = ix * speed * dt
        let dy f32 = iy * speed * dt
        let px f32 = row.world(1, 0)
        let py f32 = row.world(1, 1)
        let s Sweep2D = query2d.sweep(1, true, dx, dy)
        let nx f32 = px + dx * s.t
        let ny f32 = py + dy * s.t
        let moved i32 = row.place(1, nx, ny)
        last_node = s.node
    }
    view-2d {
        shape2d ground {
            kind: quad
            position: (6.0, 0.0)
            size: (12.0, 8.0)
            visible: true
            layer: render-only
        }
        shape2d hero {
            kind: quad
            position: (5.0, 0.0)
            size: (1.0, 1.0)
            image: atlas
            frame: idle_south
        }
        Gem gem_a {
            position: (4.5, 2.0)
            size: (1.0, 1.0)
        }
        Gem gem_b {
            position: (5.5, 2.0)
            size: (1.0, 1.0)
        }
    }
}
"#,
    )
    .unwrap();
}

fn generate_sine_wav_bytes(sample_rate: u32, duration_ms: u32) -> Vec<u8> {
    let num_samples = (sample_rate * duration_ms) / 1000;
    let data_bytes = num_samples * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..num_samples {
        let t = i as f32 / sample_rate as f32;
        let sample = ((t * 440.0 * std::f32::consts::TAU).sin() * 12000.0) as i16;
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

#[test]
fn v_rich_widget_multi_controls_and_inputs() {
    run_on_big_stack("v_rich_widget_multi_controls_and_inputs", || {
        let player_bin = forge_player_exe().to_path_buf();
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("rich_ui");
        write_multi_controls_widget(&proj_dir);

        let mut rt = StudioRuntime::open(&proj_dir, 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        assert!(!rt.product_ui.view_tree.is_empty());
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        for expected_id in [
            "product-input-draft",
            "product-btn-AddAlpha",
            "product-btn-AddBeta",
            "product-btn-ResetAll",
        ] {
            assert!(
                comp.product_surface
                    .widget_bounds(&rt.product_ui, Id::from(expected_id))
                    .is_some(),
                "expected widget control `{expected_id}` mounted in ProductSurfaceUi"
            );
        }

        // Edit input + trigger distinct button messages cleanly through SurfaceUi::update.
        use agp::host::iced_surface::SurfaceUi;
        rt.product_ui.update(ProductMsg::InputChanged(
            "draft".into(),
            "Hello Note".into(),
        ));
        rt.apply_surface_messages().unwrap();
        assert_eq!(
            rt.product_ui.input_drafts.get("draft").map(String::as_str),
            Some("Hello Note")
        );

        rt.product_ui
            .update(ProductMsg::Interact("AddAlpha".into()));
        rt.apply_surface_messages().unwrap();
        rt.product_ui.update(ProductMsg::Interact("AddBeta".into()));
        rt.apply_surface_messages().unwrap();
        assert_eq!(
            rt.product_ui.states.get("alpha").map(String::as_str),
            Some("1")
        );
        assert_eq!(
            rt.product_ui.states.get("beta").map(String::as_str),
            Some("2")
        );
        assert!(rt
            .product_ui
            .texts
            .iter()
            .any(|t| t.contains("Alpha=1 Beta=2")));

        // Export to standalone A2R bundle and run `--verify --send AddAlpha --send AddBeta`.
        let dist_dir = tmp.path().join("dist/RichUiBundle");
        rt.export_modal.player_exe_override = Some(player_bin);
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleExportModal)
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::ExportNameChanged("RichUiBundle".into()))
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::ExportDirChanged(
            dist_dir.to_string_lossy().into_owned(),
        ))
        .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::ExportBackendSelected(
            forge_outputs::OutputBackend::A2r,
        ))
        .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::BuildExportBundle)
            .unwrap();
        rt.wait_background_jobs(std::time::Duration::from_secs(90));
        let exe = rt
            .export_modal
            .last_built_exe
            .clone()
            .expect("built RichUiBundle.exe");
        rt.session.close();

        let report_path = tmp.path().join("player_verify.json");
        let run = Command::new(&exe)
            .current_dir(&dist_dir)
            .args([
                "--verify",
                "--send",
                "AddAlpha",
                "--send",
                "AddBeta",
                "--report",
                report_path.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "RichUiBundle --verify failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let rep = fs::read_to_string(&report_path).unwrap();
        assert!(rep.contains("Alpha=1 Beta=2"), "report={rep}");
        assert!(rep.contains("Note=beta"), "report={rep}");
    });
}

#[test]
fn v_rich_2d_sprite_and_generic_node_names() {
    run_on_big_stack("v_rich_2d_sprite_and_generic_node_names", || {
        let player_bin = forge_player_exe().to_path_buf();
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("hero_gem_2d");
        write_custom_hero_gem_2d(&proj_dir);

        let mut rt = StudioRuntime::open(&proj_dir, 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        let td = rt
            .topdown
            .as_ref()
            .expect("TopdownAvSession discovered Hero");
        assert_eq!(td.scene_node_name(), "Hero");
        assert!(rt
            .product_ui
            .sprite_handles
            .contains_key("assets/atlas.png"));
        assert!(find_sprite_for_shape("hero", &rt.product_ui.sprite_handles).is_some());
        assert!(find_sprite_for_shape("ground", &rt.product_ui.sprite_handles).is_none());

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png, _sha, distinct) = comp.capture_png_and_stats().unwrap();
        assert!(png.len() > 256);
        assert!(distinct > 4);

        // Cold export standalone `.exe` for custom `Hero` + `Gem` (no `Scout`/`Lantern`).
        let dist_dir = tmp.path().join("dist/HeroGem");
        rt.export_modal.player_exe_override = Some(player_bin);
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleExportModal)
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::ExportNameChanged("HeroGem".into()))
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::ExportDirChanged(
            dist_dir.to_string_lossy().into_owned(),
        ))
        .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::ExportBackendSelected(
            forge_outputs::OutputBackend::A2r,
        ))
        .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::BuildExportBundle)
            .unwrap();
        rt.wait_background_jobs(std::time::Duration::from_secs(90));
        assert!(
            rt.export_modal.last_error.is_none(),
            "HeroGem export failed: {:?}",
            rt.export_modal.last_error
        );
        let exe = rt.export_modal.last_built_exe.clone().expect("HeroGem.exe");
        rt.session.close();

        let smoke_png = tmp.path().join("herogem_smoke.png");
        let run = Command::new(&exe)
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
            "HeroGem.exe --smoke-frames failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(smoke_png.is_file());
        let bytes = fs::read(&smoke_png).unwrap();
        assert!(bytes.len() > 128);
    });
}

#[test]
fn v_audio_ogg_wav_load_and_playback() {
    run_on_big_stack("v_audio_ogg_wav_load_and_playback", || {
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("audio_ui");
        write_multi_controls_widget(&proj_dir);
        let wav_path = tmp.path().join("chime.wav");
        fs::write(&wav_path, generate_sine_wav_bytes(22050, 120)).unwrap();

        let mut rt = StudioRuntime::open(&proj_dir, 1024, 640).unwrap();
        rt.set_audio_engine_for_test(AudioEngine::new_mock(22050));
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        for (step, act) in [
            StudioScriptAction::ClickOverlayButton {
                id: "workbench-toggle".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "workbench-tab-assets".into(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-source-input".into(),
                text: wav_path.to_string_lossy().into_owned(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "asset-kind-wav".into(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-relpath-input".into(),
                text: "assets/chime.wav".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "asset-import-btn".into(),
            },
        ]
        .iter()
        .enumerate()
        {
            comp.execute_workspace_script_step(step, act, &mut rt)
                .unwrap();
        }
        assert!(rt
            .workbench
            .assets
            .iter()
            .any(|a| a.rel_path == "assets/chime.wav"));

        // Click `Play Sound` audition button -> MockBackend decodes & plays cleanly.
        comp.execute_workspace_script_step(
            6,
            &StudioScriptAction::ClickOverlayButton {
                id: "asset-play-0".into(),
            },
            &mut rt,
        )
        .unwrap();
        assert!(rt.audio.has_sound("assets/chime.wav"));
        assert!(rt.workbench.asset_status.contains("Playing audio"));
        assert!(rt.workbench.asset_error.is_none());

        // Corrupt audio asset fails cleanly with inline error without panicking.
        rt.session
            .project
            .asset_files
            .insert("assets/broken.ogg".into(), b"not-an-ogg-stream".to_vec());
        assert!(rt.audition_audio_asset("assets/broken.ogg").is_err());

        rt.session.close();
    });
}
