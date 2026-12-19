use forge_agent::{
    AgentError, AgentPort, CancelToken, ContextSnapshot, Proposal, ProposalFilePatch,
    ProviderReply, StreamEvent,
};
use forge_app::InteractionMode;
use forge_project::FileEditKind;
use forge_runtime::view3d_gpu::GizmoAxis3d;
use forge_studio::canvas2d::{gizmo_2d_handle_point, hit_test_gizmo_2d, GizmoAxis};
use forge_studio::editor_highlight::{at_highlight_format, tokenize_at_line, AtTokenKind};
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::workbench::WorkbenchTab;
use forge_studio::{StudioCompositor, StudioRuntime};
use iced::Size;
use iced_wgpu::core::widget::Id;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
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
fn v_2d_gizmo_drag_updates_source_and_undo() {
    run_on_big_stack("v_2d_gizmo_drag_updates_source_and_undo", || {
        let tmp = TempDir::new().unwrap();
        let dir2d = tmp.path().join("topdown2d_gizmo");
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/plan003/topdown-2d");
        copy_dir_recursive(&fixture, &dir2d);
        let orig_src = fs::read_to_string(dir2d.join("src/main.at")).unwrap();

        let mut rt = StudioRuntime::open(&dir2d, 1024, 640).unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::SetMode(InteractionMode::Edit))
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(
            WorkbenchTab::Hierarchy,
        ))
        .unwrap();
        let lantern_idx = rt
            .workbench
            .hierarchy_nodes
            .iter()
            .position(|n| n.instance_name == "lantern_a")
            .expect("lantern_a in hierarchy");
        rt.handle_overlay_msg(StudioOverlayMsg::SelectHierarchyNode(lantern_idx))
            .unwrap();
        assert!(rt.product_ui.show_gizmo);

        // Verify gizmo handle hit testing matches X/Y/Free handles.
        let bounds = Size::new(rt.session.viewport.width, rt.session.viewport.height);
        let x_pt = gizmo_2d_handle_point(
            &rt.product_ui.scene_shapes,
            Some("lantern_a"),
            &rt.session.viewport,
            bounds,
            GizmoAxis::X,
        )
        .expect("2D X gizmo handle");
        assert_eq!(
            hit_test_gizmo_2d(
                &rt.product_ui.scene_shapes,
                Some("lantern_a"),
                &rt.session.viewport,
                bounds,
                [x_pt.x, x_pt.y],
            ),
            Some(GizmoAxis::X)
        );
        assert!(rt.begin_2d_gizmo_drag([x_pt.x, x_pt.y]).is_some());

        // Drag X handle by +1.5 world units -> commit `SetTuple2(6.00, 2.00)` -> Undo.
        let next = rt.drag_2d_gizmo(GizmoAxis::X, [1.5, 0.0]).unwrap();
        assert!((next[0] - 6.0).abs() < 0.02);
        let edited_src = fs::read_to_string(dir2d.join("src/main.at")).unwrap();
        assert!(
            edited_src.contains("(6.00, 2.00)"),
            "expected updated lantern_a position in src/main.at, got:\n{edited_src}"
        );

        rt.handle_overlay_msg(StudioOverlayMsg::Undo).unwrap();
        let restored_src = fs::read_to_string(dir2d.join("src/main.at")).unwrap();
        assert_eq!(restored_src, orig_src);
        rt.session.close();
    });
}

#[test]
fn v_3d_gizmo_axis_drag_updates_source_and_undo() {
    run_on_big_stack("v_3d_gizmo_axis_drag_updates_source_and_undo", || {
        let tmp = TempDir::new().unwrap();
        let dir3d = tmp.path().join("dual_beacon_gizmo");
        fs::create_dir_all(dir3d.join("src")).unwrap();
        fs::write(
            dir3d.join("pac.at"),
            "name: \"dual-beacon-3d\"\nversion: \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(dir3d.join("src/main.at"), SCENE3D_DUAL_BEACON_SRC).unwrap();

        let mut rt = StudioRuntime::open(&dir3d, 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::SetMode(InteractionMode::Edit))
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(
            WorkbenchTab::Hierarchy,
        ))
        .unwrap();
        let beacon_idx = rt
            .workbench
            .hierarchy_nodes
            .iter()
            .position(|n| n.instance_name == "beacon_north")
            .expect("beacon_north in 3D hierarchy");
        rt.handle_overlay_msg(StudioOverlayMsg::SelectHierarchyNode(beacon_idx))
            .unwrap();

        comp.sync_view3d(&rt).unwrap();
        let v3d = comp.view3d.as_mut().unwrap();
        v3d.render_gpu_frame().unwrap();
        let x_screen = v3d
            .gizmo_axis_screen_point(GizmoAxis3d::X)
            .expect("3D X axis gizmo handle projected on screen");
        assert_eq!(v3d.hit_test_gizmo_3d(x_screen), Some(GizmoAxis3d::X));

        let next = comp
            .drag_3d_gizmo_axis(
                &mut rt,
                GizmoAxis3d::X,
                x_screen,
                [x_screen[0] + 64.0, x_screen[1]],
            )
            .unwrap();
        assert!(
            (next[0] - (-2.2)).abs() > 0.15,
            "expected measurable X movement, got {next:?}"
        );
        let updated_src = fs::read_to_string(dir3d.join("src/main.at")).unwrap();
        assert!(
            updated_src.contains(".north_y"),
            "untouched reactive Y expression `.north_y` must be preserved:\n{updated_src}"
        );
        assert!(
            !updated_src.contains("(-2.2, .north_y, -0.4)"),
            "position X coordinate should be updated in src/main.at"
        );

        rt.handle_overlay_msg(StudioOverlayMsg::Undo).unwrap();
        let restored_src = fs::read_to_string(dir3d.join("src/main.at")).unwrap();
        assert_eq!(restored_src, SCENE3D_DUAL_BEACON_SRC);
        comp.clear_view3d();
        rt.session.close();
    });
}

#[test]
fn v_source_editor_syntax_highlight_and_line_gutter() {
    run_on_big_stack("v_source_editor_syntax_highlight_and_line_gutter", || {
        // 1. Validate tokenizer & colors across Auto constructs.
        let sample = r#"// player config
node Hero {
    model { var hp int = 100 }
    view-2d { shape2d body { kind: "quad" } }
    on { .Hit -> { .hp = .hp - 1 } }
}"#;
        let all_tokens: Vec<(AtTokenKind, &str)> = sample
            .lines()
            .flat_map(|line| {
                tokenize_at_line(line)
                    .into_iter()
                    .map(move |(r, k)| (k, &line[r]))
            })
            .collect();
        assert!(all_tokens.iter().any(|(k, _)| *k == AtTokenKind::Comment));
        assert!(all_tokens
            .iter()
            .any(|(k, w)| *k == AtTokenKind::Keyword && *w == "node"));
        assert!(all_tokens
            .iter()
            .any(|(k, w)| *k == AtTokenKind::TypeName && *w == "int"));
        assert!(all_tokens
            .iter()
            .any(|(k, w)| *k == AtTokenKind::SceneDecl && *w == "view-2d"));
        assert!(all_tokens
            .iter()
            .any(|(k, w)| *k == AtTokenKind::SceneDecl && *w == "shape2d"));
        assert!(all_tokens
            .iter()
            .any(|(k, w)| *k == AtTokenKind::StringLit && *w == "\"quad\""));
        assert!(all_tokens
            .iter()
            .any(|(k, w)| *k == AtTokenKind::Number && *w == "100"));
        assert!(all_tokens
            .iter()
            .any(|(k, w)| *k == AtTokenKind::FieldRef && *w == ".hp"));

        let theme = iced::Theme::Dark;
        assert_ne!(
            at_highlight_format(&AtTokenKind::Keyword, &theme).color,
            at_highlight_format(&AtTokenKind::StringLit, &theme).color
        );

        // 2. Render StudioOverlayUi on Files tab and verify gutter + editor widget bounds.
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("hl_counter");
        fs::create_dir_all(proj_dir.join("src")).unwrap();
        fs::write(
            proj_dir.join("src/main.at"),
            r#"widget App {
    model { var count int = 0 }
    msg { Inc }
    on { .Inc -> { .count += 1 } }
    view { col { text `Count: ${.count}` button "+" { onclick: .Inc } } }
}
"#,
        )
        .unwrap();

        let mut rt = StudioRuntime::open(&proj_dir, 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleWorkbench)
            .unwrap();
        comp.render_frame(
            &mut rt,
            &[],
            &[],
            iced_wgpu::core::mouse::Cursor::Unavailable,
        );
        let gutter_bounds = comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("source-line-gutter"))
            .expect("source-line-gutter must render in Files tab");
        let editor_bounds = comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("source-editor-input"))
            .expect("source-editor-input must render next to gutter");
        assert!(gutter_bounds.width > 10.0 && editor_bounds.width > 80.0);
        assert!(gutter_bounds.x < editor_bounds.x);
        // Check line starts against clicks in the actual text editor. A wrapped
        // continuation must not acquire an extra line number after scrolling.
        use agp::host::iced_surface::SurfaceUi;
        use iced::widget::text_editor::{Action, Motion};
        let surface = &mut comp.studio_surface;
        let ui = &mut rt.overlay_ui;
        let source = format!("{}\n{}last", "identifier ".repeat(14), "short\n".repeat(35));
        ui.update(StudioOverlayMsg::SourceEditorChanged(source));
        let line = |surface: &mut agp::host::iced_surface::IcedSurface,
                    ui: &forge_studio::studio_app::StudioOverlayUi,
                    n: usize| {
            surface.widget_bounds(ui, Id::from(format!("source-line-{n}")))
        };
        let first = line(surface, ui, 1).unwrap();
        let second = line(surface, ui, 2).unwrap();
        assert!(second.y - first.y >= 2. * first.height);
        ui.update(StudioOverlayMsg::SourceEditorAction(Action::Scroll {
            lines: 1,
        }));
        assert!(line(surface, ui, 1).is_none());
        let moved = line(surface, ui, 2).unwrap();
        assert!((second.y - moved.y - first.height).abs() < 1.);
        let pointer = iced_wgpu::core::Point::new(editor_bounds.x + 10., moved.center_y());
        use iced_wgpu::core::{mouse, Event};
        surface.frame(
            ui,
            &[
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ],
            mouse::Cursor::Available(pointer),
        );
        assert_eq!(ui.source_editor.0.cursor().position.line, 1);
        ui.update(StudioOverlayMsg::SourceEditorAction(Action::Move(
            Motion::DocumentEnd,
        )));
        assert!(line(surface, ui, 37).is_some());
        assert!(line(surface, ui, 2).is_none());
        ui.update(StudioOverlayMsg::SourceEditorChanged("new file".into()));
        assert!(line(surface, ui, 1).is_some());
        assert!(line(surface, ui, 2).is_none());
        rt.session.close();
    });
}

struct DiagFixCaptureProvider {
    captured_prompt: Arc<Mutex<String>>,
    fixed_content: String,
}

impl AgentPort for DiagFixCaptureProvider {
    fn name(&self) -> &str {
        "diag-fix-capture"
    }

    fn propose(
        &self,
        job_id: &str,
        ctx: &ContextSnapshot,
        user_prompt: &str,
        _cancel: &CancelToken,
        _on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderReply, AgentError> {
        *self.captured_prompt.lock().unwrap() = user_prompt.to_string();
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.to_string(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: "src/main.at".into(),
                kind: FileEditKind::Modify,
                new_content: self.fixed_content.clone(),
            }],
            assets: vec![],
            explanation: "Repaired syntax error cleanly".into(),
            requested_tools: vec![],
            requested_grants: vec![],
        }))
    }
}

#[test]
fn v_diagnostics_one_click_ai_fix_repairs_broken_source() {
    run_on_big_stack(
        "v_diagnostics_one_click_ai_fix_repairs_broken_source",
        || {
            let tmp = TempDir::new().unwrap();
            let proj_dir = tmp.path().join("ai_fix_counter");
            fs::create_dir_all(proj_dir.join("src")).unwrap();
            let valid_src = r#"widget App {
    model { var count int = 0 }
    msg { Inc }
    on { .Inc -> { .count += 1 } }
    view {
        col {
            text `Count: ${.count}`
            button "Inc" { onclick: .Inc }
        }
    }
}
"#;
            fs::write(proj_dir.join("src/main.at"), valid_src).unwrap();

            let captured_prompt: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
            let fixed_src = valid_src.replace("Count: ${.count}", "Fixed: ${.count}");

            let provider = Arc::new(DiagFixCaptureProvider {
                captured_prompt: Arc::clone(&captured_prompt),
                fixed_content: fixed_src.clone(),
            });

            let mut rt = StudioRuntime::open(&proj_dir, 1024, 640).unwrap();
            rt.set_provider_override(provider as Arc<dyn AgentPort>);
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleWorkbench)
                .unwrap();

            let broken_src = valid_src.replace("text `Count: ${.count}`", "text {{{ invalid");
            rt.handle_overlay_msg(StudioOverlayMsg::SourceEditorChanged(broken_src))
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::SourceEditorSave)
                .unwrap();
            assert!(!rt.workbench.diagnostics.is_empty());

            // Switch to Diagnostics and trigger one-click Ask AI to Fix.
            rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(
                WorkbenchTab::Diagnostics,
            ))
            .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::AskAiFixDiagnostics)
                .unwrap();
            assert!(rt.authoring.scope_modal.is_some());
            rt.handle_overlay_msg(StudioOverlayMsg::ConfirmScope)
                .unwrap();
            rt.wait_background_jobs(Duration::from_secs(30));

            let sent = captured_prompt.lock().unwrap().clone();
            assert!(sent.contains("src/main.at"), "prompt={sent}");
            assert!(sent.contains("invalid"), "prompt={sent}");
            assert!(rt.authoring.pending_proposal.is_some());

            rt.handle_overlay_msg(StudioOverlayMsg::AcceptAiProposal)
                .unwrap();
            assert!(rt.workbench.diagnostics.is_empty());
            assert_eq!(
                fs::read_to_string(proj_dir.join("src/main.at")).unwrap(),
                fixed_src
            );
            assert!(rt.product_ui.texts.iter().any(|t| t.contains("Fixed: 0")));
            rt.session.close();
        },
    );
}
