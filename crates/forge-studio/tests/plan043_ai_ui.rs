use forge_agent::{
    CancelToken, Proposal, ProposalAssetDecl, ProposalFilePatch, ProviderReply, ReplayProvider,
    ReplayStep, TargetScope,
};
use forge_app::ScopeTier;
use forge_project::FileEditKind;
use forge_runtime::{AppDataStore, DEFAULT_APP_DATA_REL};
use forge_studio::compositor::PendingLauncherTrial;
use forge_studio::launcher::prepare_launcher_prototype;
use forge_studio::studio_app::StudioOverlayMsg as Msg;
use forge_studio::{LauncherSettings, StudioCliArgs, StudioRuntime, StudioShell};
use std::fs;
use std::sync::Arc;
use std::time::Duration;

fn run_in_studio(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn offline_and_scope_checks_precede_provider_dispatch() {
    run_in_studio(|| {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("app");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join("src/app.at"),
            include_str!("../../../fixtures/plan001/counter/src/front/app.at"),
        )
        .unwrap();
        let settings = LauncherSettings::default_for_home(tmp.path());
        let mut rt = StudioRuntime::open_with_options(&root, 1000, 700, settings, None).unwrap();
        rt.handle_overlay_msg(Msg::AiPromptChanged("change count".into()))
            .unwrap();
        rt.handle_overlay_msg(Msg::AskAi).unwrap();
        assert!(rt.authoring.ai_status.contains("Remote AI is off"));
        assert!(rt.orchestrator.jobs.is_empty());

        let replay = Arc::new(ReplayProvider::new(vec![ReplayStep::Error(
            "test only".into(),
        )]));
        rt.set_provider_override(replay.clone());
        rt.handle_overlay_msg(Msg::SetAiScopeTier(ScopeTier::Collection))
            .unwrap();
        rt.handle_overlay_msg(Msg::AskAi).unwrap();
        assert!(rt.authoring.scope_modal.is_none());
        let key = rt.session.project.source_index.entries[0].key.canonical();
        rt.request_scoped_ai(
            "change count".into(),
            "collection",
            vec![key.clone(), "unknown".into()],
            None,
        );
        assert!(rt.authoring.scope_modal.is_none());
        rt.handle_overlay_msg(Msg::SetAiScopeTier(ScopeTier::SingleInstance))
            .unwrap();
        rt.handle_overlay_msg(Msg::AskAi).unwrap();
        let modal = rt.authoring.scope_modal.as_ref().unwrap();
        assert_eq!(
            modal.preview.target_scope,
            TargetScope::ProjectWide { confirmed: false }
        );
        assert!(replay.recorded_prompts.lock().unwrap().is_empty());
        rt.handle_overlay_msg(Msg::CancelScope).unwrap();
        rt.request_scoped_ai("target only".into(), "collection", vec![key], None);
        assert_eq!(
            rt.authoring
                .scope_modal
                .as_ref()
                .unwrap()
                .preview
                .affected_keys
                .len(),
            1
        );
        rt.handle_overlay_msg(Msg::ConfirmScope).unwrap();
        rt.wait_background_jobs(Duration::from_secs(2));
        assert_eq!(&*replay.recorded_prompts.lock().unwrap(), &["target only"]);
        rt.session.close();
    });
}

#[test]
fn app_data_preview_and_checkpoint_follow_direct_accept() {
    run_in_studio(|| {
        for asset_decl in [false, true] {
            check_app_data_replacement(asset_decl, false);
        }
    });
}

#[test]
fn app_data_and_source_wait_for_reset_confirmation() {
    run_in_studio(|| {
        for asset_decl in [false, true] {
            check_app_data_replacement(asset_decl, true);
        }
    });
}

fn check_app_data_replacement(asset_decl: bool, needs_reset: bool) {
    const SOURCE: &str = r#"widget App {
    msg { Start }
    model {
        var player_x int = 3
        var started bool = false
    }
    view { col { button "Start" { onclick: .Start } } }
    on { .Start -> { .started = true } }
}
"#;
    const ORIGINAL: &str = r#"{"schema":"forge.app_data.v1","kv":{"item":"original"}}"#;
    const REPLACEMENT: &str = r#"{"schema":"forge.app_data.v1","kv":{"item":"replacement"},"timers":{"focus":{"duration_secs":30,"remaining_secs":10,"running":true}}}"#;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("app");
    fs::create_dir_all(root.join("src")).unwrap();
    let data_path = root.join(DEFAULT_APP_DATA_REL);
    let source_path = root.join("src/app.at");
    fs::write(&data_path, ORIGINAL).unwrap();
    fs::write(&source_path, SOURCE).unwrap();
    let proposal = || {
        ReplayStep::Dynamic(Box::new(move |job_id, ctx, _| {
            assert!(!ctx.authorized_files.contains_key(DEFAULT_APP_DATA_REL));
            let mut edits = vec![];
            let mut assets = vec![];
            if needs_reset {
                edits.push(ProposalFilePatch {
                    rel_path: "src/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: SOURCE.replace("player_x int = 3", r#"player_x str = "three""#),
                });
            }
            if asset_decl {
                assets.push(ProposalAssetDecl {
                    rel_path: DEFAULT_APP_DATA_REL.into(),
                    bytes: REPLACEMENT.as_bytes().to_vec(),
                    license: "MIT".into(),
                });
            } else {
                edits.push(ProposalFilePatch {
                    rel_path: DEFAULT_APP_DATA_REL.into(),
                    kind: FileEditKind::Modify,
                    new_content: REPLACEMENT.into(),
                });
            }
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits,
                assets,
                explanation: "Replace app data".into(),
                requested_tools: vec![],
                requested_grants: vec![],
            }))
        }))
    };
    let provider = Arc::new(ReplayProvider::new(vec![proposal(), proposal()]));
    let settings = LauncherSettings::default_for_home(tmp.path());
    let mut rt =
        StudioRuntime::open_with_options(&root, 1000, 700, settings, Some(provider)).unwrap();
    rt.handle_overlay_msg(Msg::ToggleWorkbench).unwrap();
    rt.handle_overlay_msg(Msg::SourceEditorChanged("unrelated draft".into()))
        .unwrap();
    for accept in [false, true] {
        rt.request_scoped_ai("Replace app data".into(), "project", vec![], None);
        rt.handle_overlay_msg(Msg::ConfirmScope).unwrap();
        rt.wait_background_jobs(Duration::from_secs(5));
        let preview = rt
            .overlay_ui
            .authoring
            .pending_proposal
            .as_ref()
            .expect(&rt.authoring.ai_status);
        assert!(preview
            .affected_files
            .iter()
            .any(|path| path == DEFAULT_APP_DATA_REL));
        let diff = &preview.diffs[0];
        assert_eq!(diff.rel_path, DEFAULT_APP_DATA_REL);
        assert!(diff
            .lines
            .iter()
            .any(|line| line.prefix == '+' && line.text == REPLACEMENT));
        assert_eq!(rt.app_data.get_str("item"), Some("original"));
        assert_eq!(fs::read_to_string(&data_path).unwrap(), ORIGINAL);
        if needs_reset {
            rt.handle_overlay_msg(Msg::AcceptAiProposal).unwrap();
            assert!(rt.session.pending_reset.is_some());
            assert_eq!(rt.app_data.get_str("item"), Some("original"));
            assert_eq!(fs::read_to_string(&data_path).unwrap(), ORIGINAL);
            assert_eq!(fs::read_to_string(&source_path).unwrap(), SOURCE);
            rt.handle_overlay_msg(if accept {
                Msg::ConfirmReset
            } else {
                Msg::CancelReset
            })
            .unwrap();
        } else {
            rt.handle_overlay_msg(if accept {
                Msg::AcceptAiProposal
            } else {
                Msg::RejectAiProposal
            })
            .unwrap();
        }
        assert!(rt.session.pending_reset.is_none());
        assert!(rt.workbench.editor_dirty);
        assert_eq!(rt.workbench.editor_buffer, "unrelated draft");
        if !accept {
            assert_eq!(rt.app_data.get_str("item"), Some("original"));
            assert_eq!(fs::read_to_string(&data_path).unwrap(), ORIGINAL);
            assert_eq!(fs::read_to_string(&source_path).unwrap(), SOURCE);
        }
    }
    assert_eq!(fs::read_to_string(&data_path).unwrap(), REPLACEMENT);
    assert_eq!(
        fs::read_to_string(&source_path)
            .unwrap()
            .contains("player_x str"),
        needs_reset
    );
    assert_eq!(rt.app_data.get_str("item"), Some("replacement"));
    assert_eq!(rt.product_ui.app_data, rt.app_data);
    rt.tick_app_timers(0.5);
    rt.product_ui.pending_bool = Some(("checked".into(), true));
    rt.apply_surface_messages().unwrap();
    let saved = AppDataStore::load_or_default(&data_path);
    assert_eq!(saved.get_str("item"), Some("replacement"));
    assert_eq!(saved.get_str("checked"), Some("true"));
    assert_eq!(saved.timers["focus"].remaining_secs, 9.5);
    rt.session.close();
}

#[test]
fn late_launcher_cancel_does_not_clear_the_next_request() {
    run_in_studio(|| {
        let tmp = tempfile::tempdir().unwrap();
        let mut args = StudioCliArgs::parse(["auto-forge"]).unwrap();
        args.home = Some(tmp.path().into());
        let mut shell = StudioShell::open_from_args(&args).unwrap();
        let first = prepare_launcher_prototype(&shell.launcher_ui, &shell.settings, None).unwrap();
        let token = CancelToken::new();
        let prep = shell
            .prototype_coordinator
            .prepare_prototype_async(&first.req, &token)
            .unwrap();
        token.cancel();
        shell.launcher_jobs.spawn_prototype_trial(
            prep,
            first.provider,
            first.req.kind,
            first.slug,
            first.prompt,
            token,
        );
        shell.pending_trial = Some(PendingLauncherTrial {
            request_id: "next".into(),
            kind: shell.launcher_ui.selected_kind,
            slug: "next".into(),
            theme: "light".into(),
            prompt: "next".into(),
            cancel: CancelToken::new(),
        });
        shell.launcher_ui.trial_in_flight = true;
        shell.wait_launcher_jobs_for_test(Duration::from_secs(2));
        assert!(!shell.launcher_jobs.has_active());
        assert_eq!(shell.pending_trial.as_ref().unwrap().request_id, "next");
        assert!(shell.launcher_ui.trial_in_flight);
        shell.close();
    });
}
