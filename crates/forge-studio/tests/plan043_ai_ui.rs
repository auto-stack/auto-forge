use forge_agent::{CancelToken, ReplayProvider, ReplayStep, TargetScope};
use forge_app::ScopeTier;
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
