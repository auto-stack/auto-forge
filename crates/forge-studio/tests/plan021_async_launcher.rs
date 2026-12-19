use agp::host::iced_surface::SurfaceUi;
use forge_agent::{
    AgentError, AgentPort, CancelToken, ContentBlockDelta, ContextSnapshot, Proposal,
    ProposalFilePatch, ProviderReply, StreamEvent,
};
use forge_app::{InteractionMode, PrototypeKind};
use forge_project::{EditIntent, EditKind, FileEditKind, SourceEntryKind};
use forge_studio::launcher::LauncherMsg;
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::{
    recent_store_path, StudioCliArgs, StudioCompositor, StudioRuntime, StudioShell,
};
use iced_wgpu::core::mouse;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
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
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/main.at"),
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

struct SlowChunkedAgent {
    chunks_sent: AtomicUsize,
    observed_cancel: AtomicBool,
}

impl SlowChunkedAgent {
    fn new() -> Self {
        Self {
            chunks_sent: AtomicUsize::new(0),
            observed_cancel: AtomicBool::new(false),
        }
    }
}

impl AgentPort for SlowChunkedAgent {
    fn name(&self) -> &str {
        "slow-chunked-mock"
    }

    fn propose(
        &self,
        job_id: &str,
        ctx: &ContextSnapshot,
        _user_prompt: &str,
        cancel: &CancelToken,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderReply, AgentError> {
        on_event(StreamEvent::MessageStart {
            id: job_id.to_string(),
            model: self.name().to_string(),
        });
        for chunk in [
            "chunk-1 ", "chunk-2 ", "chunk-3 ", "chunk-4 ", "chunk-5 ", "chunk-6 ",
        ] {
            if cancel.is_cancelled() {
                self.observed_cancel.store(true, Ordering::SeqCst);
                return Ok(ProviderReply::Cancelled);
            }
            on_event(StreamEvent::ContentBlockDelta {
                index: 0,
                delta: ContentBlockDelta::TextDelta {
                    text: chunk.to_string(),
                },
            });
            self.chunks_sent.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(25));
        }
        if cancel.is_cancelled() {
            self.observed_cancel.store(true, Ordering::SeqCst);
            return Ok(ProviderReply::Cancelled);
        }
        let patched = ctx
            .authorized_files
            .get("src/main.at")
            .cloned()
            .unwrap_or_default()
            .replace("var step int = 1", "var step int = 9");
        on_event(StreamEvent::MessageStop);
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.to_string(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: "src/main.at".to_string(),
                kind: FileEditKind::Modify,
                new_content: patched,
            }],
            assets: Vec::new(),
            explanation: "Slow chunked change".to_string(),
            requested_tools: Vec::new(),
            requested_grants: Vec::new(),
        }))
    }
}

#[test]
fn v_async_ai_progress_and_cancel() {
    run_on_big_stack("v_async_ai_progress_and_cancel", || {
        let tmp = TempDir::new().unwrap();
        write_counter_project(tmp.path());
        let mut rt = StudioRuntime::open(tmp.path(), 1024, 640).unwrap();
        let slow = Arc::new(SlowChunkedAgent::new());
        rt.set_provider_override(slow.clone());

        let rev_before = rt.session.project.revision.seq;
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::AiPromptChanged("Change step to 9".into()))
            .unwrap();

        // Dispatching AskAi returns immediately without blocking on SlowChunkedAgent.
        let started = Instant::now();
        rt.handle_overlay_msg(StudioOverlayMsg::AskAi).unwrap();
        assert!(rt.authoring.scope_modal.is_some());
        rt.handle_overlay_msg(StudioOverlayMsg::ConfirmScope)
            .unwrap();
        assert!(
            started.elapsed() < Duration::from_millis(120),
            "AskAi blocked UI thread ({:?})",
            started.elapsed()
        );
        assert!(rt.authoring.ai_in_flight);

        // Poll until at least one streamed text chunk updates UI progress metrics.
        let deadline = Instant::now() + Duration::from_secs(3);
        while rt.authoring.ai_stream_chars == 0 && Instant::now() < deadline {
            rt.poll_background_jobs();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            rt.authoring.ai_stream_chars > 0,
            "expected live streaming progress chars while AI job ran"
        );
        assert!(rt.authoring.ai_status.contains("chars"));

        // Cancel via CancelAi -> triggers CancelToken and keeps project completely clean.
        rt.handle_overlay_msg(StudioOverlayMsg::CancelAi).unwrap();
        rt.wait_background_jobs(Duration::from_secs(3));
        assert!(slow.observed_cancel.load(Ordering::SeqCst));
        assert!(!rt.authoring.ai_in_flight);
        assert!(rt.authoring.pending_proposal.is_none());
        assert_eq!(rt.session.project.revision.seq, rev_before);
        assert!(rt
            .session
            .project
            .source_files
            .get("src/main.at")
            .unwrap()
            .contains("var step int = 1"));

        // Stale revision guard: submit job at r1, advance project to r2 via Edit, late reply drops cleanly.
        let slow2 = Arc::new(SlowChunkedAgent::new());
        rt.set_provider_override(slow2);
        rt.handle_overlay_msg(StudioOverlayMsg::AiPromptChanged("Change step to 9".into()))
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::AskAi).unwrap();
        assert!(rt.authoring.scope_modal.is_some());
        rt.handle_overlay_msg(StudioOverlayMsg::ConfirmScope)
            .unwrap();
        assert!(rt.authoring.ai_in_flight);

        let key = rt
            .session
            .project
            .source_index
            .entries
            .iter()
            .find(|e| matches!(e.kind, SourceEntryKind::ModelField { .. }))
            .expect("model field key")
            .key
            .clone();
        rt.session
            .prepare_and_preview(EditIntent {
                base_revision: rt.session.project.revision.clone(),
                target: key,
                kind: EditKind::SetLiteralNumber("4".into()),
                commit_token: "advance-rev".into(),
            })
            .unwrap();
        rt.session.accept_preview_live(None).unwrap();
        assert_eq!(rt.session.project.revision.seq, rev_before + 1);

        rt.wait_background_jobs(Duration::from_secs(5));
        assert!(
            rt.authoring.pending_proposal.is_none(),
            "stale response from r{rev_before} must be discarded after moving to r{}",
            rt.session.project.revision.seq
        );
        assert!(rt.authoring.ai_status.contains("stale"));
        rt.session.close();
    });
}

#[test]
fn v_async_bundle_export_progress() {
    run_on_big_stack("v_async_bundle_export_progress", || {
        let player_bin = forge_player_exe().to_path_buf();
        let tmp = TempDir::new().unwrap();
        write_counter_project(tmp.path());
        let dist_dir = tmp.path().join("dist_async/AsyncCounter");

        let mut rt = StudioRuntime::open(tmp.path(), 1024, 640).unwrap();
        rt.export_modal.player_exe_override = Some(player_bin);
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleExportModal)
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::ExportNameChanged("AsyncCounter".into()))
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
        assert!(rt.export_modal.in_flight);

        let mut saw_stage = !rt.export_modal.job_stage.is_empty();
        let deadline = Instant::now() + Duration::from_secs(60);
        while rt.export_modal.in_flight && Instant::now() < deadline {
            if rt.poll_background_jobs() > 0 && !rt.export_modal.job_stage.is_empty() {
                saw_stage = true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(saw_stage);
        assert!(!rt.export_modal.in_flight);
        assert!(
            rt.export_modal.last_error.is_none(),
            "async export failed: {:?}",
            rt.export_modal.last_error
        );
        let built = rt
            .export_modal
            .last_built_exe
            .clone()
            .expect("built exe path recorded");
        assert!(built.is_file());
        assert!(dist_dir.join("bundle-manifest.json").is_file());
        rt.session.close();
    });
}

fn launcher_args(home: PathBuf) -> StudioCliArgs {
    StudioCliArgs {
        project: None,
        home: Some(home),
        smoke_frames: None,
        smoke_out: None,
        report: None,
        script: None,
        replay_provider: None,
        width: 1024,
        height: 640,
    }
}

#[test]
fn v_launcher_open_arbitrary_project() {
    run_on_big_stack("v_launcher_open_arbitrary_project", || {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("studio_home");
        let arbitrary_dir = tmp.path().join("external/custom_counter");
        write_counter_project(&arbitrary_dir);

        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();
        let mut shell = StudioShell::open_from_args(&launcher_args(home.clone())).unwrap();
        assert!(shell.is_launcher());

        // Invalid path keeps shell on Launcher with inline error status and zero panics.
        let missing = tmp.path().join("does_not_exist_proj");
        shell.launcher_ui.update(LauncherMsg::OpenPathChanged(
            missing.to_string_lossy().into(),
        ));
        shell.launcher_ui.update(LauncherMsg::OpenProjectPath);
        shell.process_pending_commands(&mut comp);
        assert!(shell.is_launcher());
        assert!(shell.launcher_ui.status_message.contains("Failed opening"));

        // Valid arbitrary directory opens Workspace and records in RecentProjectsStore.
        shell.launcher_ui.update(LauncherMsg::OpenPathChanged(
            arbitrary_dir.to_string_lossy().into(),
        ));
        shell.launcher_ui.update(LauncherMsg::OpenProjectPath);
        shell.process_pending_commands(&mut comp);
        assert!(!shell.is_launcher());
        let rt = shell.runtime.as_ref().unwrap();
        assert_eq!(rt.session.dispatcher.mode, InteractionMode::Create);
        assert!(recent_store_path(&home).is_file());
        let recents_raw = fs::read_to_string(recent_store_path(&home)).unwrap();
        assert!(recents_raw.contains("custom_counter"));

        shell.close();
    });
}

#[test]
fn v_launcher_trial_discard_and_accept() {
    run_on_big_stack("v_launcher_trial_discard_and_accept", || {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("studio_home");

        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();
        let mut shell = StudioShell::open_from_args(&launcher_args(home.clone())).unwrap();

        shell
            .launcher_ui
            .update(LauncherMsg::SelectKind(PrototypeKind::Game2D));
        shell
            .launcher_ui
            .update(LauncherMsg::ProjectNameChanged("moon_grove".into()));
        shell
            .launcher_ui
            .update(LauncherMsg::PromptChanged("forest moon grove 2d".into()));
        shell.launcher_ui.update(LauncherMsg::CreatePrototype);
        shell.process_pending_commands(&mut comp);
        shell.wait_launcher_jobs_for_test(Duration::from_secs(10));

        // Staged trial is ready on Launcher with zero files written to workspace_root yet.
        assert!(shell.is_launcher());
        assert!(shell.launcher_ui.trial.is_some());
        let target_proj = home.join("projects/moon_grove");
        assert!(
            !target_proj.exists(),
            "trial preview must not write final project directory before Accept"
        );
        assert_eq!(fs::read_dir(home.join("projects")).unwrap().count(), 0);

        // Live trial interaction advances counter & renders cleanly on Launcher.
        shell.launcher_ui.update(LauncherMsg::TrialInteract);
        shell.process_pending_commands(&mut comp);
        comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
        let trial = shell.launcher_ui.trial.as_ref().unwrap();
        assert_eq!(trial.interactions, 1);

        // Discard preserves selected kind, project name, and prompt while leaving zero files on disk.
        shell.launcher_ui.update(LauncherMsg::TrialDiscard);
        shell.process_pending_commands(&mut comp);
        assert!(shell.is_launcher());
        assert!(shell.launcher_ui.trial.is_none());
        assert_eq!(shell.launcher_ui.selected_kind, PrototypeKind::Game2D);
        assert_eq!(shell.launcher_ui.project_name, "moon_grove");
        assert_eq!(shell.launcher_ui.prompt_draft, "forest moon grove 2d");
        assert_eq!(fs::read_dir(home.join("projects")).unwrap().count(), 0);

        // Re-create from preserved draft -> Accept -> writes disk project & opens Workspace.
        shell.launcher_ui.update(LauncherMsg::CreatePrototype);
        shell.process_pending_commands(&mut comp);
        shell.wait_launcher_jobs_for_test(Duration::from_secs(10));
        assert!(shell.launcher_ui.trial.is_some());

        shell.launcher_ui.update(LauncherMsg::TrialAccept);
        shell.process_pending_commands(&mut comp);
        assert!(!shell.is_launcher());
        assert!(target_proj.join("src/front/app.at").is_file());

        shell.close();
    });
}
