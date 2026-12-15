use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleManifest,
    StandaloneBundleRequest,
};
use forge_project::{export_source_package, verify_source_package, SUPPORTED_SDK_VERSION};
use forge_runtime::character_gear::{
    ForgeCharacterDoc, GearSlot, DEFAULT_CHAR_REL, DEFAULT_ITEM_REGISTRY_REL,
    DEFAULT_PAPERDOLL_ATLAS_REL,
};
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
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

fn create_char_2d_project(dir: &Path) {
    let fix = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/plan003/topdown-2d");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::copy(fix.join("src/resources.at"), dir.join("src/resources.at")).unwrap();
    fs::copy(fix.join("src/target.at"), dir.join("src/target.at")).unwrap();
    fs::copy(fix.join("assets/atlas.png"), dir.join("assets/atlas.png")).unwrap();

    let main_src = fs::read_to_string(fix.join("src/main.at")).unwrap();
    let scaled_main = main_src
        .replace("position: (8.0, 0.0)", "position: (128.0, 80.0)")
        .replace("size: (12.0, 8.0)", "size: (256.0, 160.0)")
        .replace("position: (5.0, 0.0)", "position: (48.0, 48.0)")
        .replace("size: (0.8, 1.0)", "size: (32.0, 32.0)")
        .replace("position: (10.0, 0.0)", "position: (320.0, 80.0)")
        .replace("size: (2.0, 6.0)", "size: (32.0, 160.0)")
        .replace("position: (7.5, 3.5)", "position: (128.0, 224.0)")
        .replace("size: (2.0, 2.0)", "size: (64.0, 32.0)")
        .replace("position: (4.5, 2.0)", "position: (64.0, 128.0)")
        .replace("position: (5.5, 2.0)", "position: (192.0, 128.0)")
        .replace("size: (1.0, 1.0)", "size: (24.0, 24.0)");
    fs::write(dir.join("src/main.at"), scaled_main).unwrap();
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
        product_name: "heroforge".to_string(),
        player_exe_path: player_exe.to_path_buf(),
        bundle_root: bundle_dir.to_path_buf(),
    })
    .unwrap()
}

#[test]
fn v_character_foundry_deterministic_seed_and_batch_npcs() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("char2d");
        create_char_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();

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
                id: "open-char-foundry".into(),
            },
        );
        assert!(rt.char_studio.foundry_open);
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        for wid in [
            "char-foundry-modal",
            "char-randomize",
            "char-seed-prev",
            "char-seed-next",
            "char-face-next",
            "char-hair-next",
            "char-skin-0",
            "char-hair-color-2",
            "char-eye-1",
            "char-build-2",
            "char-batch-npcs",
            "char-save",
            "close-char-foundry",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(wid))
                    .is_some(),
                "expected `{wid}` inside Character Foundry modal"
            );
        }

        let seed_before = rt.char_studio.char_doc.appearance.seed;
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "char-randomize".into(),
            },
        );
        assert_ne!(rt.char_studio.char_doc.appearance.seed, seed_before);

        for id in [
            "char-face-next",
            "char-hair-next",
            "char-skin-2",
            "char-hair-color-3",
            "char-eye-2",
            "char-build-2",
            "char-height-inc",
        ] {
            run_step(
                &mut comp,
                &mut rt,
                StudioScriptAction::ClickOverlayButton { id: id.into() },
            );
        }
        assert_eq!(rt.char_studio.char_doc.appearance.skin_tone, 2);
        assert_eq!(rt.char_studio.char_doc.appearance.hair_color, 3);
        assert_eq!(rt.char_studio.char_doc.appearance.body_build, 2);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "char-batch-npcs".into(),
            },
        );
        assert_eq!(rt.char_studio.npcs.len(), 4);
        for i in 1..=4 {
            let p = proj.join(format!("assets/characters/npc_{i:02}.char.json"));
            assert!(p.is_file(), "missing batch NPC `{}`", p.display());
        }

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "char-save".into(),
            },
        );
        assert!(rt.char_studio.has_persisted_character);
        assert!(proj.join(DEFAULT_CHAR_REL).is_file());
        assert!(proj.join(DEFAULT_ITEM_REGISTRY_REL).is_file());
        assert!(proj.join(DEFAULT_PAPERDOLL_ATLAS_REL).is_file());

        let reloaded = ForgeCharacterDoc::from_seed(
            rt.char_studio.char_doc.appearance.seed,
            "hero",
            None,
            &rt.char_studio.registry,
        );
        let reloaded2 = ForgeCharacterDoc::from_seed(
            rt.char_studio.char_doc.appearance.seed,
            "hero",
            None,
            &rt.char_studio.registry,
        );
        assert_eq!(reloaded.appearance, reloaded2.appearance);
        assert_eq!(reloaded.equipped, reloaded2.equipped);
    });
}

#[test]
fn v_wardrobe_gear_gen_tint_stats_and_cold_player_parity() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("gear2d");
        create_char_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();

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
                id: "open-wardrobe-studio".into(),
            },
        );
        assert!(rt.char_studio.wardrobe_open);
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        for wid in [
            "wardrobe-studio-modal",
            "gear-slot-head",
            "gear-slot-armor",
            "gear-slot-cape",
            "gear-slot-mainhand",
            "gear-slot-offhand",
            "gear-gen-prompt",
            "gear-generate",
            "gear-tint-1",
            "gear-atk-inc",
            "gear-save",
            "close-wardrobe-studio",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(wid))
                    .is_some(),
                "expected `{wid}` inside Wardrobe & Gear modal"
            );
        }

        let items_before = rt.char_studio.registry.items.len();
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-slot-mainhand".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::TypeInput {
                id: "gear-gen-prompt".into(),
                text: "Cyber Plasma Sword".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-generate".into(),
            },
        );
        assert_eq!(rt.char_studio.registry.items.len(), items_before + 1);
        let gen_id = rt
            .char_studio
            .char_doc
            .equipped
            .get(&GearSlot::MainHand)
            .cloned()
            .unwrap();
        assert!(gen_id.starts_with("gen_mainhand_"));

        let atk_before = rt.char_studio.total_stats().atk;
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-tint-1".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-atk-inc".into(),
            },
        );
        assert_eq!(rt.char_studio.total_stats().atk, atk_before + 2);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-save".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "close-wardrobe-studio".into(),
            },
        );
        assert!(!rt.char_studio.wardrobe_open);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 20,
                keys: vec!["d".into()],
                dt: 1.0 / 60.0,
            },
        );
        assert!(rt.play_actor_frame.is_some());
        let hud = rt.play_hud_summary.as_deref().unwrap_or("");
        assert!(
            hud.contains("Char "),
            "expected character summary in Play HUD, got `{hud}`"
        );

        // Cold bundle export & forge-player parity
        let player_exe = ensure_player_exe();
        let pkg_stage = tmp.path().join("pkg_stage");
        let bundle_dir = tmp.path().join("cold_bundle");
        let bm = export_cold_bundle(&rt, &pkg_stage, &bundle_dir, &player_exe);

        let c2d = bm
            .character_2d
            .expect("StandaloneBundleManifest should carry character_2d");
        assert_eq!(c2d.char_path, DEFAULT_CHAR_REL);
        assert_eq!(c2d.registry_path, DEFAULT_ITEM_REGISTRY_REL);
        assert!(bundle_dir.join(&c2d.char_path).is_file());
        assert!(bundle_dir.join(&c2d.registry_path).is_file());
        assert!(bundle_dir.join(&c2d.layers_atlas_path).is_file());

        let bm_json: Value = serde_json::from_str(
            &fs::read_to_string(bundle_dir.join("bundle-manifest.json")).unwrap(),
        )
        .unwrap();
        assert!(bm_json.get("character_2d").is_some());

        let exe = bundle_dir.join("heroforge.exe");
        let rep_verify = tmp.path().join("verify-report.json");
        let verify_out = Command::new(&exe)
            .args([
                "--verify",
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--report",
                &rep_verify.to_string_lossy(),
            ])
            .output()
            .unwrap();
        assert!(
            verify_out.status.success(),
            "cold --verify failed: {}",
            String::from_utf8_lossy(&verify_out.stderr)
        );
        let rep: Value = serde_json::from_str(&fs::read_to_string(&rep_verify).unwrap()).unwrap();
        assert_eq!(rep["passed"], Value::Bool(true));

        let cold_png_path = tmp.path().join("cold_paperdoll.png");
        let smoke_out = Command::new(&exe)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "18",
                "--smoke-out",
                &cold_png_path.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .unwrap();
        assert!(
            smoke_out.status.success(),
            "cold --smoke-frames failed: {}",
            String::from_utf8_lossy(&smoke_out.stderr)
        );
        let cold_png = fs::read(&cold_png_path).unwrap();
        assert_png_rich("cold_player_paperdoll", &cold_png, 14);
    });
}

#[test]
fn v_real_character_and_wardrobe_screenshots() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("charshots");
        create_char_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();

        // 1. Character Foundry screenshot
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
                id: "open-char-foundry".into(),
            },
        );
        for id in [
            "char-randomize",
            "char-hair-next",
            "char-hair-color-4",
            "char-build-2",
            "char-batch-npcs",
            "char-save",
        ] {
            run_step(
                &mut comp,
                &mut rt,
                StudioScriptAction::ClickOverlayButton { id: id.into() },
            );
        }
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (b1, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("01-studio-character-foundry", &b1, 20);
        save_screenshot_if_requested("01-studio-character-foundry.png", &b1);

        // 2. Wardrobe & Gear Studio screenshot
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "open-wardrobe-studio".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-slot-mainhand".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::TypeInput {
                id: "gear-gen-prompt".into(),
                text: "Solar Dragon Blade".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-generate".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-tint-4".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-save".into(),
            },
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (b2, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("02-studio-wardrobe-gear", &b2, 20);
        save_screenshot_if_requested("02-studio-wardrobe-gear.png", &b2);

        // 3. Studio Play Mode screenshot with composited paper-doll hero
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "close-wardrobe-studio".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 24,
                keys: vec!["d".into()],
                dt: 1.0 / 60.0,
            },
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (b3, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("03-studio-play-paperdoll", &b3, 14);
        save_screenshot_if_requested("03-studio-play-paperdoll.png", &b3);

        // 4. Cold forge-player screenshot
        let pkg_stage = tmp.path().join("pkg_stage_shots");
        let bundle_dir = tmp.path().join("bundle_shots");
        export_cold_bundle(&rt, &pkg_stage, &bundle_dir, &player_exe);

        let s4 = tmp.path().join("04-player-2d-paperdoll-cold.png");
        let st = Command::new(bundle_dir.join("heroforge.exe"))
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "18",
                "--smoke-out",
                &s4.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .status()
            .unwrap();
        assert!(st.success(), "heroforge.exe --smoke-frames failed");
        let b4 = fs::read(&s4).unwrap();
        assert_png_rich("04-player-2d-paperdoll-cold", &b4, 14);
        save_screenshot_if_requested("04-player-2d-paperdoll-cold.png", &b4);
    });
}
