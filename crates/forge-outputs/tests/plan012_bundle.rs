use forge_outputs::{
    assert_clean_output_tree, build_standalone_bundle, GateError, OutputBackend, OutputError,
    OutputRequest, ProductShape, StandaloneBundleRequest, STANDALONE_BUNDLE_FORMAT,
};
use forge_project::{export_source_package, ForgeProject, SUPPORTED_SDK_VERSION};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use tempfile::TempDir;

const TOPDOWN_MAIN: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/main.at");
const TOPDOWN_RES: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/resources.at");
const TOPDOWN_TARGET: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/target.at");
const TOPDOWN_ATLAS: &[u8] =
    include_bytes!("../../../fixtures/plan003/topdown-2d/assets/atlas.png");
const TOPDOWN_LICENSE: &str =
    include_str!("../../../fixtures/plan003/topdown-2d/assets/LICENSE.txt");

fn text_runtime_lib() -> PathBuf {
    if let Some(p) = std::env::var_os("ACE_TEXT_RUNTIME_LIB").map(PathBuf::from) {
        if p.is_file() {
            return p;
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
        "../../../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
    ] {
        let p = manifest_dir.join(rel);
        if p.is_file() {
            return p;
        }
    }
    panic!("ac_text_runtime.lib not found");
}

fn forge_player_exe() -> &'static Path {
    static PLAYER_BIN: OnceLock<PathBuf> = OnceLock::new();
    PLAYER_BIN
        .get_or_init(|| {
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().and_then(|d| d.parent()).map(Path::to_path_buf));
            if let Some(debug_dir) = exe_dir {
                let candidate = debug_dir.join("forge-player.exe");
                if candidate.is_file() {
                    return candidate;
                }
            }
            let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            let workspace_root = manifest_dir.join("../..").canonicalize().unwrap();
            let status = Command::new("cargo")
                .current_dir(&workspace_root)
                .args(["build", "-p", "forge-player"])
                .status()
                .expect("spawn cargo build -p forge-player");
            assert!(status.success(), "cargo build -p forge-player failed");

            let target_dir = std::env::var_os("CARGO_TARGET_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| workspace_root.join("target"));
            let bin = target_dir.join("debug/forge-player.exe");
            assert!(
                bin.is_file(),
                "forge-player.exe missing at {}",
                bin.display()
            );
            bin
        })
        .as_path()
}

fn counter_addtwo_src() -> &'static str {
    r#"// Counter with AddTwo
widget App {
    msg { Inc, AddTwo }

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
        .Inc -> { .count += 1 }
    }
}
"#
}

fn notes_bound_src() -> &'static str {
    r#"// Notes App with Bound Favorites Filter
widget App {
    msg {
        AddNoteA
        FilterFavorites
    }

    model {
        var title str = "星标"
        var filter_bound bool = true
        var showing_favorites bool = false
        var total_count int = 0
    }

    view {
        col {
            text `Title: ${.title} | Count: ${.total_count}`
            button "Add Note A" { onclick: .AddNoteA }
            button "Filter Favorites" { onclick: .FilterFavorites }
        }
    }

    on {
        .AddNoteA -> {
            .total_count += 1
        }
        .FilterFavorites -> {
            .showing_favorites = true
        }
    }
}
"#
}

fn village_bound_src() -> &'static str {
    r#"// Mountain Village Quest Bound
widget App {
    msg {
        EnterGame
        MovePlayer
    }

    model {
        var title str = "山村奇遇"
        var npc_name str = "长老"
        var slot_bound bool = true
        var player_x int = 0
        var quest_status str = "山村可游玩中"
    }

    view {
        col {
            text `Game: ${.title} | NPC: ${.npc_name} | ${.quest_status}`
            button "进入游戏" { onclick: .EnterGame }
            button "移动" { onclick: .MovePlayer }
        }
    }

    on {
        .EnterGame -> {
            .quest_status = "山村已启动"
        }
        .MovePlayer -> {
            .player_x += 1
        }
    }
}
"#
}

fn village_unbound_src() -> String {
    village_bound_src()
        .replace("var slot_bound bool = true", "var slot_bound bool = false")
        .replace("山村可游玩中", "pending 006")
}

fn export_widget_pkg(tmp: &Path, name: &str, src: &str) -> PathBuf {
    let proj_dir = tmp.join(format!("src_{name}"));
    fs::create_dir_all(proj_dir.join("src/front")).unwrap();
    fs::write(proj_dir.join("src/front/app.at"), src).unwrap();
    let proj = ForgeProject::open(&proj_dir).unwrap();
    let pkg_dir = tmp.join(format!("pkg_{name}"));
    export_source_package(
        &proj,
        &BTreeMap::new(),
        &["graphics".into(), "input".into()],
        &pkg_dir,
    )
    .unwrap();
    pkg_dir
}

fn export_topdown_pkg(tmp: &Path, name: &str) -> PathBuf {
    let proj_dir = tmp.join(format!("src_{name}"));
    fs::create_dir_all(proj_dir.join("src")).unwrap();
    fs::create_dir_all(proj_dir.join("assets")).unwrap();
    fs::write(proj_dir.join("src/main.at"), TOPDOWN_MAIN).unwrap();
    fs::write(proj_dir.join("src/resources.at"), TOPDOWN_RES).unwrap();
    fs::write(proj_dir.join("src/target.at"), TOPDOWN_TARGET).unwrap();
    fs::write(proj_dir.join("assets/atlas.png"), TOPDOWN_ATLAS).unwrap();
    fs::write(proj_dir.join("assets/LICENSE.txt"), TOPDOWN_LICENSE).unwrap();

    let proj = ForgeProject::open(&proj_dir).unwrap();
    let mut licenses = BTreeMap::new();
    licenses.insert(
        "assets/atlas.png".into(),
        ("CC0-1.0".into(), "age-examples/m3/topdown-2d".into()),
    );
    licenses.insert(
        "assets/LICENSE.txt".into(),
        ("CC0-1.0".into(), "age-examples/m3/topdown-2d".into()),
    );

    let pkg_dir = tmp.join(format!("pkg_{name}"));
    export_source_package(
        &proj,
        &licenses,
        &["graphics".into(), "input".into(), "age.packages.v1".into()],
        &pkg_dir,
    )
    .unwrap();
    pkg_dir
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let ty = entry.file_type().unwrap();
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

fn walk_has_ext(dir: &Path, ext: &str) -> bool {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            if walk_has_ext(&path, ext) {
                return true;
            }
        } else if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        {
            return true;
        }
    }
    false
}

#[test]
fn v_bundle_ac_exe() {
    let tmp = TempDir::new().unwrap();
    let player_bin = forge_player_exe().to_path_buf();

    // 1. Notes Favorites AC standalone .exe bundle
    let notes_pkg = export_widget_pkg(tmp.path(), "notes_ac", notes_bound_src());
    let notes_bundle = tmp.path().join("bundle_notes_ac");
    let bm_notes = build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: notes_pkg,
            output_root: notes_bundle.clone(),
            backend: OutputBackend::Ac,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: vec!["graphics".into(), "input".into()],
            ac_text_runtime_lib: Some(text_runtime_lib()),
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "NotesApp".into(),
        player_exe_path: player_bin.clone(),
        bundle_root: notes_bundle.clone(),
    })
    .unwrap();
    assert_eq!(bm_notes.format, STANDALONE_BUNDLE_FORMAT);
    assert!(!bm_notes.uses_av_fallback);
    assert!(!walk_has_ext(&notes_bundle, "rs"));
    assert!(!walk_has_ext(&notes_bundle, "at"));
    assert_clean_output_tree(&notes_bundle).unwrap();

    let exe_notes = notes_bundle.join("NotesApp.exe");
    let report_notes = tmp.path().join("rep_notes_ac.json");
    let out = Command::new(&exe_notes)
        .args(["--smoke", "--report", report_notes.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "NotesApp.exe failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rep: Value = serde_json::from_str(&fs::read_to_string(&report_notes).unwrap()).unwrap();
    assert_eq!(rep["passed"], true);
    assert_eq!(rep["uses_av_fallback"], false);
    assert!(rep["texts"].as_array().unwrap()[0]
        .as_str()
        .unwrap()
        .contains("星标"));

    // 2. Topdown2D AC standalone .exe bundle
    let td_pkg = export_topdown_pkg(tmp.path(), "topdown_ac");
    let td_bundle = tmp.path().join("bundle_topdown_ac");
    let bm_td = build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: td_pkg,
            output_root: td_bundle.clone(),
            backend: OutputBackend::Ac,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: vec!["graphics".into(), "input".into(), "age.packages.v1".into()],
            ac_text_runtime_lib: Some(text_runtime_lib()),
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "TopdownGame".into(),
        player_exe_path: player_bin,
        bundle_root: td_bundle.clone(),
    })
    .unwrap();
    assert_eq!(bm_td.shape, ProductShape::Topdown2d);
    assert!(!walk_has_ext(&td_bundle, "rs"));

    let rep_td = tmp.path().join("rep_td_ac.json");
    let out_td = Command::new(td_bundle.join("TopdownGame.exe"))
        .args(["--smoke", "--report", rep_td.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out_td.status.success(),
        "TopdownGame.exe failed: {}",
        String::from_utf8_lossy(&out_td.stderr)
    );
    let rep2: Value = serde_json::from_str(&fs::read_to_string(&rep_td).unwrap()).unwrap();
    assert_eq!(rep2["passed"], true);
    assert_eq!(rep2["asset_licenses"]["assets/atlas.png"], "CC0-1.0");
}

#[test]
fn v_bundle_a2r_exe() {
    let tmp = TempDir::new().unwrap();
    let player_bin = forge_player_exe().to_path_buf();

    // 1. Counter AddTwo A2R standalone .exe bundle
    let cnt_pkg = export_widget_pkg(tmp.path(), "counter_a2r", counter_addtwo_src());
    let cnt_bundle = tmp.path().join("bundle_counter_a2r");
    let bm_cnt = build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: cnt_pkg,
            output_root: cnt_bundle.clone(),
            backend: OutputBackend::A2r,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: vec!["graphics".into(), "input".into()],
            ac_text_runtime_lib: None,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "CounterA2r".into(),
        player_exe_path: player_bin.clone(),
        bundle_root: cnt_bundle.clone(),
    })
    .unwrap();
    assert_eq!(bm_cnt.backend, OutputBackend::A2r);
    assert!(!bm_cnt.uses_av_fallback);
    assert!(!walk_has_ext(&cnt_bundle, "rs"));
    assert!(!walk_has_ext(&cnt_bundle, "at"));

    let rep_cnt = tmp.path().join("rep_cnt_a2r.json");
    let out_cnt = Command::new(cnt_bundle.join("CounterA2r.exe"))
        .args(["--smoke", "--report", rep_cnt.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out_cnt.status.success(),
        "CounterA2r.exe failed: {}",
        String::from_utf8_lossy(&out_cnt.stderr)
    );
    let rep: Value = serde_json::from_str(&fs::read_to_string(&rep_cnt).unwrap()).unwrap();
    assert_eq!(rep["passed"], true);
    assert_eq!(rep["uses_av_fallback"], false);
    let txt = rep["texts"][0].as_str().unwrap();
    assert!(
        txt == "Counter: 1" || txt == "Counter: 2",
        "unexpected A2R counter text: {txt}"
    );

    // 2. Village Quest A2R standalone .exe bundle
    let vil_pkg = export_widget_pkg(tmp.path(), "village_a2r", village_bound_src());
    let vil_bundle = tmp.path().join("bundle_village_a2r");
    build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: vil_pkg,
            output_root: vil_bundle.clone(),
            backend: OutputBackend::A2r,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: vec!["graphics".into(), "input".into()],
            ac_text_runtime_lib: None,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "VillageQuest".into(),
        player_exe_path: player_bin,
        bundle_root: vil_bundle.clone(),
    })
    .unwrap();

    let rep_vil = tmp.path().join("rep_vil_a2r.json");
    let out_vil = Command::new(vil_bundle.join("VillageQuest.exe"))
        .args(["--smoke", "--report", rep_vil.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out_vil.status.success(),
        "VillageQuest.exe failed: {}",
        String::from_utf8_lossy(&out_vil.stderr)
    );
    let rep2: Value = serde_json::from_str(&fs::read_to_string(&rep_vil).unwrap()).unwrap();
    assert_eq!(rep2["passed"], true);
    assert!(rep2["texts"][0].as_str().unwrap().contains("山村奇遇"));
}

#[test]
fn v_bundle_cold_isolated() {
    let tmp = TempDir::new().unwrap();
    let player_bin = forge_player_exe().to_path_buf();

    let td_pkg = export_topdown_pkg(tmp.path(), "isolated_td");
    let orig_bundle = tmp.path().join("orig_bundle");
    build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: td_pkg.clone(),
            output_root: orig_bundle.clone(),
            backend: OutputBackend::A2r,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: vec!["graphics".into(), "input".into(), "age.packages.v1".into()],
            ac_text_runtime_lib: None,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "IslandGame".into(),
        player_exe_path: player_bin,
        bundle_root: orig_bundle.clone(),
    })
    .unwrap();

    // Relocate to an isolated path with Chinese characters and spaces, then wipe original dirs & env keys.
    let relocated_dir = tmp.path().join("中文 独立包/游戏 目录");
    copy_dir_recursive(&orig_bundle, &relocated_dir);
    fs::remove_dir_all(&orig_bundle).unwrap();
    fs::remove_dir_all(&td_pkg).unwrap();
    fs::remove_dir_all(tmp.path().join("src_isolated_td")).unwrap();

    let report_path = tmp.path().join("cold_isolated_report.json");
    let out = Command::new(relocated_dir.join("IslandGame.exe"))
        .current_dir(tmp.path())
        .env_remove("AUTOFORGE_API_KEY")
        .env_remove("ARK_API_KEY")
        .args(["--smoke", "--report", report_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "isolated cold player failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rep: Value = serde_json::from_str(&fs::read_to_string(&report_path).unwrap()).unwrap();
    assert_eq!(rep["passed"], true);
    assert_eq!(rep["uses_av_fallback"], false);
    assert_eq!(rep["asset_licenses"]["assets/atlas.png"], "CC0-1.0");
}

#[test]
fn v_bundle_gate_fault() {
    let tmp = TempDir::new().unwrap();
    let player_bin = forge_player_exe().to_path_buf();

    // 1. Establish a working standalone bundle first.
    let valid_pkg = export_widget_pkg(tmp.path(), "valid_vill", village_bound_src());
    let bundle_root = tmp.path().join("live_bundle");
    build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: valid_pkg.clone(),
            output_root: bundle_root.clone(),
            backend: OutputBackend::A2r,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: vec!["graphics".into(), "input".into()],
            ac_text_runtime_lib: None,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "SafeGame".into(),
        player_exe_path: player_bin.clone(),
        bundle_root: bundle_root.clone(),
    })
    .unwrap();

    // 2. Unbound EnterGame creation slot must fail cleanly without touching live_bundle.
    let unbound_pkg = export_widget_pkg(tmp.path(), "unbound_vill", &village_unbound_src());
    let gate_err = build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: unbound_pkg,
            output_root: bundle_root.clone(),
            backend: OutputBackend::A2r,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: vec!["graphics".into(), "input".into()],
            ac_text_runtime_lib: None,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "SafeGame".into(),
        player_exe_path: player_bin,
        bundle_root: bundle_root.clone(),
    })
    .unwrap_err();
    assert!(matches!(
        gate_err,
        OutputError::Gate(GateError::UnboundCreationSlot(_))
    ));

    // 3. Corrupted player_exe_path must also fail cleanly without disturbing live_bundle.
    let missing_player_err = build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: valid_pkg,
            output_root: bundle_root.clone(),
            backend: OutputBackend::A2r,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants: vec!["graphics".into(), "input".into()],
            ac_text_runtime_lib: None,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: "SafeGame".into(),
        player_exe_path: tmp.path().join("missing-player.exe"),
        bundle_root: bundle_root.clone(),
    })
    .unwrap_err();
    assert!(matches!(
        missing_player_err,
        OutputError::Gate(GateError::MissingTool(_))
    ));

    // Verify original last-good bundle still runs cold!
    let rep_path = tmp.path().join("still_ok.json");
    let out = Command::new(bundle_root.join("SafeGame.exe"))
        .args(["--smoke", "--report", rep_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success());
}
