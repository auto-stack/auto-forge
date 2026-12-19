use forge_agent::protocol::{Proposal, ProposalAssetDecl, ProposalFilePatch};
use forge_agent::{CancelToken, ProviderReply, RealHttpProvider, ReplayProvider, ReplayStep};
use forge_app::{
    reopen_ordinary_project, CreationRequest, ForgeAppSession, PrototypeCoordinator,
    PrototypeError, PrototypeKind, RecentProjectsStore, TemplateRegistry, TemplateSpec,
};
use forge_project::{FileEditKind, PublishFault};
use forge_runtime::LanguagePort;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

fn make_real_provider() -> RealHttpProvider {
    RealHttpProvider::from_env_or_arkcli()
        .expect("PLAN-005 requires live model provider via env or ~/.arkcli/config.yaml")
}

fn customized_app_source(title: &str, theme: &str) -> String {
    format!(
        r#"// Customized Notes Prototype
widget App {{
    msg {{
        AddNote
        EditNote
        CycleTheme
    }}

    model {{
        var title str = "{title}"
        var theme str = "{theme}"
        var note_draft str = "First note"
        var saved_note str = "Ready to write"
        var note_count int = 0
        var status_text str = "App prototype ready"
    }}

    view {{
        col {{
            text `Title: ${{.title}}`
            text `Theme: ${{.theme}}`
            text `Notes: ${{.note_count}}`
            text `Latest: ${{.saved_note}}`
            input "Write a note..." {{ value: .note_draft }}
            row {{
                button "Add Note" {{ onclick: .AddNote }}
                button "Edit Note" {{ onclick: .EditNote }}
                button "Theme" {{ onclick: .CycleTheme }}
            }}
            text `Status: ${{.status_text}}`
            style: "gap-3 p-4"
        }}
    }}

    on {{
        .AddNote -> {{
            .note_count += 1
            .saved_note = .note_draft
            .status_text = "Note added"
        }}
        .EditNote -> {{
            .saved_note = "Updated note item"
            .status_text = "Note edited"
        }}
        .CycleTheme -> {{
            .theme = "ocean"
            .status_text = "Theme updated"
        }}
    }}
}}
"#
    )
}

fn replay_proposal_for(
    job_id: &str,
    ctx: &forge_agent::ContextSnapshot,
    title: &str,
    theme: &str,
) -> Proposal {
    Proposal {
        job_id: job_id.into(),
        base_revision: ctx.base_revision.clone(),
        context_hash: ctx.context_hash.clone(),
        scope: ctx.scope.clone(),
        edits: vec![ProposalFilePatch {
            rel_path: "src/front/app.at".into(),
            kind: FileEditKind::Modify,
            new_content: customized_app_source(title, theme),
        }],
        assets: Vec::<ProposalAssetDecl>::new(),
        explanation: format!("Customize prototype for {title}"),
        requested_tools: vec!["propose_changeset".into()],
        requested_grants: vec!["graphics".into(), "input".into()],
    }
}

#[test]
fn plan043_prototype_only_unchanged_assets_inherit_the_template_license() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("workspace");
    fs::create_dir(&ws).unwrap();
    let req = CreationRequest {
        request_id: "license-provenance".into(),
        kind: PrototypeKind::App,
        prompt_draft: "Create a notes app".into(),
        target_root: ws.join("notes"),
        authorized_workspace_root: ws,
        template_id: TemplateRegistry::launcher_default_id_for(PrototypeKind::App).into(),
    };
    let provider = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|id, ctx, _| {
        let mut proposal = replay_proposal_for(id, ctx, "My notes", "ocean");
        proposal.edits.push(ProposalFilePatch {
            rel_path: "app_data.json".into(),
            kind: FileEditKind::Modify,
            new_content: r#"{"schema":"forge.app_data.v1","kv":{"theme":"ocean"}}"#.into(),
        });
        proposal.assets.push(ProposalAssetDecl {
            rel_path: "assets/extra.json".into(),
            bytes: b"{}".to_vec(),
            license: "BSD-3-Clause".into(),
        });
        Ok(ProviderReply::Proposed(proposal))
    }))]);
    let mut coordinator = PrototypeCoordinator::default();
    coordinator
        .submit_prototype(&req, &provider, &CancelToken::new())
        .unwrap();
    let mut recents = RecentProjectsStore::open(tmp.path().join("recent.json")).unwrap();
    coordinator
        .accept_prototype(&req.request_id, None, &mut recents)
        .unwrap()
        .close();
    let reopened = reopen_ordinary_project(&req.target_root).unwrap();
    let licenses = reopened.asset_licenses().unwrap();
    assert_eq!(licenses["assets/logo.png"], "MIT");
    assert_eq!(licenses["app_data.json"], "NOASSERTION");
    assert_eq!(licenses["assets/extra.json"], "BSD-3-Clause");
}

#[test]
fn v_start_app() {
    // Verify updated Studio Shell + New Project launcher (`apps/forge/src/front/app.at`) compiles.
    let shell_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("apps")
        .join("forge")
        .join("src")
        .join("front")
        .join("app.at");
    let shell_src = fs::read_to_string(&shell_path).expect("read apps/forge/src/front/app.at");
    let mut shell_files = BTreeMap::new();
    shell_files.insert("src/front/app.at".into(), shell_src);
    let verified_shell = LanguagePort::verify_project(&shell_files)
        .expect("apps/forge/src/front/app.at launcher compiles with ACE");
    let _ = verified_shell;

    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("workspace");
    fs::create_dir_all(&ws).unwrap();
    let recents_path = tmp.path().join("recents.json");
    let mut recents = RecentProjectsStore::open(&recents_path).unwrap();

    let registry = TemplateRegistry::with_builtins();
    let orig_template_sha = registry
        .verify_template(TemplateRegistry::default_id_for(PrototypeKind::App))
        .unwrap()
        .content_sha256;

    let mut coord = PrototypeCoordinator::new(registry);
    let provider = make_real_provider();

    // 1. Create first App prototype: "蓝色随笔"
    let root1 = ws.join("blue-notes");
    let req1 = CreationRequest {
        request_id: "start-app-1".into(),
        kind: PrototypeKind::App,
        prompt_draft: "蓝色随笔：一个专注灵感记录的蓝色主题笔记应用".into(),
        target_root: root1.clone(),
        authorized_workspace_root: ws.clone(),
        template_id: TemplateRegistry::default_id_for(PrototypeKind::App).into(),
    };
    let cancel1 = CancelToken::new();
    let initial_obs1 = {
        let cand = coord
            .submit_prototype(&req1, &provider, &cancel1)
            .expect("submit 蓝色随笔 prototype via real LLM");
        assert!(cand.metrics.first_interactive_ms > 0);
        assert!(
            !root1.exists(),
            "target root must not be created prior to accept"
        );
        cand.initial_observation.clone()
    };
    let title1 = initial_obs1
        .states
        .get("title")
        .cloned()
        .unwrap_or_default();
    let theme1 = initial_obs1
        .states
        .get("theme")
        .cloned()
        .unwrap_or_default();
    assert_ne!(title1, "Untitled App", "model must customize title");

    // Exercise interactive AddNote + EditNote in isolated AV preview.
    let obs_add = coord
        .dispatch_candidate_event("start-app-1", "AddNote", &[])
        .expect("AddNote works in preview");
    assert_eq!(
        obs_add.states.get("note_count").map(|s| s.as_str()),
        Some("1")
    );
    let obs_edit = coord
        .dispatch_candidate_event("start-app-1", "EditNote", &[])
        .expect("EditNote works in preview");
    assert!(
        obs_edit.states.get("saved_note") != obs_add.states.get("saved_note")
            || obs_edit.states.get("status_text") != obs_add.states.get("status_text")
            || obs_edit.texts != obs_add.texts,
        "EditNote must produce an observable state/text change"
    );

    // Accept to disk and verify reopening as an ordinary AGE project.
    let mut app1 = coord
        .accept_prototype("start-app-1", None, &mut recents)
        .expect("accept prototype 1");
    let post_accept_obs = app1
        .live
        .dispatch_event("AddNote", &[])
        .expect("accepted ordinary app runs AddNote in AV");
    assert_eq!(
        post_accept_obs.states.get("note_count").map(|s| s.as_str()),
        Some("1")
    );
    app1.close();
    coord.unregister_running_target(&root1);

    let reopened = reopen_ordinary_project(&root1).expect("reopen ordinary project");
    assert!(reopened.source_files.contains_key("src/front/app.at"));
    assert_eq!(
        coord
            .templates
            .verify_template(TemplateRegistry::default_id_for(PrototypeKind::App))
            .unwrap()
            .content_sha256,
        orig_template_sha,
        "built-in template hash must remain invariant"
    );

    // 2. Create second App prototype with distinct name & theme: "琥珀日程"
    let root2 = ws.join("amber-agenda");
    let req2 = CreationRequest {
        request_id: "start-app-2".into(),
        kind: PrototypeKind::App,
        prompt_draft: "琥珀日程：暖琥珀配色的每日任务与专注清单".into(),
        target_root: root2.clone(),
        authorized_workspace_root: ws.clone(),
        template_id: TemplateRegistry::default_id_for(PrototypeKind::App).into(),
    };
    let cancel2 = CancelToken::new();
    let initial_obs2 = coord
        .submit_prototype(&req2, &provider, &cancel2)
        .expect("submit 琥珀日程 prototype via real LLM")
        .initial_observation
        .clone();
    let title2 = initial_obs2
        .states
        .get("title")
        .cloned()
        .unwrap_or_default();
    let theme2 = initial_obs2
        .states
        .get("theme")
        .cloned()
        .unwrap_or_default();
    assert!(
        title1 != title2 || theme1 != theme2 || initial_obs1.texts != initial_obs2.texts,
        "second prototype must reflect different prompt title/theme ({title1}/{theme1} vs {title2}/{theme2})"
    );
    let app2 = coord
        .accept_prototype("start-app-2", None, &mut recents)
        .expect("accept prototype 2");
    app2.close();
    assert_eq!(recents.entries().len(), 2);
}

#[test]
fn v_start_game() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("games_ws");
    fs::create_dir_all(&ws).unwrap();
    let mut recents = RecentProjectsStore::open(tmp.path().join("recents.json")).unwrap();
    let mut coord = PrototypeCoordinator::default();
    let provider = make_real_provider();

    // 1. 2D Game: 山村
    let root_2d = ws.join("village-2d");
    let req_2d = CreationRequest {
        request_id: "game-2d-1".into(),
        kind: PrototypeKind::Game2D,
        prompt_draft: "山村物语：温馨治愈风 2D 像素山村探索游戏".into(),
        target_root: root_2d.clone(),
        authorized_workspace_root: ws.clone(),
        template_id: TemplateRegistry::default_id_for(PrototypeKind::Game2D).into(),
    };
    let cancel_2d = CancelToken::new();
    let metrics_2d = coord
        .submit_prototype(&req_2d, &provider, &cancel_2d)
        .expect("submit 2D game via real LLM")
        .metrics
        .clone();
    assert!(metrics_2d.first_interactive_ms > 0);
    let evt_2d = coord
        .trigger_enter_game("game-2d-1")
        .expect("click 进入游戏 on 2D game");
    assert_eq!(evt_2d.kind, PrototypeKind::Game2D);
    assert_eq!(evt_2d.target_kind, "game-2d");
    assert_eq!(evt_2d.project_id, "village-2d");
    assert_eq!(evt_2d.entry_count, 1);

    let mut session_2d = coord
        .accept_prototype("game-2d-1", None, &mut recents)
        .expect("accept 2D game");
    let title_2d = session_2d
        .live
        .observe()
        .unwrap()
        .states
        .get("title")
        .cloned()
        .unwrap_or_default();
    assert_ne!(title_2d, "Untitled 2D Game");
    session_2d.close();

    let mut reopened_2d = ForgeAppSession::open(&root_2d).expect("reopen 2D game");
    let obs_reopened_2d = reopened_2d.live.observe().unwrap();
    assert_eq!(
        obs_reopened_2d
            .states
            .get("project_kind")
            .map(|s| s.as_str()),
        Some("game-2d")
    );
    reopened_2d.close();

    // 2. 3D Game: 海岛
    let root_3d = ws.join("island-3d");
    let req_3d = CreationRequest {
        request_id: "game-3d-1".into(),
        kind: PrototypeKind::Game3D,
        prompt_draft: "海岛灯塔：黄昏海风 3D 岛屿探索游戏".into(),
        target_root: root_3d.clone(),
        authorized_workspace_root: ws.clone(),
        template_id: TemplateRegistry::default_id_for(PrototypeKind::Game3D).into(),
    };
    let cancel_3d = CancelToken::new();
    let metrics_3d = coord
        .submit_prototype(&req_3d, &provider, &cancel_3d)
        .expect("submit 3D game via real LLM")
        .metrics
        .clone();
    assert!(metrics_3d.first_interactive_ms > 0);
    let evt_3d = coord
        .trigger_enter_game("game-3d-1")
        .expect("click 进入游戏 on 3D game");
    assert_eq!(evt_3d.kind, PrototypeKind::Game3D);
    assert_eq!(evt_3d.target_kind, "game-3d");
    assert_eq!(evt_3d.project_id, "island-3d");
    assert_eq!(evt_3d.entry_count, 1);

    let mut session_3d = coord
        .accept_prototype("game-3d-1", None, &mut recents)
        .expect("accept 3D game");
    let title_3d = session_3d
        .live
        .observe()
        .unwrap()
        .states
        .get("title")
        .cloned()
        .unwrap_or_default();
    assert_ne!(title_3d, "Untitled 3D Game");
    session_3d.close();

    let mut reopened_3d = ForgeAppSession::open(&root_3d).expect("reopen 3D game");
    let obs_reopened_3d = reopened_3d.live.observe().unwrap();
    assert_eq!(
        obs_reopened_3d
            .states
            .get("project_kind")
            .map(|s| s.as_str()),
        Some("game-3d")
    );
    reopened_3d.close();
}

#[test]
fn v_start_deny() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("deny_ws");
    fs::create_dir_all(&ws).unwrap();
    let mut recents = RecentProjectsStore::open(tmp.path().join("recents.json")).unwrap();
    let mut registry = TemplateRegistry::with_builtins();

    // Unlicensed template entry
    let base_tpl = registry
        .get(TemplateRegistry::default_id_for(PrototypeKind::App))
        .unwrap()
        .clone();
    let mut no_license_tpl: TemplateSpec = base_tpl.clone();
    no_license_tpl.id = "unlicensed-tpl".into();
    no_license_tpl.license = "".into();
    registry.register(no_license_tpl);

    let mut coord = PrototypeCoordinator::new(registry);
    let replay_ok = ReplayProvider::new(vec![
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
            Ok(ProviderReply::Proposed(replay_proposal_for(
                job_id,
                ctx,
                "合法恢复随笔",
                "teal",
            )))
        })),
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
            Ok(ProviderReply::Proposed(replay_proposal_for(
                job_id,
                ctx,
                "合法新根随笔",
                "indigo",
            )))
        })),
    ]);

    // 1. Empty prompt denied
    let err_empty = coord
        .submit_prototype(
            &CreationRequest {
                request_id: "deny-empty".into(),
                kind: PrototypeKind::App,
                prompt_draft: "   ".into(),
                target_root: ws.join("empty-prompt-proj"),
                authorized_workspace_root: ws.clone(),
                template_id: TemplateRegistry::default_id_for(PrototypeKind::App).into(),
            },
            &replay_ok,
            &CancelToken::new(),
        )
        .err()
        .expect("empty prompt must fail");
    assert!(matches!(err_empty, PrototypeError::EmptyPrompt));

    // 2. Non-empty target dir denied with byte preservation
    let occupied_dir = ws.join("occupied-dir");
    fs::create_dir_all(&occupied_dir).unwrap();
    let existing_file = occupied_dir.join("keep.txt");
    let original_bytes = b"do-not-overwrite-exact-bytes".to_vec();
    fs::write(&existing_file, &original_bytes).unwrap();

    let err_occ = coord
        .submit_prototype(
            &CreationRequest {
                request_id: "deny-occupied".into(),
                kind: PrototypeKind::App,
                prompt_draft: "notes".into(),
                target_root: occupied_dir.clone(),
                authorized_workspace_root: ws.clone(),
                template_id: TemplateRegistry::default_id_for(PrototypeKind::App).into(),
            },
            &replay_ok,
            &CancelToken::new(),
        )
        .err()
        .expect("occupied target must fail");
    assert!(matches!(err_occ, PrototypeError::TargetOccupied { .. }));
    assert_eq!(fs::read(&existing_file).unwrap(), original_bytes);

    // 3. Running target conflict denied
    let busy_dir = ws.join("running-target");
    coord.register_running_target(&busy_dir);
    let err_busy = coord
        .submit_prototype(
            &CreationRequest {
                request_id: "deny-busy".into(),
                kind: PrototypeKind::App,
                prompt_draft: "notes".into(),
                target_root: busy_dir.clone(),
                authorized_workspace_root: ws.clone(),
                template_id: TemplateRegistry::default_id_for(PrototypeKind::App).into(),
            },
            &replay_ok,
            &CancelToken::new(),
        )
        .err()
        .expect("running target must fail");
    assert!(matches!(err_busy, PrototypeError::TargetInUse { .. }));
    coord.unregister_running_target(&busy_dir);

    // 4. Template missing license denied
    let err_lic = coord
        .submit_prototype(
            &CreationRequest {
                request_id: "deny-license".into(),
                kind: PrototypeKind::App,
                prompt_draft: "notes".into(),
                target_root: ws.join("no-lic-target"),
                authorized_workspace_root: ws.clone(),
                template_id: "unlicensed-tpl".into(),
            },
            &replay_ok,
            &CancelToken::new(),
        )
        .err()
        .expect("unlicensed template must fail");
    assert!(matches!(
        err_lic,
        PrototypeError::TemplateLicenseMissing { .. }
    ));

    // 5. External file appears between submit and accept -> second target check catches it cleanly
    let raced_dir = ws.join("raced-target");
    coord
        .submit_prototype(
            &CreationRequest {
                request_id: "deny-second-check".into(),
                kind: PrototypeKind::App,
                prompt_draft: "notes".into(),
                target_root: raced_dir.clone(),
                authorized_workspace_root: ws.clone(),
                template_id: TemplateRegistry::default_id_for(PrototypeKind::App).into(),
            },
            &replay_ok,
            &CancelToken::new(),
        )
        .expect("initial submit succeeds on empty target");
    fs::create_dir_all(&raced_dir).unwrap();
    let late_ext_file = raced_dir.join("external.at");
    let ext_bytes = b"// external user file".to_vec();
    fs::write(&late_ext_file, &ext_bytes).unwrap();
    let err_accept = coord
        .accept_prototype("deny-second-check", None, &mut recents)
        .err()
        .expect("second check on accept must block overwrite");
    assert!(matches!(err_accept, PrototypeError::TargetOccupied { .. }));
    assert_eq!(fs::read(&late_ext_file).unwrap(), ext_bytes);

    // 6. Retry with valid clean root succeeds!
    let valid_dir = ws.join("clean-new-target");
    coord
        .submit_prototype(
            &CreationRequest {
                request_id: "allow-clean".into(),
                kind: PrototypeKind::App,
                prompt_draft: "notes app".into(),
                target_root: valid_dir.clone(),
                authorized_workspace_root: ws.clone(),
                template_id: TemplateRegistry::default_id_for(PrototypeKind::App).into(),
            },
            &replay_ok,
            &CancelToken::new(),
        )
        .expect("clean target submit succeeds");
    let session = coord
        .accept_prototype("allow-clean", None, &mut recents)
        .expect("clean target accept succeeds");
    assert!(valid_dir.join("src/front/app.at").exists());
    session.close();
}

#[test]
fn v_start_stop() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("stop_ws");
    fs::create_dir_all(&ws).unwrap();
    let mut recents = RecentProjectsStore::open(tmp.path().join("recents.json")).unwrap();
    let mut coord = PrototypeCoordinator::default();

    // 1. Mid-generation cancel + late model completion: no dir created, draft kept, no recents.
    let draft_text = "海风手账：可保留的输入草稿".to_string();
    let cancelled_dir = ws.join("cancelled-proj");
    let provider_cancel = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(
        |job_id, ctx, cancel| {
            // Simulate user clicking Cancel while provider request is still in-flight,
            // followed by provider producing a late proposal anyway.
            cancel.cancel();
            Ok(ProviderReply::Proposed(replay_proposal_for(
                job_id,
                ctx,
                "迟到响应不应落地",
                "gray",
            )))
        },
    ))]);
    let cancel_tok = CancelToken::new();
    let err_cancel = coord
        .submit_prototype(
            &CreationRequest {
                request_id: "stop-cancel-late".into(),
                kind: PrototypeKind::App,
                prompt_draft: draft_text.clone(),
                target_root: cancelled_dir.clone(),
                authorized_workspace_root: ws.clone(),
                template_id: TemplateRegistry::default_id_for(PrototypeKind::App).into(),
            },
            &provider_cancel,
            &cancel_tok,
        )
        .err()
        .expect("late completion after cancel must be dropped");
    assert!(matches!(err_cancel, PrototypeError::RequestCancelled(_)));
    assert!(
        !cancelled_dir.exists(),
        "cancelled request must never create dir"
    );
    assert_eq!(coord.registry.snapshot().active_sessions, 0);
    assert_eq!(coord.registry.snapshot().active_staging_dirs, 0);
    assert!(recents.entries().is_empty());

    // 2. First publish write failure -> NO openable half-project, NO recent entry, then retry succeeds once.
    let retry_dir = ws.join("fault-then-retry");
    let provider_retry = ReplayProvider::new(vec![
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
            Ok(ProviderReply::Proposed(replay_proposal_for(
                job_id,
                ctx,
                "海风手账",
                "sky-blue",
            )))
        })),
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
            Ok(ProviderReply::Proposed(replay_proposal_for(
                job_id,
                ctx,
                "海风手账",
                "sky-blue",
            )))
        })),
    ]);

    coord
        .submit_prototype(
            &CreationRequest {
                request_id: "stop-fail-publish".into(),
                kind: PrototypeKind::App,
                prompt_draft: draft_text.clone(),
                target_root: retry_dir.clone(),
                authorized_workspace_root: ws.clone(),
                template_id: TemplateRegistry::default_id_for(PrototypeKind::App).into(),
            },
            &provider_retry,
            &CancelToken::new(),
        )
        .expect("submit succeeds in preview");

    let err_fault = coord
        .accept_prototype(
            "stop-fail-publish",
            Some(PublishFault::FailAtFile(0)),
            &mut recents,
        )
        .err()
        .expect("injected fault fails publish");
    assert!(matches!(err_fault, PrototypeError::PublishFailed { .. }));
    assert!(
        !retry_dir.join(".forge").join("manifest.json").exists(),
        "must leave no openable half-project on publish failure"
    );
    assert!(
        recents.entries().is_empty(),
        "failed publish must not enter recents"
    );

    // 3. Retry once cleanly (same draft preserved by caller)
    coord
        .submit_prototype(
            &CreationRequest {
                request_id: "stop-retry-once".into(),
                kind: PrototypeKind::App,
                prompt_draft: draft_text,
                target_root: retry_dir.clone(),
                authorized_workspace_root: ws.clone(),
                template_id: TemplateRegistry::default_id_for(PrototypeKind::App).into(),
            },
            &provider_retry,
            &CancelToken::new(),
        )
        .expect("retry submit succeeds");
    let app_ok = coord
        .accept_prototype("stop-retry-once", None, &mut recents)
        .expect("retry accept publishes cleanly");
    assert_eq!(recents.entries().len(), 1);
    assert!(retry_dir.join("src/front/app.at").exists());
    app_ok.close();
    assert_eq!(coord.registry.snapshot().active_sessions, 0);
    assert_eq!(coord.registry.snapshot().active_staging_dirs, 0);
}
