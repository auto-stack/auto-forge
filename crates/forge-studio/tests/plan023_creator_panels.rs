use agp::host::iced_surface::SurfaceUi;
use forge_agent::{
    AgentPort, CancelToken, ContextSnapshot, Proposal, ProposalFilePatch, ProviderReply,
    ReplayProvider, ReplayStep, TargetScope,
};
use forge_app::ScopeTier;
use forge_project::{export_source_package, verify_source_package, FileEditKind};
use forge_studio::compositor::StudioShell;
use forge_studio::file_dialog::FileDialogPort;
use forge_studio::launcher::LauncherMsg;
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::workbench::WorkbenchTab;
use forge_studio::{StudioCliArgs, StudioCompositor, StudioRuntime};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

fn run_on_big_stack(name: &str, f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .expect("spawn test thread");
    handle.join().unwrap();
}

fn write_counter_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/main.at"),
        r#"widget App {
    model {
        var count int = 0
    }
    msg {
        Inc
    }
    on {
        .Inc -> {
            .count += 1
        }
    }
    view {
        col {
            text `Count: ${.count}`
            button "Increment" { onclick: .Inc }
        }
    }
}
"#,
    )
    .unwrap();
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

const SCENE3D_DUAL_BEACON_SRC: &str = r#"use std.age_math3d.Mat4
use std.age_math3d.Vec3

fn orb_xform(i int, t float) Mat4 {
    let fi = i as float
    let pos = math3d.vec3((fi - 1.5) * 1.3, 0.35 * math3d.sin(t + fi), 0.0)
    return math3d.mat4_from_trs(pos, math3d.quat_identity(), math3d.vec3_one())
}

node DualBeaconScene {
    msg { Sunset }
    model {
        var sun_y float = 0.8
        var fog_far float = 26.0
        var pt_energy float = 3.5
        var north_y float = 0.25
        var south_y float = 0.0
    }
    on {
        .Sunset -> {
            .sun_y = 0.15
            .fog_far = 14.0
            .pt_energy = 8.0
            .north_y = 1.15
            .south_y = 0.65
        }
    }
    view-3d {
        camera3d cam {
            eye: (0.0, 2.8, 7.5)
            target: (0.0, 0.0, 0.0)
            fov: 48.0
        }
        directionalLight sun {
            direction: (0.5, .sun_y, 0.6)
            color: (1.0, 0.95, 0.85)
            energy: 1.6
        }
        primitive3d beacon_north {
            kind: "cylinder"
            radius: 0.42
            height: 1.4
            position: (-2.2, .north_y, -0.4)
            color: (0.95, 0.55, 0.2)
            metallic: 0.4
            roughness: 0.3
        }
        primitive3d beacon_south {
            kind: "cylinder"
            radius: 0.42
            height: 1.4
            position: (2.2, .south_y, -0.4)
            color: (0.25, 0.75, 0.95)
            metallic: 0.4
            roughness: 0.3
        }
    }
}
"#;

#[test]
fn v_source_editor_save_diag_jump_and_undo() {
    run_on_big_stack("v_source_editor_save_diag_jump_and_undo", || {
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("counter_editor");
        write_counter_project(&proj_dir);
        let original_src = fs::read_to_string(proj_dir.join("src/main.at")).unwrap();

        let mut rt = StudioRuntime::open(&proj_dir, 960, 640).unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleWorkbench)
            .unwrap();
        assert_eq!(rt.workbench.tab, WorkbenchTab::Files);
        assert_eq!(rt.workbench.editor_rel_path.as_deref(), Some("src/main.at"));
        assert!(rt.workbench.editor_buffer.contains("Count: ${.count}"));

        // Step 1: Write broken syntax and attempt Save -> rejected cleanly, live & disk intact.
        let broken_src = original_src.replace("text `Count: ${.count}`", "text {{{ broken syntax");
        rt.handle_overlay_msg(StudioOverlayMsg::SourceEditorChanged(broken_src.clone()))
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::SourceEditorSave)
            .unwrap();

        assert!(
            !rt.workbench.diagnostics.is_empty(),
            "expected structured diagnostic for broken syntax"
        );
        let diag = rt.workbench.diagnostics[0].clone();
        assert_eq!(diag.rel_path, "src/main.at");
        assert!(diag.line >= 1);
        assert!(rt.workbench.editor_error.is_some());
        assert_eq!(
            fs::read_to_string(proj_dir.join("src/main.at")).unwrap(),
            original_src,
            "broken source must NOT touch authoritative file on disk"
        );
        assert!(
            rt.product_ui.texts.iter().any(|t| t.contains("Count: 0")),
            "live preview must keep prior valid product running"
        );

        // Step 2: Switch to Diagnostics tab and click diagnostic item to jump back to Files + line.
        rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(
            WorkbenchTab::Diagnostics,
        ))
        .unwrap();
        assert_eq!(rt.workbench.tab, WorkbenchTab::Diagnostics);
        rt.handle_overlay_msg(StudioOverlayMsg::JumpToDiagnostic(0))
            .unwrap();
        assert_eq!(rt.workbench.tab, WorkbenchTab::Files);
        assert_eq!(rt.workbench.editor_rel_path.as_deref(), Some("src/main.at"));
        assert_eq!(rt.workbench.editor_focus_line, Some(diag.line));
        assert_eq!(
            rt.workbench.editor_buffer, broken_src,
            "jumping to diagnostic keeps unsaved buffer for quick correction"
        );

        assert_eq!(
            rt.overlay_ui.source_editor.0.cursor().position.line,
            diag.line
                .saturating_sub(1)
                .min(rt.overlay_ui.source_editor.0.line_count() - 1)
        );
        // A second jump in a long, unsaved draft must scroll to the target.
        rt.handle_overlay_msg(StudioOverlayMsg::SourceEditorChanged(format!(
            "{}{broken_src}",
            "// extra line\n".repeat(36)
        )))
        .unwrap();
        rt.workbench.diagnostics[0].line = 34;
        rt.handle_overlay_msg(StudioOverlayMsg::JumpToDiagnostic(0))
            .unwrap();
        assert_eq!(rt.overlay_ui.source_editor.0.cursor().position.line, 33);
        assert!(rt.workbench.editor_dirty);
        let mut comp = StudioCompositor::new(960, 640, 1.).unwrap();
        assert!(comp
            .studio_surface
            .widget_bounds(
                &rt.overlay_ui,
                iced_wgpu::core::widget::Id::from("source-line-34")
            )
            .is_some());

        // Step 3: Fix syntax cleanly, Save -> disk + live product updated, diagnostics cleared.
        let fixed_src = original_src.replace("Count: ${.count}", "EditedCount: ${.count}");
        rt.handle_overlay_msg(StudioOverlayMsg::SourceEditorChanged(fixed_src.clone()))
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::SourceEditorSave)
            .unwrap();
        assert!(
            rt.workbench.diagnostics.is_empty(),
            "diagnostics must clear after clean save: {:?}",
            rt.workbench.diagnostics
        );
        assert!(rt.workbench.editor_error.is_none());
        assert_eq!(
            fs::read_to_string(proj_dir.join("src/main.at")).unwrap(),
            fixed_src
        );
        assert!(
            rt.product_ui
                .texts
                .iter()
                .any(|t| t.contains("EditedCount: 0")),
            "live preview must reflect newly saved source, got {:?}",
            rt.product_ui.texts
        );

        // Step 4: Undo -> restores exact original source & live output cleanly.
        rt.handle_overlay_msg(StudioOverlayMsg::Undo).unwrap();
        assert_eq!(
            fs::read_to_string(proj_dir.join("src/main.at")).unwrap(),
            original_src
        );
        assert!(rt.workbench.editor_buffer.contains("Count: ${.count}"));
        assert!(rt.product_ui.texts.iter().any(|t| t.contains("Count: 0")));
        rt.session.close();
    });
}

#[test]
fn hierarchy_tracks_exact_widget_keys_with_duplicate_labels() {
    run_on_big_stack(
        "hierarchy_tracks_exact_widget_keys_with_duplicate_labels",
        || {
            let tmp = TempDir::new().unwrap();
            write_counter_project(tmp.path());
            let path = tmp.path().join("src/main.at");
            let source = fs::read_to_string(&path).unwrap().replace(
            r#"button "Increment" { onclick: .Inc }"#,
            "button \"Increment\" { onclick: .Inc }\n            button \"Increment\" { onclick: .Inc }",
        );
            fs::write(&path, source).unwrap();
            let mut rt = StudioRuntime::open(tmp.path(), 1024, 640).unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(
                WorkbenchTab::Hierarchy,
            ))
            .unwrap();
            let rows: Vec<_> = rt
                .workbench
                .hierarchy_nodes
                .iter()
                .enumerate()
                .filter(|(_, node)| node.kind_tag == "UI/button")
                .map(|(idx, node)| (idx, node.line, node.source_key.clone().unwrap()))
                .collect();
            assert_eq!(rows.len(), 2);
            assert_ne!(rows[0].2, rows[1].2);
            assert_eq!(rows[1].1, rows[0].1 + 1);
            rt.handle_overlay_msg(StudioOverlayMsg::SelectHierarchyNode(rows[1].0))
                .unwrap();
            assert_eq!(rt.session.validate_current_selection().unwrap(), rows[1].2);
            assert_eq!(rt.authoring.fields[0].key, rows[1].2);
            assert_eq!(rt.workbench.selected_hierarchy_idx, Some(rows[1].0));
            rt.session.close();
        },
    );
}

#[test]
fn v_hierarchy_selects_and_highlights_node() {
    run_on_big_stack("v_hierarchy_selects_and_highlights_node", || {
        // 2D scene hierarchy selection -> Inspector + Canvas2d highlight sync.
        let tmp2d = TempDir::new().unwrap();
        let dir2d = tmp2d.path().join("topdown2d");
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/plan003/topdown-2d");
        copy_dir_recursive(&fixture, &dir2d);

        let mut rt2d = StudioRuntime::open(&dir2d, 1024, 640).unwrap();
        rt2d.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(
            WorkbenchTab::Hierarchy,
        ))
        .unwrap();
        let lantern_idx = rt2d
            .workbench
            .hierarchy_nodes
            .iter()
            .position(|n| n.instance_name == "lantern_a")
            .unwrap_or_else(|| {
                panic!(
                    "expected lantern_a in 2D hierarchy, got {:?}",
                    rt2d.workbench.hierarchy_nodes
                )
            });
        rt2d.handle_overlay_msg(StudioOverlayMsg::SelectHierarchyNode(lantern_idx))
            .unwrap();
        assert_eq!(rt2d.selected_instance_name(), Some("lantern_a"));
        assert_eq!(
            rt2d.product_ui.selected_instance.as_deref(),
            Some("lantern_a")
        );
        assert!(rt2d.session.inspector.is_some());
        rt2d.session.close();

        // 3D scene hierarchy selection -> beacon_south highlighted & inspected.
        let tmp3d = TempDir::new().unwrap();
        let dir3d = tmp3d.path().join("dual_beacon_3d");
        fs::create_dir_all(dir3d.join("src")).unwrap();
        fs::write(
            dir3d.join("pac.at"),
            "name: \"dual-beacon-3d\"\nversion: \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(dir3d.join("src/main.at"), SCENE3D_DUAL_BEACON_SRC).unwrap();

        let mut rt3d = StudioRuntime::open(&dir3d, 1024, 640).unwrap();
        rt3d.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(
            WorkbenchTab::Hierarchy,
        ))
        .unwrap();
        let beacon_idx = rt3d
            .workbench
            .hierarchy_nodes
            .iter()
            .position(|n| n.instance_name == "beacon_south")
            .unwrap_or_else(|| {
                panic!(
                    "expected beacon_south in 3D hierarchy, got {:?}",
                    rt3d.workbench.hierarchy_nodes
                )
            });
        rt3d.handle_overlay_msg(StudioOverlayMsg::SelectHierarchyNode(beacon_idx))
            .unwrap();
        assert_eq!(rt3d.selected_instance_name(), Some("beacon_south"));
        assert!(rt3d.session.inspector.is_some());
        rt3d.session.close();
    });
}

#[test]
fn v_ai_scope_selector_and_memory_manager() {
    run_on_big_stack("v_ai_scope_selector_and_memory_manager", || {
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("counter_scope_mem");
        write_counter_project(&proj_dir);
        let original_src = fs::read_to_string(proj_dir.join("src/main.at")).unwrap();

        let provider_calls = Arc::new(AtomicUsize::new(0));
        let seen_rule_confirmed = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&provider_calls);
        let rule_ref = Arc::clone(&seen_rule_confirmed);

        let provider = Arc::new(ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(
            move |job_id: &str, ctx: &ContextSnapshot, _cancel: &CancelToken| {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                if matches!(
                    ctx.scope,
                    TargetScope::GeneratorRule {
                        confirmed: true,
                        ..
                    }
                ) {
                    rule_ref.fetch_add(1, Ordering::SeqCst);
                }
                Ok(ProviderReply::Proposed(Proposal {
                    job_id: job_id.to_string(),
                    base_revision: ctx.base_revision.clone(),
                    context_hash: ctx.context_hash.clone(),
                    scope: ctx.scope.clone(),
                    edits: vec![ProposalFilePatch {
                        rel_path: "src/main.at".into(),
                        kind: FileEditKind::Modify,
                        new_content: original_src.replace("Increment", "Rule Updated"),
                    }],
                    assets: vec![],
                    explanation: "Apply generator rule change".into(),
                    requested_tools: vec![],
                    requested_grants: vec![],
                }))
            },
        ))]));

        let mut rt = StudioRuntime::open(&proj_dir, 1024, 640).unwrap();
        rt.set_provider_override(provider as Arc<dyn AgentPort>);

        // Switch AI bar to GeneratorRule and ask AI -> confirmation gate must block dispatch.
        rt.workbench.sync_hierarchy(&mut rt.session);
        let button = rt
            .workbench
            .hierarchy_nodes
            .iter()
            .position(|node| node.kind_tag == "UI/button")
            .expect("button in the source hierarchy");
        rt.select_hierarchy_node(button);
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::SetAiScopeTier(ScopeTier::GeneratorRule))
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::AiPromptChanged(
            "Rename button via generator rule".into(),
        ))
        .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::AskAi).unwrap();

        assert_eq!(
            provider_calls.load(Ordering::SeqCst),
            0,
            "provider must NOT run before explicit scope confirmation"
        );
        let modal = rt
            .authoring
            .scope_modal
            .as_ref()
            .expect("scope confirmation modal must open for Rule tier");
        assert!(modal.preview.requires_confirmation);

        rt.handle_overlay_msg(StudioOverlayMsg::ConfirmScope)
            .unwrap();
        rt.wait_background_jobs(Duration::from_secs(30));
        assert_eq!(provider_calls.load(Ordering::SeqCst), 1);
        assert_eq!(seen_rule_confirmed.load(Ordering::SeqCst), 1);
        assert!(rt.authoring.pending_proposal.is_some());
        rt.handle_overlay_msg(StudioOverlayMsg::RejectAiProposal)
            .unwrap();

        // Now test Workbench -> Memory CRUD + persistence + strict export isolation.
        rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(WorkbenchTab::Memory))
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::MemoryNewDraftChanged(
            "Prefer high contrast cyan theme".into(),
        ))
        .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::AddMemoryEntry)
            .unwrap();
        assert_eq!(rt.workbench.memory_entries.len(), 1);
        assert_eq!(
            rt.workbench.memory_entries[0].text,
            "Prefer high contrast cyan theme"
        );

        let mem_disk = fs::read_to_string(proj_dir.join(".forge/memory.json")).unwrap();
        assert!(mem_disk.contains("Prefer high contrast cyan theme"));

        rt.handle_overlay_msg(StudioOverlayMsg::MemoryEntryDraftChanged(
            0,
            "Prefer high contrast amber theme".into(),
        ))
        .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::SaveMemoryEntry(0))
            .unwrap();
        assert_eq!(
            rt.workbench.memory_entries[0].text,
            "Prefer high contrast amber theme"
        );
        let mem_disk_updated = fs::read_to_string(proj_dir.join(".forge/memory.json")).unwrap();
        assert!(mem_disk_updated.contains("Prefer high contrast amber theme"));

        // Verify `.forge/memory.json` never appears in Workbench Files or exported source packages.
        assert!(
            !rt.workbench
                .files
                .iter()
                .any(|f| f.rel_path.contains(".forge")),
            ".forge/ files must remain excluded from project file list"
        );
        let pkg_dir = tmp.path().join("exported_pkg");
        export_source_package(&rt.session.project, &BTreeMap::new(), &[], &pkg_dir).unwrap();
        verify_source_package(&pkg_dir).unwrap();
        assert!(
            !pkg_dir.join(".forge").exists(),
            ".forge metadata must never leak into exported source packages"
        );

        rt.handle_overlay_msg(StudioOverlayMsg::DeleteMemoryEntry(0))
            .unwrap();
        assert!(rt.workbench.memory_entries.is_empty());
        let mem_disk_empty = fs::read_to_string(proj_dir.join(".forge/memory.json")).unwrap();
        assert!(!mem_disk_empty.contains("Prefer high contrast amber theme"));
        rt.session.close();
    });
}

struct StubFileDialog {
    picked_file: PathBuf,
    picked_folder: PathBuf,
    file_calls: AtomicUsize,
    folder_calls: AtomicUsize,
}

impl FileDialogPort for StubFileDialog {
    fn pick_open_file(&self, _title: &str, _filters: &[(&str, &str)]) -> Option<PathBuf> {
        self.file_calls.fetch_add(1, Ordering::SeqCst);
        Some(self.picked_file.clone())
    }

    fn pick_folder(&self, _title: &str) -> Option<PathBuf> {
        self.folder_calls.fetch_add(1, Ordering::SeqCst);
        Some(self.picked_folder.clone())
    }
}

#[test]
fn v_native_dialog_browse_fills_inputs() {
    run_on_big_stack("v_native_dialog_browse_fills_inputs", || {
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("browse_counter");
        write_counter_project(&proj_dir);
        let fake_asset = tmp.path().join("hero.png");
        let fake_export_dir = tmp.path().join("dist_out");

        let stub = Arc::new(StubFileDialog {
            picked_file: fake_asset.clone(),
            picked_folder: fake_export_dir.clone(),
            file_calls: AtomicUsize::new(0),
            folder_calls: AtomicUsize::new(0),
        });

        let home_dir = tmp.path().join("studio_home");
        let args = StudioCliArgs {
            home: Some(home_dir),
            project: None,
            script: None,
            smoke_frames: None,
            smoke_out: None,
            report: None,
            replay_provider: None,
            width: 960,
            height: 640,
        };
        let mut compositor = StudioCompositor::new(960, 640, 1.0).unwrap();
        let mut shell = StudioShell::open_from_args(&args).unwrap();
        shell.set_file_dialog_port(stub.clone());

        // 1. Launcher Browse Folder fills `open_project_path`.
        shell.launcher_ui.update(LauncherMsg::BrowseOpenPath);
        shell.process_pending_commands(&mut compositor);
        assert_eq!(
            shell.launcher_ui.open_project_path,
            fake_export_dir.to_string_lossy()
        );
        assert_eq!(stub.folder_calls.load(Ordering::SeqCst), 1);

        // 2. Inside StudioRuntime: Assets Browse File + Export Dir Browse Folder.
        shell
            .open_project_workspace(&proj_dir, &mut compositor)
            .unwrap();
        let rt = shell.runtime.as_mut().expect("workspace open");
        rt.handle_overlay_msg(StudioOverlayMsg::BrowseAssetFile)
            .unwrap();
        assert_eq!(rt.workbench.asset_source_path, fake_asset.to_string_lossy());
        assert_eq!(stub.file_calls.load(Ordering::SeqCst), 1);

        rt.handle_overlay_msg(StudioOverlayMsg::ToggleExportModal)
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::BrowseExportDir)
            .unwrap();
        assert_eq!(
            rt.export_modal.output_dir,
            fake_export_dir.to_string_lossy()
        );
        assert_eq!(stub.folder_calls.load(Ordering::SeqCst), 2);
        shell.close();
    });
}
