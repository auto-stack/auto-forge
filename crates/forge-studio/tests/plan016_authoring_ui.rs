use forge_agent::{Proposal, ProposalFilePatch, ProviderReply, ReplayProvider, ReplayStep};
use forge_project::{FileEditKind, SourceKey};
use forge_studio::studio_app::{StudioModeLabel, StudioOverlayMsg};
use forge_studio::workbench::WorkbenchTab;
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
use std::fs;
use std::path::Path;
use std::sync::Arc;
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

fn write_counter_project(dir: &Path) {
    fs::create_dir_all(dir.join("src/front")).unwrap();
    fs::write(
        dir.join("pac.at"),
        "name: \"authoring-counter\"\nversion: \"0.1.0\"\nscene: \"ui\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/front/app.at"),
        r#"widget App {
    msg { Inc }
    model {
        var step int = 1
        var count int = 0
    }
    view {
        col {
            text `Counter: ${.count} (step=${.step})`
            button "Increment" { onclick: .Inc }
        }
    }
    on {
        .Inc -> { .count += .step }
    }
}
"#,
    )
    .unwrap();
}

fn write_multitarget_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("pac.at"),
        "name: \"scope-cards\"\nversion: \"0.1.0\"\nscene: \"ui\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/app.at"),
        r#"widget App {
    msg { Pulse }
    model {
        var card_a_title str = "Card A"
        var card_b_title str = "Card B"
    }
    view {
        col {
            text `${.card_a_title} | ${.card_b_title}`
            button "Pulse" { onclick: .Pulse }
        }
    }
    on {
        .Pulse -> { .card_a_title = "Card A" }
    }
}
"#,
    )
    .unwrap();
}

fn dynamic_proposal_step(
    rel_path: &'static str,
    new_content: &'static str,
    explanation: &'static str,
) -> ReplayStep {
    ReplayStep::Dynamic(Box::new(move |job_id, ctx, _cancel| {
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.to_string(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: rel_path.to_string(),
                kind: FileEditKind::Modify,
                new_content: new_content.to_string(),
            }],
            assets: Vec::new(),
            explanation: explanation.to_string(),
            requested_tools: Vec::new(),
            requested_grants: Vec::new(),
        }))
    }))
}

#[test]
fn v_ui_editable_inspector_undo() {
    run_on_big_stack("v_ui_editable_inspector_undo", || {
        let tmp = TempDir::new().unwrap();
        write_counter_project(tmp.path());

        let mut rt = StudioRuntime::open(tmp.path(), 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        // The model field is not a visible widget. Select its exact source
        // key instead of relying on a miss on the canvas to pick a field.
        rt.handle_overlay_msg(StudioOverlayMsg::SetMode(forge_app::InteractionMode::Edit))
            .unwrap();
        let step = SourceKey::new(
            &rt.session.project.revision.project_id,
            "app",
            "App",
            vec![],
            vec!["model".into(), "step".into()],
        );
        rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(
            WorkbenchTab::Hierarchy,
        ))
        .unwrap();
        let selected = rt
            .workbench
            .hierarchy_nodes
            .iter()
            .position(|node| node.source_key.as_ref() == Some(&step))
            .expect("model.step in the source hierarchy");
        rt.handle_overlay_msg(StudioOverlayMsg::SelectHierarchyNode(selected))
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleInspector)
            .unwrap();
        assert_eq!(rt.session.validate_current_selection().unwrap(), step);
        assert_eq!(rt.authoring.fields[0].key, step);

        let actions = [
            StudioScriptAction::TypeInput {
                id: "inspector-input-0".into(),
                text: "5".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "inspector-apply-0".into(),
            },
        ];

        for (i, act) in actions.iter().enumerate() {
            comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
            let t = rt
                .execute_script_step(i, act, &mut comp.studio_surface)
                .unwrap();
            assert!(
                t.error.is_none(),
                "unexpected error at step {i}: {:?}",
                t.error
            );
        }
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        assert!(
            rt.session
                .project
                .source_files
                .get("src/front/app.at")
                .unwrap()
                .contains("var step int = 5"),
            "Inspector Apply must commit literal change to .at source"
        );
        assert!(
            rt.product_ui.texts.iter().any(|t| t.contains("step=5")),
            "Live product view must reflect step=5, got {:?}",
            rt.product_ui.texts
        );
        assert_eq!(rt.authoring.fields[0].value_text, "5");

        // Ctrl+Z Undo via keyboard shortcut.
        let t_undo = rt
            .execute_script_step(
                10,
                &StudioScriptAction::SendKey {
                    key: "z".into(),
                    ctrl: true,
                },
                &mut comp.studio_surface,
            )
            .unwrap();
        assert!(t_undo.error.is_none());
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(
            rt.session
                .project
                .source_files
                .get("src/front/app.at")
                .unwrap()
                .contains("var step int = 1"),
            "Ctrl+Z Undo must revert source step back to 1"
        );
        assert_eq!(rt.authoring.fields[0].value_text, "1");

        // Redo button restores step=5.
        let t_redo = rt
            .execute_script_step(
                11,
                &StudioScriptAction::ClickOverlayButton {
                    id: "action-redo".into(),
                },
                &mut comp.studio_surface,
            )
            .unwrap();
        assert!(t_redo.error.is_none());
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(
            rt.session
                .project
                .source_files
                .get("src/front/app.at")
                .unwrap()
                .contains("var step int = 5"),
            "Redo must re-apply step=5"
        );

        rt.session.close();
    });
}

#[test]
fn v_ui_ai_bar_preview_accept() {
    run_on_big_stack("v_ui_ai_bar_preview_accept", || {
        let tmp = TempDir::new().unwrap();
        write_counter_project(tmp.path());

        let mut rt = StudioRuntime::open(tmp.path(), 1024, 640).unwrap();
        let patched_src = r#"widget App {
    msg { Inc }
    model {
        var step int = 3
        var count int = 0
    }
    view {
        col {
            text `Counter: ${.count} (step=${.step})`
            button "Increment" { onclick: .Inc }
        }
    }
    on {
        .Inc -> { .count += .step }
    }
}
"#;
        rt.set_provider_override(Arc::new(ReplayProvider::new(vec![
            dynamic_proposal_step("src/front/app.at", patched_src, "Set counter step to 3"),
            dynamic_proposal_step("src/front/app.at", patched_src, "Set counter step to 3"),
        ])));
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        // Increment live counter before AI proposal so we can verify state preservation across Accept.
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let t_inc = rt
            .execute_script_step(
                0,
                &StudioScriptAction::ClickProduct {
                    norm_x: 0.25,
                    norm_y: 0.35,
                    label: None,
                    event_name: Some("Inc".into()),
                },
                &mut comp.studio_surface,
            )
            .unwrap();
        assert_eq!(t_inc.product_events_after, 1);
        assert_eq!(
            rt.product_ui.states.get("count").map(String::as_str),
            Some("1")
        );

        // Submit AI prompt -> shows proposal & diffs -> Reject must leave project untouched.
        assert!(!rt.overlay_drawn());
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
            .unwrap();
        assert!(rt.overlay_drawn());
        for (idx, act) in [
            StudioScriptAction::TypeInput {
                id: "ai-prompt-input".into(),
                text: "Increase step to 3".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "ai-ask-btn".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "scope-confirm-btn".into(),
            },
        ]
        .iter()
        .enumerate()
        {
            comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
            let t = rt
                .execute_script_step(idx + 1, act, &mut comp.studio_surface)
                .unwrap();
            assert!(t.error.is_none());
        }
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        let prop = rt
            .authoring
            .pending_proposal
            .as_ref()
            .expect("proposal staged in AI bar");
        assert_eq!(prop.affected_files, vec!["src/front/app.at"]);
        assert!(prop
            .diffs
            .iter()
            .flat_map(|d| d.lines.iter())
            .any(|l| l.prefix == '+' && l.text.contains("var step int = 3")));

        let rev_before_reject = rt.session.project.revision.seq;
        rt.execute_script_step(
            3,
            &StudioScriptAction::ClickOverlayButton {
                id: "ai-reject-btn".into(),
            },
            &mut comp.studio_surface,
        )
        .unwrap();
        assert!(rt.authoring.pending_proposal.is_none());
        assert_eq!(rt.session.project.revision.seq, rev_before_reject);
        assert!(rt
            .session
            .project
            .source_files
            .get("src/front/app.at")
            .unwrap()
            .contains("var step int = 1"));

        // Re-submit and Accept -> source changes to step=3 while live count=1 stays preserved!
        rt.execute_script_step(
            4,
            &StudioScriptAction::ClickOverlayButton {
                id: "ai-ask-btn".into(),
            },
            &mut comp.studio_surface,
        )
        .unwrap();
        assert!(rt.authoring.scope_modal.is_some());
        rt.execute_script_step(
            5,
            &StudioScriptAction::ClickOverlayButton {
                id: "scope-confirm-btn".into(),
            },
            &mut comp.studio_surface,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(rt.authoring.pending_proposal.is_some());

        rt.execute_script_step(
            5,
            &StudioScriptAction::ClickOverlayButton {
                id: "ai-accept-btn".into(),
            },
            &mut comp.studio_surface,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        assert!(rt.authoring.pending_proposal.is_none());
        assert!(rt.session.project.revision.seq > rev_before_reject);
        assert!(rt
            .session
            .project
            .source_files
            .get("src/front/app.at")
            .unwrap()
            .contains("var step int = 3"));
        assert_eq!(
            rt.product_ui.states.get("count").map(String::as_str),
            Some("1"),
            "Accepting compatible AI proposal must preserve live count state"
        );

        rt.session.close();
    });
}

#[test]
fn v_ui_scope_confirm_modal() {
    run_on_big_stack("v_ui_scope_confirm_modal", || {
        let tmp = TempDir::new().unwrap();
        write_multitarget_project(tmp.path());

        let mut rt = StudioRuntime::open(tmp.path(), 1024, 640).unwrap();
        let patched_collection = r#"widget App {
    msg { Pulse }
    model {
        var card_a_title str = "Updated Card A"
        var card_b_title str = "Updated Card B"
    }
    view {
        col {
            text `${.card_a_title} | ${.card_b_title}`
            button "Pulse" { onclick: .Pulse }
        }
    }
    on {
        .Pulse -> { .card_a_title = "Card A" }
    }
}
"#;
        let patched_gen = r#"widget App {
    msg { Pulse }
    model {
        var card_a_title str = "Gen A"
        var card_b_title str = "Updated Card B"
    }
    view {
        col {
            text `${.card_a_title} | ${.card_b_title}`
            button "Pulse" { onclick: .Pulse }
        }
    }
    on {
        .Pulse -> { .card_a_title = "Card A" }
    }
}
"#;
        let provider = Arc::new(ReplayProvider::new(vec![
            dynamic_proposal_step("src/app.at", patched_collection, "Update collection titles"),
            dynamic_proposal_step("src/app.at", patched_gen, "Apply generator rule update"),
        ]));
        rt.set_provider_override(provider.clone());
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        let keys: Vec<String> = rt
            .session
            .project
            .source_index
            .entries
            .iter()
            .filter(|e| {
                e.key.member_path == ["model", "card_a_title"]
                    || e.key.member_path == ["model", "card_b_title"]
            })
            .map(|e| e.key.canonical())
            .collect();
        assert_eq!(keys.len(), 2);

        // 1. ExplicitCollection triggers modal and blocks provider call until confirmed.
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
            .unwrap();
        rt.execute_script_step(
            0,
            &StudioScriptAction::RequestScopedAi {
                prompt: "Update both card titles".into(),
                scope_kind: "collection".into(),
                targets: keys,
                rule_summary: None,
            },
            &mut comp.studio_surface,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let modal = rt
            .authoring
            .scope_modal
            .as_ref()
            .expect("collection confirmation modal must appear");
        assert!(modal.preview.requires_confirmation);
        assert!(modal
            .preview
            .affected_files
            .contains(&"src/app.at".to_string()));
        assert!(
            provider.recorded_prompts.lock().unwrap().is_empty(),
            "Provider must NOT run before scope confirmation"
        );

        rt.execute_script_step(
            1,
            &StudioScriptAction::ClickOverlayButton {
                id: "scope-confirm-btn".into(),
            },
            &mut comp.studio_surface,
        )
        .unwrap();
        assert!(rt.authoring.scope_modal.is_none());
        assert!(rt.authoring.pending_proposal.is_some());
        rt.execute_script_step(
            2,
            &StudioScriptAction::ClickOverlayButton {
                id: "ai-accept-btn".into(),
            },
            &mut comp.studio_surface,
        )
        .unwrap();
        // Both model titles are authorized. The Pulse handler must remain byte-for-byte intact.
        assert_eq!(
            rt.session.project.source_files["src/app.at"],
            patched_collection
        );

        let rule_target = rt
            .session
            .project
            .source_index
            .entries
            .iter()
            .find(|e| e.key.member_path == ["model", "card_a_title"])
            .expect("model.card_a_title")
            .key
            .canonical();

        // 2. GeneratorRule triggers modal and proceeds cleanly on Confirm.
        rt.execute_script_step(
            3,
            &StudioScriptAction::RequestScopedAi {
                prompt: "Update the generated Card A title".into(),
                scope_kind: "generator".into(),
                targets: vec![rule_target],
                rule_summary: Some("Affects the Card A title".into()),
            },
            &mut comp.studio_surface,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(rt.authoring.scope_modal.is_some());

        rt.execute_script_step(
            4,
            &StudioScriptAction::ClickOverlayButton {
                id: "scope-confirm-btn".into(),
            },
            &mut comp.studio_surface,
        )
        .unwrap();
        rt.execute_script_step(
            5,
            &StudioScriptAction::ClickOverlayButton {
                id: "ai-accept-btn".into(),
            },
            &mut comp.studio_surface,
        )
        .unwrap();
        assert_eq!(rt.session.project.source_files["src/app.at"], patched_gen);

        rt.session.close();
    });
}

#[test]
fn v_ui_play_mode_keyboard_isolation() {
    run_on_big_stack("v_ui_play_mode_keyboard_isolation", || {
        let tmp = TempDir::new().unwrap();
        write_counter_project(tmp.path());

        let mut rt = StudioRuntime::open(tmp.path(), 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        // Enter Play with a real authoring overlay open.
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleCommands)
            .unwrap();
        assert!(rt.overlay_drawn());
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let t_play = rt
            .execute_script_step(
                0,
                &StudioScriptAction::ClickOverlayButton {
                    id: "mode-play".into(),
                },
                &mut comp.studio_surface,
            )
            .unwrap();
        assert_eq!(t_play.mode_after, "Play");
        assert!(!t_play.overlay_drawn);
        assert!(!rt.overlay_drawn());
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        // Typing into overlay input must be rejected while Play is active.
        let t_type = rt
            .execute_script_step(
                1,
                &StudioScriptAction::TypeInput {
                    id: "ai-prompt-input".into(),
                    text: "blocked".into(),
                },
                &mut comp.studio_surface,
            )
            .unwrap();
        assert!(t_type.error.is_some());
        assert_eq!(rt.authoring.ai_prompt, "");

        // Game/product keys (including Ctrl+Z) must reach product without triggering Studio Undo.
        let rev_before = rt.session.project.revision.seq;
        for (idx, (key, ctrl)) in [
            ("ArrowUp", false),
            ("w", false),
            ("Space", false),
            ("z", true),
        ]
        .iter()
        .enumerate()
        {
            let t = rt
                .execute_script_step(
                    idx + 2,
                    &StudioScriptAction::SendKey {
                        key: (*key).to_string(),
                        ctrl: *ctrl,
                    },
                    &mut comp.studio_surface,
                )
                .unwrap();
            assert_eq!(t.receiver, "product");
            assert!(!t.overlay_drawn);
            assert_eq!(t.mode_after, "Play");
        }
        assert_eq!(rt.session.project.revision.seq, rev_before);
        assert_eq!(
            rt.product_keys_received,
            vec!["ArrowUp", "w", "Space", "Ctrl+z"]
        );

        // Pressing Escape exits Play mode back to a clean product.
        let t_esc = rt
            .execute_script_step(
                10,
                &StudioScriptAction::SendKey {
                    key: "Escape".into(),
                    ctrl: false,
                },
                &mut comp.studio_surface,
            )
            .unwrap();
        assert_eq!(t_esc.receiver, "host_command");
        assert_eq!(
            StudioModeLabel::as_str(rt.session.dispatcher.mode),
            "Create"
        );
        assert!(!t_esc.overlay_drawn);
        assert!(!rt.overlay_drawn());

        rt.session.close();
    });
}
