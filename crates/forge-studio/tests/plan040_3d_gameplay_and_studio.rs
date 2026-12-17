use forge_app::InteractionMode;
use forge_runtime::{
    Atmosphere3dPreset, ForgeGameplay3dDoc, Gameplay3dOutcome, Gameplay3dRuntime,
    ProjectProfileKind, DEFAULT_GAMEPLAY3D_REL,
};
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn spawn_8mb<F: FnOnce() + Send + 'static>(f: F) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

fn assert_png_rich(label: &str, png_bytes: &[u8], min_distinct_rgb: usize) {
    let img = image::load_from_memory(png_bytes)
        .unwrap_or_else(|e| panic!("{label}: invalid PNG: {e}"))
        .to_rgba8();
    let (w, h) = img.dimensions();
    assert!(w >= 640 && h >= 480, "{label}: tiny PNG {w}x{h}");
    let mut colors = HashSet::new();
    for px in img.pixels().step_by(31) {
        colors.insert([px[0], px[1], px[2]]);
    }
    assert!(
        colors.len() >= min_distinct_rgb,
        "{label}: PNG lacked visual variety ({} < {min_distinct_rgb})",
        colors.len()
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

fn write_skybeacon_ruins_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("pac.at"),
        r#"app "skybeacon_ruins" {
    scene: "game-3d"
}
"#,
    )
    .unwrap();
    fs::write(
        dir.join("src/main.at"),
        r#"// Multi-platform SkyBeacon Ruins 3D Scene (PLAN-040)
node SkyBeacon {
    view-3d {
        camera3d cam {
            eye: (0.0, 5.4, 12.6)
            target: (0.0, 1.0, 0.0)
            fov: 48.0
        }
        hemisphereLight hemi {
            sky_color: (0.48, 0.44, 0.72)
            ground_color: (0.22, 0.14, 0.12)
            energy: 0.85
        }
        directionalLight sun {
            direction: (0.50, 0.30, -0.75)
            color: (1.0, 0.65, 0.35)
            energy: 1.9
        }
        primitive3d ground {
            kind: "box"
            width: 16.0
            height: 0.6
            depth: 16.0
            position: (0.0, -0.3, 0.0)
            scale: (1.0, 1.0, 1.0)
            color: (0.19, 0.24, 0.29)
            pickable: false
        }
        primitive3d step_platform {
            kind: "box"
            width: 3.2
            height: 1.0
            depth: 3.2
            position: (0.0, 0.5, -1.6)
            scale: (1.0, 1.0, 1.0)
            color: (0.42, 0.47, 0.58)
            pickable: true
        }
        primitive3d west_pillar {
            kind: "cylinder"
            radius_top: 0.45
            radius_bottom: 0.65
            height: 3.0
            position: (-4.2, 1.5, -2.6)
            scale: (1.0, 1.0, 1.0)
            color: (0.72, 0.68, 0.64)
            pickable: true
        }
        primitive3d east_pillar {
            kind: "cylinder"
            radius_top: 0.45
            radius_bottom: 0.65
            height: 3.0
            position: (4.2, 1.5, -2.6)
            scale: (1.0, 1.0, 1.0)
            color: (0.88, 0.62, 0.34)
            pickable: true
        }
    }
}
"#,
    )
    .unwrap();
}

#[test]
fn v_gameplay3d_rules_pickups_checkpoint_damage_victory_and_reset() {
    let mut gp = Gameplay3dRuntime::from_doc(ForgeGameplay3dDoc::skybeacon_preset());
    assert_eq!(gp.outcome, Gameplay3dOutcome::Playing);
    assert_eq!(gp.hp, 3);
    assert!(!gp.portal_unlocked());

    // Portal stays locked before collecting all 3 crystals
    assert!(!gp.step(0.016, [0.0, 0.05, -4.6]).won);

    assert_eq!(
        gp.step(0.016, [0.0, 0.05, 1.8]).picked_up,
        vec!["crystal_entry"]
    );
    let cp = gp.step(0.016, [0.0, 1.0, -1.2]);
    assert!(cp.picked_up.contains(&"crystal_platform".to_string()));
    assert!(!gp.portal_unlocked());

    // Hazard hit -> damage + invulnerability window
    let hpos = gp.hazard_positions[0];
    assert!(gp.step(0.016, [hpos[0], hpos[1] - 0.5, hpos[2]]).damaged);
    assert_eq!(gp.hp, 2);
    assert!(!gp.step(0.016, [hpos[0], hpos[1] - 0.5, hpos[2]]).damaged);

    assert_eq!(
        gp.step(0.016, [2.2, 0.05, -2.0]).picked_up,
        vec!["crystal_terrace"]
    );
    assert!(gp.portal_unlocked());

    let win = gp.step(0.016, [0.0, 0.05, -4.6]);
    assert!(win.won);
    assert_eq!(gp.outcome, Gameplay3dOutcome::Victory);
    assert_eq!(gp.score, 1500);

    gp.reset();
    assert_eq!(gp.outcome, Gameplay3dOutcome::Playing);
    assert_eq!(gp.score, 0);
    assert!(gp.collected_ids.is_empty());
}

#[test]
fn v_studio_3d_gameplay_modal_play_collect_victory_and_reset() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        write_skybeacon_ruins_project(tmp.path());

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(tmp.path(), 1280, 720).unwrap();
        assert_eq!(rt.session.live.profile, ProjectProfileKind::View3d);

        // 1) Open 3D Gameplay & Atmosphere Studio from Studios menu, tweak, save & capture PNG
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "studio-studios-toggle".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "open-gameplay3d-studio".into(),
            },
        );
        assert!(rt.gameplay3d_studio.modal_open);
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gp3d-atmo-night".into(),
            },
        );
        assert_eq!(
            rt.gameplay3d_studio.doc.atmosphere,
            Atmosphere3dPreset::Night
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gp3d-atmo-dusk".into(),
            },
        );
        assert_eq!(
            rt.gameplay3d_studio.doc.atmosphere,
            Atmosphere3dPreset::Dusk
        );

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gp3d-add-crystal".into(),
            },
        );
        assert_eq!(rt.gameplay3d_studio.doc.collectibles.len(), 4);
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gp3d-remove-crystal".into(),
            },
        );
        assert_eq!(rt.gameplay3d_studio.doc.collectibles.len(), 3);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gp3d-save".into(),
            },
        );
        assert!(tmp.path().join(DEFAULT_GAMEPLAY3D_REL).is_file());

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("gameplay3d-studio-modal"))
            .is_some());
        let (png_modal, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("01_studio_3d_gameplay_modal", &png_modal, 35);
        save_screenshot_if_requested("01_studio_3d_gameplay_modal.png", &png_modal);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "close-gameplay3d-studio".into(),
            },
        );
        assert!(!rt.gameplay3d_studio.modal_open);

        // 2) Enter Play mode via F5 -> capture start scene with crystals/sentinel/beacon
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::SendKey {
                key: "F5".into(),
                ctrl: false,
            },
        );
        assert_eq!(rt.session.dispatcher.mode, InteractionMode::Play);
        assert!(rt.play_gameplay_3d.is_some());
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_start, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("02_studio_3d_gameplay_play_start", &png_start, 35);
        save_screenshot_if_requested("02_studio_3d_gameplay_play_start.png", &png_start);

        // 3) Drive hero to collect all 3 crystals and reach the Sky Beacon
        // Step forward (28f -> z~1.4) -> crystal_entry [0, 0.65, 1.8]
        // Jump onto step_platform (32f -> z~-1.8) -> crystal_platform [0, 1.65, -1.2] + cp_bridge
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 28,
                keys: vec!["w".into()],
                dt: 1.0 / 60.0,
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 32,
                keys: vec!["w".into(), "space".into()],
                dt: 1.0 / 60.0,
            },
        );
        // Move east (+X, 22f -> x~2.2, z~-1.8) toward crystal_terrace [2.2, 0.65, -2.0]
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 24,
                keys: vec!["d".into()],
                dt: 1.0 / 60.0,
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 8,
                keys: vec![],
                dt: 1.0 / 60.0,
            },
        );
        // Head north past step_platform (28f -> z~-4.6), then west (24f -> x~0.0) into unlocked sky_beacon
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 28,
                keys: vec!["w".into()],
                dt: 1.0 / 60.0,
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 24,
                keys: vec!["a".into()],
                dt: 1.0 / 60.0,
            },
        );

        {
            let gp = rt.play_gameplay_3d.as_ref().unwrap();
            assert_eq!(
                gp.collected_ids.len(),
                3,
                "expected all 3 crystals collected, got {:?}, hero pos={:?}",
                gp.collected_ids,
                rt.play_3d_world.as_ref().unwrap().pos
            );
            assert_eq!(
                gp.outcome,
                Gameplay3dOutcome::Victory,
                "expected Victory at beacon, hud={:?}, pos={:?}",
                rt.play_hud_summary,
                rt.play_3d_world.as_ref().unwrap().pos
            );
            assert!(gp.score >= 1500);
        }
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .product_surface
            .widget_bounds(&rt.product_ui, Id::from("play-3d-banner"))
            .is_some());
        let (png_victory, sha_victory, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("03_studio_3d_gameplay_victory", &png_victory, 35);
        save_screenshot_if_requested("03_studio_3d_gameplay_victory.png", &png_victory);

        // 4) Press R -> reset score/collectibles/hero pos back to Playing
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::SendKey {
                key: "r".into(),
                ctrl: false,
            },
        );
        {
            let gp = rt.play_gameplay_3d.as_ref().unwrap();
            assert_eq!(gp.outcome, Gameplay3dOutcome::Playing);
            assert_eq!(gp.score, 0);
            assert!(gp.collected_ids.is_empty());
        }
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_reset, sha_reset, _) = comp.capture_png_and_stats().unwrap();
        assert_ne!(sha_reset, sha_victory);
        assert_png_rich("04_studio_3d_gameplay_after_reset", &png_reset, 35);
        save_screenshot_if_requested("04_studio_3d_gameplay_after_reset.png", &png_reset);
    });
}
