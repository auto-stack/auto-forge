use forge_outputs::{
    assert_clean_output_tree, build_a2r_output, build_ac_output, A2rTopdownRunner, A2rWidgetRunner,
    AcOutputReceipt, AcTopdownRunner, AcWidgetRunner, BackendRunRecord, GateError, OutputBackend,
    OutputError, OutputRequest, PhaseStatus, ThreeBackendReceipt,
};
use forge_project::{
    export_source_package, ForgeProject, SourcePackageManifest, MANIFEST_FILENAME,
    SUPPORTED_SDK_VERSION,
};
use forge_runtime::{
    PreviewGrants, PreviewRequest, PreviewSession, TopdownAvSession, ViewportTransform,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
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
    let candidates = [
        manifest_dir.join("../../../auto-lang/target/runtime-release/ac_text_runtime.lib"),
        manifest_dir.join("../../../../../auto-lang/target/runtime-release/ac_text_runtime.lib"),
    ];
    for c in candidates {
        if c.is_file() {
            return c;
        }
    }
    panic!("ac_text_runtime.lib not found in sibling auto-lang or autostack root");
}

fn counter_addtwo_src() -> &'static str {
    r#"// Counter with AddTwo and Zero label
widget App {
    msg { Inc, Dec, Reset, AddTwo }

    model {
        var count int = 0
    }

    view {
        col {
            text `Counter: ${.count}`
            row {
                button "-" { onclick: .Dec }
                button "Zero" { onclick: .Reset }
                button "+" { onclick: .Inc }
                button "+2" { onclick: .AddTwo }
            }
            style: "gap-3 p-4"
        }
    }

    on {
        .Inc -> { .count += 1 }
        .Dec -> { .count -= 1 }
        .Reset -> { .count = 0 }
        .AddTwo -> { .count += 2 }
    }
}
"#
}

fn notes_bound_src() -> &'static str {
    r#"// Notes App with Bound Favorites Filter and Title "星标"
widget App {
    msg {
        AddNoteA
        AddNoteB
        FavoriteB
        UnfavoriteB
        FilterFavorites
        ShowAll
    }

    model {
        var title str = "星标"
        var note_b_fav bool = false
        var filter_bound bool = true
        var showing_favorites bool = false
        var total_count int = 0
        var visible_summary str = "empty"
    }

    view {
        col {
            text `Title: ${.title}`
            text `Total: ${.total_count}`
            text `Visible: ${.visible_summary}`
            button "新建甲" { onclick: .AddNoteA }
            button "新建乙" { onclick: .AddNoteB }
            button "收藏乙" { onclick: .FavoriteB }
            button "取消收藏乙" { onclick: .UnfavoriteB }
            button "仅看收藏" { onclick: .FilterFavorites }
            button "显示全部" { onclick: .ShowAll }
            style: "gap-3 p-4"
        }
    }

    on {
        .AddNoteA -> {
            .total_count = 1
            .visible_summary = "甲"
        }
        .AddNoteB -> {
            .total_count = 2
            .visible_summary = "甲, 乙"
        }
        .FavoriteB -> {
            .note_b_fav = true
        }
        .UnfavoriteB -> {
            .note_b_fav = false
        }
        .FilterFavorites -> {
            .showing_favorites = true
            if .note_b_fav {
                .visible_summary = "乙"
            } else {
                .visible_summary = "empty"
            }
        }
        .ShowAll -> {
            .showing_favorites = false
            .visible_summary = "甲, 乙"
        }
    }
}
"#
}

fn village_bound_src() -> &'static str {
    r#"// Village 2D Bound Scene with River, Elder, and Single-Reward Herb Quest
widget App {
    msg {
        EnterGame
        MovePlayer
        GatherHerb
        DeliverHerb
    }

    model {
        var title str = "山村物语"
        var river_name str = "清溪河"
        var npc_name str = "村口老人"
        var slot_bound bool = true
        var player_x int = 0
        var herb_count int = 0
        var quest_done bool = false
        var rewards int = 0
        var quest_status str = "未采集灵草"
    }

    view {
        col {
            text `Game: ${.title} (${.river_name})`
            text `NPC: ${.npc_name}`
            text `PosX: ${.player_x}`
            text `Herbs: ${.herb_count} | Rewards: ${.rewards}`
            text `Quest: ${.quest_status}`
            button "进入游戏" { onclick: .EnterGame }
            button "移动" { onclick: .MovePlayer }
            button "采灵草" { onclick: .GatherHerb }
            button "交付灵草" { onclick: .DeliverHerb }
            style: "gap-3 p-4"
        }
    }

    on {
        .EnterGame -> {
            .quest_status = "山村可游玩中"
        }
        .MovePlayer -> {
            .player_x += 1
        }
        .GatherHerb -> {
            .herb_count += 1
            .quest_status = "已采一株灵草"
        }
        .DeliverHerb -> {
            if .quest_done {
                .quest_status = "不能重复领奖"
            } else {
                if .herb_count > 0 {
                    .herb_count -= 1
                    .quest_done = true
                    .rewards += 1
                    .quest_status = "任务完成获得奖励"
                } else {
                    .quest_status = "请先采一株灵草"
                }
            }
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
    let mut lic = BTreeMap::new();
    lic.insert(
        "assets/atlas.png".into(),
        ("CC0-1.0".into(), "age-examples/m3/topdown-2d".into()),
    );
    lic.insert(
        "assets/LICENSE.txt".into(),
        ("CC0-1.0".into(), "age-examples/m3/topdown-2d".into()),
    );
    let pkg_dir = tmp.join(format!("pkg_{name}"));
    export_source_package(
        &proj,
        &lic,
        &["graphics".into(), "input".into(), "age.packages.v1".into()],
        &pkg_dir,
    )
    .unwrap();
    pkg_dir
}

fn make_request(pkg_dir: PathBuf, out_dir: PathBuf, backend: OutputBackend) -> OutputRequest {
    OutputRequest {
        source_package_dir: pkg_dir,
        output_root: out_dir,
        backend,
        sdk_identity: SUPPORTED_SDK_VERSION.into(),
        grants: vec![
            "graphics".into(),
            "input".into(),
            "age.packages.v1".into(),
            "ac.runtime.text.v1".into(),
        ],
        ac_text_runtime_lib: Some(text_runtime_lib()),
        rustc_path: None,
        simulate_publish_fault: false,
    }
}

fn verify_counter_widget_oracle_ac(runner: &AcWidgetRunner) {
    assert_eq!(runner.read_i32("count").unwrap(), 0);
    runner.dispatch("AddTwo").unwrap();
    runner.dispatch("AddTwo").unwrap();
    runner.dispatch("AddTwo").unwrap();
    assert_eq!(runner.read_i32("count").unwrap(), 6);
    assert!(runner.read_texts().unwrap()[0].contains("Counter: 6"));
    runner.dispatch("Reset").unwrap();
    assert_eq!(runner.read_i32("count").unwrap(), 0);
}

fn verify_counter_widget_oracle_a2r(runner: &A2rWidgetRunner) {
    assert_eq!(runner.read_i32("count").unwrap(), 0);
    runner.dispatch("AddTwo").unwrap();
    runner.dispatch("AddTwo").unwrap();
    runner.dispatch("AddTwo").unwrap();
    assert_eq!(runner.read_i32("count").unwrap(), 6);
    assert!(runner.read_texts().unwrap()[0].contains("Counter: 6"));
    runner.dispatch("Reset").unwrap();
    assert_eq!(runner.read_i32("count").unwrap(), 0);
}

fn verify_notes_oracle_ac(runner: &AcWidgetRunner) {
    let texts_init = runner.read_texts().unwrap();
    assert!(texts_init[0].contains("星标"));
    runner.dispatch("AddNoteA").unwrap();
    runner.dispatch("AddNoteB").unwrap();
    runner.dispatch("FavoriteB").unwrap();
    runner.dispatch("FilterFavorites").unwrap();
    let vis_fav = runner.read_texts().unwrap().join("\n");
    assert!(vis_fav.contains('乙') && !vis_fav.contains('甲'));
    runner.dispatch("UnfavoriteB").unwrap();
    runner.dispatch("FilterFavorites").unwrap();
    let vis_empty = runner.read_texts().unwrap().join("\n");
    assert!(!vis_empty.contains('乙') && !vis_empty.contains('甲'));
    runner.dispatch("ShowAll").unwrap();
    assert_eq!(runner.read_i32("total_count").unwrap(), 2);
}

fn verify_notes_oracle_a2r(runner: &A2rWidgetRunner) {
    let texts_init = runner.read_texts().unwrap();
    assert!(texts_init[0].contains("星标"));
    runner.dispatch("AddNoteA").unwrap();
    runner.dispatch("AddNoteB").unwrap();
    runner.dispatch("FavoriteB").unwrap();
    runner.dispatch("FilterFavorites").unwrap();
    let vis_fav = runner.read_texts().unwrap().join("\n");
    assert!(vis_fav.contains('乙') && !vis_fav.contains('甲'));
    runner.dispatch("UnfavoriteB").unwrap();
    runner.dispatch("FilterFavorites").unwrap();
    let vis_empty = runner.read_texts().unwrap().join("\n");
    assert!(!vis_empty.contains('乙') && !vis_empty.contains('甲'));
    runner.dispatch("ShowAll").unwrap();
    assert_eq!(runner.read_i32("total_count").unwrap(), 2);
}

fn verify_village_oracle_ac(runner: &AcWidgetRunner) {
    runner.dispatch("EnterGame").unwrap();
    runner.dispatch("MovePlayer").unwrap();
    assert_eq!(runner.read_i32("player_x").unwrap(), 1);
    runner.dispatch("DeliverHerb").unwrap();
    assert_eq!(runner.read_i32("rewards").unwrap(), 0);
    runner.dispatch("GatherHerb").unwrap();
    runner.dispatch("DeliverHerb").unwrap();
    assert_eq!(runner.read_i32("rewards").unwrap(), 1);
    runner.dispatch("DeliverHerb").unwrap();
    assert_eq!(runner.read_i32("rewards").unwrap(), 1);
}

fn verify_village_oracle_a2r(runner: &A2rWidgetRunner) {
    runner.dispatch("EnterGame").unwrap();
    runner.dispatch("MovePlayer").unwrap();
    assert_eq!(runner.read_i32("player_x").unwrap(), 1);
    runner.dispatch("DeliverHerb").unwrap();
    assert_eq!(runner.read_i32("rewards").unwrap(), 0);
    runner.dispatch("GatherHerb").unwrap();
    runner.dispatch("DeliverHerb").unwrap();
    assert_eq!(runner.read_i32("rewards").unwrap(), 1);
    runner.dispatch("DeliverHerb").unwrap();
    assert_eq!(runner.read_i32("rewards").unwrap(), 1);
}

fn verify_topdown_oracle_ac(runner: &mut AcTopdownRunner) {
    assert_eq!(runner.load_atlas_bytes().unwrap(), 731);
    let dt = 1.0_f32 / 60.0;
    for _ in 0..40 {
        runner.tick(0, 1.0, 0.0, dt).unwrap();
    }
    let blocked_x = runner.tick(0, 1.0, 0.0, dt).unwrap()[0];
    assert!((blocked_x - 8.6).abs() < 1e-3);
}

fn verify_topdown_oracle_ac_interactions(runner: &mut AcTopdownRunner) {
    let dt = 1.0_f32 / 60.0;
    runner.tick(0, 0.0, 0.0, dt).unwrap();
    runner.route_touch(dt).unwrap();
    runner.route_touch(dt).unwrap();
    for _ in 0..4 {
        runner.tick(0, 1.0, 0.0, dt).unwrap();
    }
    runner.route_touch(dt).unwrap();
    assert_eq!(runner.lantern_hits().unwrap(), [2, 1]);
}

fn verify_topdown_oracle_a2r(runner: &mut A2rTopdownRunner) {
    assert_eq!(runner.load_atlas_bytes().unwrap(), 731);
    let dt = 1.0_f32 / 60.0;
    for _ in 0..40 {
        runner.tick(0, 1.0, 0.0, dt).unwrap();
    }
    let blocked_x = runner.tick(0, 1.0, 0.0, dt).unwrap()[0];
    assert!((blocked_x - 8.6).abs() < 1e-3);
}

fn verify_topdown_oracle_a2r_interactions(runner: &mut A2rTopdownRunner) {
    let dt = 1.0_f32 / 60.0;
    runner.tick(0, 0.0, 0.0, dt).unwrap();
    runner.route_touch(dt).unwrap();
    runner.route_touch(dt).unwrap();
    for _ in 0..4 {
        runner.tick(0, 1.0, 0.0, dt).unwrap();
    }
    runner.route_touch(dt).unwrap();
    assert_eq!(runner.lantern_hits().unwrap(), [2, 1]);
}

#[test]
fn v_output_ac() {
    let tmp = TempDir::new().unwrap();
    let pkg_counter = export_widget_pkg(tmp.path(), "counter", counter_addtwo_src());
    let pkg_notes = export_widget_pkg(tmp.path(), "notes", notes_bound_src());
    let pkg_village = export_widget_pkg(tmp.path(), "village", village_bound_src());
    let pkg_topdown = export_topdown_pkg(tmp.path(), "topdown");

    let out_counter = tmp.path().join("ac_counter");
    let out_notes = tmp.path().join("ac_notes");
    let out_village = tmp.path().join("ac_village");
    let out_topdown = tmp.path().join("ac_topdown");
    let out_topdown2 = tmp.path().join("ac_topdown_interact");

    let m_c = build_ac_output(&make_request(
        pkg_counter,
        out_counter.clone(),
        OutputBackend::Ac,
    ))
    .unwrap();
    let m_n = build_ac_output(&make_request(
        pkg_notes,
        out_notes.clone(),
        OutputBackend::Ac,
    ))
    .unwrap();
    let m_v = build_ac_output(&make_request(
        pkg_village,
        out_village.clone(),
        OutputBackend::Ac,
    ))
    .unwrap();
    let m_t = build_ac_output(&make_request(
        pkg_topdown.clone(),
        out_topdown.clone(),
        OutputBackend::Ac,
    ))
    .unwrap();
    build_ac_output(&make_request(
        pkg_topdown,
        out_topdown2.clone(),
        OutputBackend::Ac,
    ))
    .unwrap();

    assert!(
        !m_c.uses_av_fallback
            && !m_n.uses_av_fallback
            && !m_v.uses_av_fallback
            && !m_t.uses_av_fallback
    );
    verify_counter_widget_oracle_ac(&AcWidgetRunner::load_cold(&out_counter).unwrap());
    verify_notes_oracle_ac(&AcWidgetRunner::load_cold(&out_notes).unwrap());
    verify_village_oracle_ac(&AcWidgetRunner::load_cold(&out_village).unwrap());
    verify_topdown_oracle_ac(&mut AcTopdownRunner::load_cold(&out_topdown).unwrap());
    verify_topdown_oracle_ac_interactions(&mut AcTopdownRunner::load_cold(&out_topdown2).unwrap());
}

#[test]
fn v_output_a2r() {
    let tmp = TempDir::new().unwrap();
    let pkg_counter = export_widget_pkg(tmp.path(), "counter", counter_addtwo_src());
    let pkg_notes = export_widget_pkg(tmp.path(), "notes", notes_bound_src());
    let pkg_village = export_widget_pkg(tmp.path(), "village", village_bound_src());
    let pkg_topdown = export_topdown_pkg(tmp.path(), "topdown");

    let out_counter = tmp.path().join("a2r_counter");
    let out_notes = tmp.path().join("a2r_notes");
    let out_village = tmp.path().join("a2r_village");
    let out_topdown = tmp.path().join("a2r_topdown");
    let out_topdown2 = tmp.path().join("a2r_topdown_interact");

    let m_c = build_a2r_output(&make_request(
        pkg_counter,
        out_counter.clone(),
        OutputBackend::A2r,
    ))
    .unwrap();
    let m_n = build_a2r_output(&make_request(
        pkg_notes,
        out_notes.clone(),
        OutputBackend::A2r,
    ))
    .unwrap();
    let m_v = build_a2r_output(&make_request(
        pkg_village,
        out_village.clone(),
        OutputBackend::A2r,
    ))
    .unwrap();
    let m_t = build_a2r_output(&make_request(
        pkg_topdown.clone(),
        out_topdown.clone(),
        OutputBackend::A2r,
    ))
    .unwrap();
    build_a2r_output(&make_request(
        pkg_topdown,
        out_topdown2.clone(),
        OutputBackend::A2r,
    ))
    .unwrap();

    assert!(
        !m_c.uses_av_fallback
            && !m_n.uses_av_fallback
            && !m_v.uses_av_fallback
            && !m_t.uses_av_fallback
    );
    for dir in [&out_counter, &out_notes, &out_village, &out_topdown] {
        assert_clean_output_tree(dir)
            .expect("A2R product directory must ship zero .rs or creator files");
    }

    verify_counter_widget_oracle_a2r(&A2rWidgetRunner::load_cold(&out_counter).unwrap());
    verify_notes_oracle_a2r(&A2rWidgetRunner::load_cold(&out_notes).unwrap());
    verify_village_oracle_a2r(&A2rWidgetRunner::load_cold(&out_village).unwrap());
    verify_topdown_oracle_a2r(&mut A2rTopdownRunner::load_cold(&out_topdown).unwrap());
    verify_topdown_oracle_a2r_interactions(
        &mut A2rTopdownRunner::load_cold(&out_topdown2).unwrap(),
    );
}

#[test]
fn v_output_fail() {
    let tmp = TempDir::new().unwrap();
    let pkg = export_widget_pkg(tmp.path(), "counter", counter_addtwo_src());
    let out = tmp.path().join("counter_last_good");

    // 1. Produce valid last-good output
    build_a2r_output(&make_request(pkg.clone(), out.clone(), OutputBackend::A2r)).unwrap();

    // 2. Wrong SDK fails cleanly, last-good still runs!
    let mut bad_sdk = make_request(pkg.clone(), out.clone(), OutputBackend::A2r);
    bad_sdk.sdk_identity = "ace-av-sdk/invalid".into();
    assert!(matches!(
        build_a2r_output(&bad_sdk),
        Err(OutputError::Gate(GateError::SdkMismatch(_)))
    ));
    verify_counter_widget_oracle_a2r(&A2rWidgetRunner::load_cold(&out).unwrap());

    // 3. Unauthorized net grant fails cleanly, last-good still runs!
    let mut bad_grant = make_request(pkg.clone(), out.clone(), OutputBackend::Ac);
    bad_grant.grants.push("net".into());
    assert!(matches!(
        build_ac_output(&bad_grant),
        Err(OutputError::Gate(GateError::GrantDenied(_)))
    ));
    verify_counter_widget_oracle_a2r(&A2rWidgetRunner::load_cold(&out).unwrap());

    // 4. Simulated publish fault preserves previous last-good output cleanly!
    let mut fault_req = make_request(pkg.clone(), out.clone(), OutputBackend::Ac);
    fault_req.simulate_publish_fault = true;
    assert!(matches!(
        build_ac_output(&fault_req),
        Err(OutputError::SimulatedPublishFault)
    ));
    verify_counter_widget_oracle_a2r(&A2rWidgetRunner::load_cold(&out).unwrap());

    // 5. Corrupt source compile failure leaves last-good intact!
    let bad_pkg = export_widget_pkg(tmp.path(), "bad_syntax", counter_addtwo_src());
    let bad_src = "widget App {\n    var x int = \"not_an_int\"\n    view { text(\"oops\") }\n}\n";
    fs::write(bad_pkg.join("src/front/app.at"), bad_src).unwrap();
    let bad_hash = {
        let mut h = Sha256::new();
        h.update(bad_src.as_bytes());
        h.finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let manifest_path = bad_pkg.join(MANIFEST_FILENAME);
    let mut pkg_manifest: SourcePackageManifest =
        serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
    pkg_manifest
        .files
        .insert("src/front/app.at".into(), bad_hash);
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&pkg_manifest).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        build_ac_output(&make_request(bad_pkg, out.clone(), OutputBackend::Ac)),
        Err(OutputError::BuildFailed { .. })
    ));
    verify_counter_widget_oracle_a2r(&A2rWidgetRunner::load_cold(&out).unwrap());

    // 6. Clean retry replaces last-good cleanly!
    build_ac_output(&make_request(pkg, out.clone(), OutputBackend::Ac)).unwrap();
    verify_counter_widget_oracle_ac(&AcWidgetRunner::load_cold(&out).unwrap());
}

#[test]
fn v_output_stage() {
    let tmp = TempDir::new().unwrap();
    let pkg = export_widget_pkg(tmp.path(), "counter", counter_addtwo_src());
    let mut ac_records = Vec::new();
    for i in 0..4 {
        let out = tmp.path().join(format!("ac_stage_{i}"));
        let m = build_ac_output(&make_request(pkg.clone(), out, OutputBackend::Ac)).unwrap();
        ac_records.push(BackendRunRecord {
            project_id: format!("proj-{i}"),
            backend: "ac".into(),
            source_hashes: m.source_hashes,
            uses_av_fallback: m.uses_av_fallback,
            oracle_summary: "passed".into(),
            platform: "windows-x86_64".into(),
        });
    }

    // AC phase receipt validates cleanly while A2R stays NOT_RUN
    let ac_receipt = AcOutputReceipt::new("windows-x86_64", ac_records.clone());
    ac_receipt.validate().unwrap();

    // Signing FORGE-OUTPUTS-3/1 while A2R is NotRun MUST be rejected!
    let premature = ThreeBackendReceipt::assemble(
        "windows-x86_64",
        PhaseStatus::Passed {
            details: "ok".into(),
        },
        ac_receipt.ac_status.clone(),
        ac_receipt.a2r_status.clone(),
        ac_records,
    );
    assert!(premature.is_err());
}

#[test]
fn v_output_cold() {
    let tmp = TempDir::new().unwrap();
    let pkg = export_topdown_pkg(tmp.path(), "cold_td");

    // 1. Missing tool (bogus rustc_path) MUST be refused cleanly, never treated as PASS!
    let mut missing_tool = make_request(
        pkg.clone(),
        tmp.path().join("cold_missing_tool"),
        OutputBackend::A2r,
    );
    missing_tool.rustc_path = Some(tmp.path().join("nonexistent-rustc.exe"));
    assert!(matches!(
        build_a2r_output(&missing_tool),
        Err(OutputError::Gate(GateError::MissingTool(_)))
    ));

    // 2. Output path with Chinese chars & spaces, then remove source package and run cold
    let cold_out = tmp.path().join("冷输出 测试目录").join("山村 产物");
    let m = build_a2r_output(&make_request(
        pkg.clone(),
        cold_out.clone(),
        OutputBackend::A2r,
    ))
    .unwrap();
    assert_eq!(
        m.asset_licenses.get("assets/atlas.png").map(String::as_str),
        Some("CC0-1.0")
    );
    fs::remove_dir_all(&pkg).unwrap();

    // Cold reload & close-reopen cycle works without source package or Forge environment
    verify_topdown_oracle_a2r(&mut A2rTopdownRunner::load_cold(&cold_out).unwrap());
    verify_topdown_oracle_a2r_interactions(&mut A2rTopdownRunner::load_cold(&cold_out).unwrap());
}

#[test]
fn v_output_three() {
    let tmp = TempDir::new().unwrap();
    let pkgs = [
        (
            "counter-addtwo",
            export_widget_pkg(tmp.path(), "c", counter_addtwo_src()),
        ),
        (
            "notes-favorites",
            export_widget_pkg(tmp.path(), "n", notes_bound_src()),
        ),
        (
            "village-quest",
            export_widget_pkg(tmp.path(), "v", village_bound_src()),
        ),
        ("topdown-2d", export_topdown_pkg(tmp.path(), "t")),
    ];

    let mut all_records = Vec::new();
    for (name, pkg_dir) in &pkgs {
        let pkg_manifest: forge_project::SourcePackageManifest =
            serde_json::from_str(&fs::read_to_string(pkg_dir.join(MANIFEST_FILENAME)).unwrap())
                .unwrap();

        // 1. AV backend
        let mut src_files = BTreeMap::new();
        for rel in pkg_manifest.files.keys() {
            src_files.insert(rel.clone(), fs::read_to_string(pkg_dir.join(rel)).unwrap());
        }
        let mut asset_files = BTreeMap::new();
        for rel in pkg_manifest.assets.keys() {
            asset_files.insert(rel.clone(), fs::read(pkg_dir.join(rel)).unwrap());
        }
        if *name == "topdown-2d" {
            let mut av = TopdownAvSession::start(&src_files, &asset_files).unwrap();
            assert_eq!(av.load_atlas_bytes().unwrap(), 731);
            av.close();
        } else {
            let mut av = PreviewSession::start(
                PreviewRequest {
                    project_id: (*name).into(),
                    revision_seq: 1,
                    candidate_files: src_files,
                    candidate_assets: asset_files,
                    grants: PreviewGrants::default_minimal(),
                    viewport: ViewportTransform::default(),
                },
                None,
            )
            .unwrap();
            av.observe().unwrap();
            av.close();
        }
        all_records.push(BackendRunRecord {
            project_id: (*name).into(),
            backend: "av".into(),
            source_hashes: pkg_manifest.files.clone(),
            uses_av_fallback: false,
            oracle_summary: "av ok".into(),
            platform: "windows-x86_64".into(),
        });

        // 2. AC backend
        let ac_dir = tmp.path().join(format!("three_ac_{name}"));
        let m_ac =
            build_ac_output(&make_request(pkg_dir.clone(), ac_dir, OutputBackend::Ac)).unwrap();
        all_records.push(BackendRunRecord {
            project_id: (*name).into(),
            backend: "ac".into(),
            source_hashes: m_ac.source_hashes,
            uses_av_fallback: m_ac.uses_av_fallback,
            oracle_summary: "ac ok".into(),
            platform: "windows-x86_64".into(),
        });

        // 3. A2R backend
        let a2r_dir = tmp.path().join(format!("three_a2r_{name}"));
        let m_a2r =
            build_a2r_output(&make_request(pkg_dir.clone(), a2r_dir, OutputBackend::A2r)).unwrap();
        all_records.push(BackendRunRecord {
            project_id: (*name).into(),
            backend: "a2r".into(),
            source_hashes: m_a2r.source_hashes,
            uses_av_fallback: m_a2r.uses_av_fallback,
            oracle_summary: "a2r ok".into(),
            platform: "windows-x86_64".into(),
        });
    }

    let three = ThreeBackendReceipt::assemble(
        "windows-x86_64",
        PhaseStatus::Passed {
            details: "AV".into(),
        },
        PhaseStatus::Passed {
            details: "AC".into(),
        },
        PhaseStatus::Passed {
            details: "A2R".into(),
        },
        all_records,
    )
    .expect("FORGE-OUTPUTS-3/1 valid across all 4 projects and 3 backends");
    assert_eq!(three.format, "FORGE-OUTPUTS-3/1");
}

#[test]
fn v_output_clean() {
    let tmp = TempDir::new().unwrap();
    let pkg_notes = export_widget_pkg(tmp.path(), "clean_notes", notes_bound_src());
    let pkg_village = export_widget_pkg(tmp.path(), "clean_village", village_bound_src());

    let out_notes_ac = tmp.path().join("clean_notes_ac");
    let out_notes_a2r = tmp.path().join("clean_notes_a2r");
    let out_village_ac = tmp.path().join("clean_village_ac");
    let out_village_a2r = tmp.path().join("clean_village_a2r");

    build_ac_output(&make_request(
        pkg_notes.clone(),
        out_notes_ac.clone(),
        OutputBackend::Ac,
    ))
    .unwrap();
    build_a2r_output(&make_request(
        pkg_notes.clone(),
        out_notes_a2r.clone(),
        OutputBackend::A2r,
    ))
    .unwrap();
    build_ac_output(&make_request(
        pkg_village.clone(),
        out_village_ac.clone(),
        OutputBackend::Ac,
    ))
    .unwrap();
    build_a2r_output(&make_request(
        pkg_village.clone(),
        out_village_a2r.clone(),
        OutputBackend::A2r,
    ))
    .unwrap();

    // Remove source packages completely and run in cold directories free of any Forge/model data.
    fs::remove_dir_all(&pkg_notes).unwrap();
    fs::remove_dir_all(&pkg_village).unwrap();
    for dir in [
        &out_notes_ac,
        &out_notes_a2r,
        &out_village_ac,
        &out_village_a2r,
    ] {
        assert_clean_output_tree(dir).unwrap();
    }

    verify_notes_oracle_ac(&AcWidgetRunner::load_cold(&out_notes_ac).unwrap());
    verify_notes_oracle_a2r(&A2rWidgetRunner::load_cold(&out_notes_a2r).unwrap());
    verify_village_oracle_ac(&AcWidgetRunner::load_cold(&out_village_ac).unwrap());
    verify_village_oracle_a2r(&A2rWidgetRunner::load_cold(&out_village_a2r).unwrap());
}

#[test]
fn v_output_pending() {
    let tmp = TempDir::new().unwrap();
    let pkg_bound = export_widget_pkg(tmp.path(), "v_bound", village_bound_src());
    let pkg_unbound = export_widget_pkg(tmp.path(), "v_unbound", &village_unbound_src());

    let out_ac = tmp.path().join("pending_ac");
    let out_a2r = tmp.path().join("pending_a2r");

    // 1. Produce runnable prior versions first
    build_ac_output(&make_request(
        pkg_bound.clone(),
        out_ac.clone(),
        OutputBackend::Ac,
    ))
    .unwrap();
    build_a2r_output(&make_request(
        pkg_bound.clone(),
        out_a2r.clone(),
        OutputBackend::A2r,
    ))
    .unwrap();

    // 2. Exporting project with reachable unbound EnterGame slot MUST fail before build on both AC and A2R,
    // identifying page, object, and action while leaving prior runnable outputs untouched!
    let err_ac = build_ac_output(&make_request(
        pkg_unbound.clone(),
        out_ac.clone(),
        OutputBackend::Ac,
    ))
    .unwrap_err();
    assert!(matches!(
        err_ac,
        OutputError::Gate(GateError::UnboundCreationSlot(ref d)) if d.action == "EnterGame"
    ));
    let err_a2r = build_a2r_output(&make_request(
        pkg_unbound,
        out_a2r.clone(),
        OutputBackend::A2r,
    ))
    .unwrap_err();
    assert!(matches!(
        err_a2r,
        OutputError::Gate(GateError::UnboundCreationSlot(ref d)) if d.action == "EnterGame"
    ));

    // Prior runnable outputs still work!
    verify_village_oracle_ac(&AcWidgetRunner::load_cold(&out_ac).unwrap());
    verify_village_oracle_a2r(&A2rWidgetRunner::load_cold(&out_a2r).unwrap());

    // 3. After binding slot in new revision, both AC and A2R rebuild and pass!
    build_ac_output(&make_request(
        pkg_bound.clone(),
        out_ac.clone(),
        OutputBackend::Ac,
    ))
    .unwrap();
    build_a2r_output(&make_request(
        pkg_bound,
        out_a2r.clone(),
        OutputBackend::A2r,
    ))
    .unwrap();
    verify_village_oracle_ac(&AcWidgetRunner::load_cold(&out_ac).unwrap());
    verify_village_oracle_a2r(&A2rWidgetRunner::load_cold(&out_a2r).unwrap());
}
