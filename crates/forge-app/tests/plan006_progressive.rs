use forge_agent::protocol::{Proposal, ProposalAssetDecl, ProposalFilePatch};
use forge_agent::{
    CancelToken, ProviderReply, RealHttpProvider, ReplayProvider, ReplayStep, SecretString,
};
use forge_app::{
    resolve_slot_binding, CreationSlot, ForgeAppSession, InteractionMode, ProgressiveCoordinator,
    ProgressiveError, ProjectMemoryStore, SlotAnswer, SlotAnswerOutcome, SlotBindingState,
    SlotTriggerOutcome,
};
use forge_project::{FileEditKind, ForgeProject, PublishFault, SourceKey};
use forge_runtime::LanguagePort;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

fn real_provider() -> RealHttpProvider {
    RealHttpProvider::from_env_or_arkcli()
        .expect("PLAN-006 requires live model provider via env or ~/.arkcli/config.yaml")
}

fn game_unbound_source() -> &'static str {
    r#"// 2D Game Home
widget App {
    msg {
        EnterGame
    }

    model {
        var title str = "山村物语"
        var slot_bound bool = false
        var capability_status str = "Awaiting first scene (006)"
        var scene_name str = "none"
        var visits int = 0
    }

    view {
        col {
            text `Game: ${.title}`
            button "进入游戏" { onclick: .EnterGame }
            text `Status: ${.capability_status}`
            text `Scene: ${.scene_name}`
            style: "gap-3 p-4"
        }
    }

    on {
        .EnterGame -> {
            .capability_status = "pending 006"
        }
    }
}
"#
}

fn game_bound_source(scene_name: &str) -> String {
    format!(
        r#"// 2D Game Home
widget App {{
    msg {{
        EnterGame
    }}

    model {{
        var title str = "山村物语"
        var slot_bound bool = true
        var capability_status str = "Entered first scene"
        var scene_name str = "{scene_name}"
        var visits int = 0
    }}

    view {{
        col {{
            text `Game: ${{.title}}`
            button "进入游戏" {{ onclick: .EnterGame }}
            text `Status: ${{.capability_status}}`
            text `Scene: ${{.scene_name}}`
            style: "gap-3 p-4"
        }}
    }}

    on {{
        .EnterGame -> {{
            .visits += 1
            .capability_status = "Playing scene"
        }}
    }}
}}
"#
    )
}

fn notes_unbound_source() -> &'static str {
    r#"// Notes App with unbound FilterFavorites slot
widget App {
    msg {
        AddNote
        FilterFavorites
    }

    model {
        var title str = "随笔笔记"
        var filter_bound bool = false
        var filter_mode str = "all"
        var note_count int = 1
        var status_text str = "Awaiting first filter (006)"
    }

    view {
        col {
            text `App: ${.title}`
            text `Filter: ${.filter_mode}`
            button "收藏筛选" { onclick: .FilterFavorites }
            text `Status: ${.status_text}`
            style: "gap-3 p-4"
        }
    }

    on {
        .AddNote -> {
            .note_count += 1
        }
        .FilterFavorites -> {
            .status_text = "pending 006"
        }
    }
}
"#
}

fn make_game_slot(project: &ForgeProject) -> CreationSlot {
    CreationSlot {
        project_id: project.revision.project_id.clone(),
        revision_seq: project.revision.seq,
        owner_key: SourceKey::new(
            &project.revision.project_id,
            "app",
            "App",
            vec![],
            vec!["on".into(), "EnterGame".into()],
        ),
        action: "EnterGame".into(),
        target_kind: "game-2d".into(),
    }
}

fn make_filter_slot(project: &ForgeProject) -> CreationSlot {
    CreationSlot {
        project_id: project.revision.project_id.clone(),
        revision_seq: project.revision.seq,
        owner_key: SourceKey::new(
            &project.revision.project_id,
            "app",
            "App",
            vec![],
            vec!["on".into(), "FilterFavorites".into()],
        ),
        action: "FilterFavorites".into(),
        target_kind: "app-filter".into(),
    }
}

fn write_project_app(dir: &std::path::Path, content: &str) {
    fs::create_dir_all(dir.join("src").join("front")).unwrap();
    fs::write(dir.join("src").join("front").join("app.at"), content).unwrap();
}

fn slot_reply(content: String) -> ReplayProvider {
    ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(
        move |job_id, ctx, _| {
            assert_eq!(ctx.authorized_files.len(), 1);
            assert!(ctx.authorized_files.contains_key("src/front/app.at"));
            assert!(ctx.selection.is_none());
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: content.clone(),
                }],
                assets: vec![],
                explanation: "Bind the selected slot".into(),
                requested_tools: vec![],
                requested_grants: vec![],
            }))
        },
    ))])
}

#[test]
fn plan043_filter_slot_preserves_siblings_and_rejects_an_unrelated_owner() {
    let tmp = TempDir::new().unwrap();
    write_project_app(tmp.path(), notes_unbound_source());
    fs::write(tmp.path().join("private.at"), "// unrelated file").unwrap();
    let mut session = ForgeAppSession::open(tmp.path()).unwrap();
    let memory = ProjectMemoryStore::open(&session.project).unwrap();
    let slot = make_filter_slot(&session.project);
    let mut coord = ProgressiveCoordinator::new();
    let mut bind = |slot, provider: &ReplayProvider| {
        coord.trigger_slot(
            &mut session,
            slot,
            true,
            false,
            Some("只看收藏"),
            &memory,
            provider,
            &CancelToken::new(),
        )
    };
    let bound = notes_unbound_source()
        .replace("filter_bound bool = false", "filter_bound bool = true")
        .replace("Awaiting first filter (006)", "Ready")
        .replace(
            r#".status_text = "pending 006""#,
            r#".filter_mode = "favorites""#,
        );
    let valid = slot_reply(bound.clone());
    let mut unrelated = slot.clone();
    unrelated.owner_key.member_path = vec!["on".into(), "AddNote".into()];
    assert!(matches!(
        bind(unrelated, &valid),
        Err(ProgressiveError::Agent(
            forge_agent::AgentError::ScopeViolation(_)
        ))
    ));
    assert!(valid.recorded_prompts.lock().unwrap().is_empty());
    for change in [
        bound.replace("随笔笔记", "unrelated title"),
        bound.replace(".note_count += 1", ".note_count += 9"),
        bound.replace("收藏筛选", "different control"),
        bound.replace("// Notes App", "// different comment"),
    ] {
        assert!(matches!(
            bind(slot.clone(), &slot_reply(change)),
            Err(ProgressiveError::Agent(
                forge_agent::AgentError::ScopeViolation(_)
            ))
        ));
    }
    let SlotTriggerOutcome::PreviewReady { job_id, .. } = bind(slot, &valid).unwrap() else {
        panic!("expected filter preview")
    };
    assert_eq!(
        session.project.source_files["src/front/app.at"],
        notes_unbound_source()
    );
    coord
        .accept_slot_proposal(&mut session, &job_id, None)
        .unwrap();
    let obs = session.live.dispatch_event("FilterFavorites", &[]).unwrap();
    assert_eq!(obs.states["filter_mode"], "favorites");
    let obs = session.live.dispatch_event("AddNote", &[]).unwrap();
    assert_eq!(obs.states["note_count"], "2");
    session.close();
}

#[test]
fn plan043_game_slot_can_add_members_to_its_own_component() {
    let tmp = TempDir::new().unwrap();
    let template = forge_app::TemplateRegistry::with_builtins()
        .verify_template("game-2d-home-mit")
        .unwrap();
    let src = &template.files["src/front/app.at"];
    write_project_app(tmp.path(), src);
    let mut session = ForgeAppSession::open(tmp.path()).unwrap();
    let memory = ProjectMemoryStore::open(&session.project).unwrap();
    let slot = make_game_slot(&session.project);
    let mut coord = ProgressiveCoordinator::new();
    let bound = src
        .replace("        SelectChapter", "        MovePlayer\n        SelectChapter")
        .replace("var entry_count int = 0", "var entry_count int = 0\n        var slot_bound bool = true\n        var player_x int = 0")
        .replace("Awaiting first scene (006)", "Ready")
        .replace("Entering scene.first (pending 006)", "Playing")
        .replace(".SelectChapter ->", ".MovePlayer -> { .player_x += 1 }\n        .SelectChapter ->");
    let SlotTriggerOutcome::PreviewReady { job_id, .. } = coord
        .trigger_slot(
            &mut session,
            slot.clone(),
            true,
            false,
            Some("创建能移动的村庄"),
            &memory,
            &slot_reply(bound),
            &CancelToken::new(),
        )
        .unwrap()
    else {
        panic!("expected game preview")
    };
    coord
        .accept_slot_proposal(&mut session, &job_id, None)
        .unwrap();
    assert!(matches!(
        resolve_slot_binding(&session.project, &slot),
        SlotBindingState::Bound { .. }
    ));
    let obs = session.live.dispatch_event("MovePlayer", &[]).unwrap();
    assert_eq!(obs.states["player_x"], "1");
    session.undo().unwrap();
    assert_eq!(session.project.source_files["src/front/app.at"], *src);
    session.close();
}

#[test]
fn v_flow_ask() {
    // Also verify Studio Shell updates (`apps/forge/src/front/app.at`) compile under ACE.
    let shell_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("apps")
        .join("forge")
        .join("src")
        .join("front")
        .join("app.at");
    let shell_src = fs::read_to_string(&shell_path).unwrap();
    let mut shell_map = BTreeMap::new();
    shell_map.insert("src/front/app.at".into(), shell_src);
    LanguagePort::verify_project(&shell_map).expect("updated studio shell compiles cleanly");

    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("village_ask");
    write_project_app(&proj_dir, game_unbound_source());

    let mut session = ForgeAppSession::open(&proj_dir).unwrap();
    let slot = make_game_slot(&session.project);
    assert_eq!(
        resolve_slot_binding(&session.project, &slot),
        SlotBindingState::Unbound
    );

    let memory = ProjectMemoryStore::open(&session.project).unwrap();
    let provider = real_provider();
    let mut coord = ProgressiveCoordinator::new();
    let cancel = CancelToken::new();

    // Double click unbound EnterGame -> produces exactly 1 question, reused on 2nd click.
    let first = coord
        .trigger_slot(
            &mut session,
            slot.clone(),
            true,
            false,
            None,
            &memory,
            &provider,
            &cancel,
        )
        .unwrap();
    let q1 = match first {
        SlotTriggerOutcome::NeedsQuestion(q) => q,
        other => panic!("expected NeedsQuestion, got {other:?}"),
    };
    assert_eq!(q1.prompt, "你希望的第一个场景是什么样的？");
    assert_eq!(
        coord.active_question_count(&session.project.revision.project_id),
        1
    );

    let second = coord
        .trigger_slot(
            &mut session,
            slot.clone(),
            true,
            false,
            None,
            &memory,
            &provider,
            &cancel,
        )
        .unwrap();
    match second {
        SlotTriggerOutcome::NeedsQuestion(q2) => assert_eq!(q1.question_id, q2.question_id),
        other => panic!("expected deduplicated NeedsQuestion, got {other:?}"),
    }
    assert_eq!(
        coord.active_question_count(&session.project.revision.project_id),
        1
    );

    // Choose DeferLater -> no binding created
    let defer = coord
        .answer_question(
            &mut session,
            &q1.question_id,
            SlotAnswer::DeferLater,
            &memory,
            &provider,
            &cancel,
        )
        .unwrap();
    assert_eq!(defer, SlotAnswerOutcome::DeferredOrCancelled);
    assert_eq!(
        resolve_slot_binding(&session.project, &slot),
        SlotBindingState::Unbound
    );
    assert_eq!(
        coord.active_question_count(&session.project.revision.project_id),
        0
    );

    // Trigger again, answer with description -> real LLM generates preview
    let third = coord
        .trigger_slot(
            &mut session,
            slot.clone(),
            true,
            false,
            None,
            &memory,
            &provider,
            &cancel,
        )
        .unwrap();
    let q3 = match third {
        SlotTriggerOutcome::NeedsQuestion(q) => q,
        other => panic!("expected NeedsQuestion, got {other:?}"),
    };
    let ans = coord
        .answer_question(
            &mut session,
            &q3.question_id,
            SlotAnswer::Describe("带河流、木桥和向导老人的安静山村首场景".into()),
            &memory,
            &provider,
            &cancel,
        )
        .expect("real LLM binds game entry slot");
    let job_id = match ans {
        SlotAnswerOutcome::PreviewReady { job_id, .. } => job_id,
        other => panic!("expected PreviewReady, got {other:?}"),
    };

    // Prior to accept, on-disk project source still remains unbound.
    assert_eq!(
        resolve_slot_binding(&session.project, &slot),
        SlotBindingState::Unbound
    );

    // Accept -> atomic commit binds slot + target.
    coord
        .accept_slot_proposal(&mut session, &job_id, None)
        .expect("accept binds slot atomically");
    assert!(matches!(
        resolve_slot_binding(&session.project, &slot),
        SlotBindingState::Bound { .. }
    ));
    session.close();

    // Reopen -> clicking EnterGame triggers zero questions and runs business logic in AV!
    let mut reopened = ForgeAppSession::open(&proj_dir).unwrap();
    let slot_reopened = make_game_slot(&reopened.project);
    assert!(matches!(
        resolve_slot_binding(&reopened.project, &slot_reopened),
        SlotBindingState::Bound { .. }
    ));
    let outcome_after = coord
        .trigger_slot(
            &mut reopened,
            slot_reopened,
            true,
            false,
            None,
            &memory,
            &provider,
            &cancel,
        )
        .unwrap();
    assert_eq!(outcome_after, SlotTriggerOutcome::IgnoredBusinessRun);
    let _obs = reopened
        .live
        .dispatch_event("EnterGame", &[])
        .expect("bound EnterGame runs directly in AV");
    reopened.close();
}

#[test]
fn v_flow_app() {
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("notes_filter_app");
    write_project_app(&proj_dir, notes_unbound_source());

    let mut session = ForgeAppSession::open(&proj_dir).unwrap();
    let slot = make_filter_slot(&session.project);
    let mut memory = ProjectMemoryStore::open(&session.project).unwrap();
    let provider = real_provider();
    let mut coord = ProgressiveCoordinator::new();
    let cancel = CancelToken::new();

    // Play mode, Edit mode, disabled control, and runtime error MUST NOT trigger guidance!
    session.set_mode(InteractionMode::Play);
    assert_eq!(
        coord
            .trigger_slot(
                &mut session,
                slot.clone(),
                true,
                false,
                None,
                &memory,
                &provider,
                &cancel
            )
            .unwrap(),
        SlotTriggerOutcome::IgnoredBusinessRun
    );
    session.set_mode(InteractionMode::Edit);
    assert_eq!(
        coord
            .trigger_slot(
                &mut session,
                slot.clone(),
                true,
                false,
                None,
                &memory,
                &provider,
                &cancel
            )
            .unwrap(),
        SlotTriggerOutcome::IgnoredBusinessRun
    );
    session.set_mode(InteractionMode::Create);
    assert_eq!(
        coord
            .trigger_slot(
                &mut session,
                slot.clone(),
                false,
                false,
                None,
                &memory,
                &provider,
                &cancel
            )
            .unwrap(),
        SlotTriggerOutcome::IgnoredBusinessRun
    );
    assert_eq!(
        coord
            .trigger_slot(
                &mut session,
                slot.clone(),
                true,
                true,
                None,
                &memory,
                &provider,
                &cancel
            )
            .unwrap(),
        SlotTriggerOutcome::IgnoredBusinessRun
    );

    // Direct known description skips questioning and prepares preview immediately.
    let direct = coord
        .trigger_slot(
            &mut session,
            slot.clone(),
            true,
            false,
            Some("点击收藏筛选时将 filter_mode 设为 favorites，并设置 filter_bound = true，显示只看收藏状态"),
            &memory,
            &provider,
            &cancel,
        )
        .expect("direct description generates preview");
    let job_id = match direct {
        SlotTriggerOutcome::PreviewReady { job_id, .. } => job_id,
        other => panic!("expected direct PreviewReady, got {other:?}"),
    };
    assert_eq!(
        coord.active_question_count(&session.project.revision.project_id),
        0
    );

    coord
        .accept_slot_proposal(&mut session, &job_id, None)
        .expect("accept filter binding");
    assert!(matches!(
        resolve_slot_binding(&session.project, &slot),
        SlotBindingState::Bound { .. }
    ));

    // Confirm a project preference, then Undo -> slot returns to Unbound and memory does NOT auto-republish.
    memory
        .confirm(
            &session.project,
            "默认保留简洁筛选状态栏",
            vec![slot.owner_key.clone()],
            &[],
        )
        .unwrap();
    let seq_before_undo = session.project.revision.seq;
    session.undo().unwrap();
    assert_eq!(
        resolve_slot_binding(&session.project, &slot),
        SlotBindingState::Unbound
    );
    assert_eq!(session.project.revision.seq, seq_before_undo + 1);

    // Redo -> restores bound slot and runs in AV.
    session.redo().unwrap();
    assert!(matches!(
        resolve_slot_binding(&session.project, &slot),
        SlotBindingState::Bound { .. }
    ));
    let _obs = session
        .live
        .dispatch_event("FilterFavorites", &[])
        .expect("redone filter slot runs cleanly in AV");
    session.close();
}

#[test]
fn v_flow_mem() {
    let tmp = TempDir::new().unwrap();
    let proj_a_dir = tmp.path().join("proj_a");
    let proj_b_dir = tmp.path().join("proj_b");
    write_project_app(&proj_a_dir, game_unbound_source());
    write_project_app(&proj_b_dir, notes_unbound_source());

    let session_a = ForgeAppSession::open(&proj_a_dir).unwrap();
    let slot_a = make_game_slot(&session_a.project);
    let mut mem_a = ProjectMemoryStore::open(&session_a.project).unwrap();

    // Confirm preference in A (with secret redaction safeguard check).
    let secret = SecretString::new("sk-top-secret-999");
    let pref = mem_a
        .confirm(
            &session_a.project,
            "偏好安静山村与暖色木屋 sk-top-secret-999",
            vec![slot_a.owner_key.clone()],
            &[secret],
        )
        .unwrap();
    assert!(!pref.text.contains("sk-top-secret-999"));
    assert!(pref.text.contains("偏好安静山村与暖色木屋"));
    session_a.close();

    // Reopen A and verify allowed preference enters provider context.
    let mut session_a2 = ForgeAppSession::open(&proj_a_dir).unwrap();
    let mem_a2 = ProjectMemoryStore::open(&session_a2.project).unwrap();
    let replay = ReplayProvider::new(vec![
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: game_bound_source("山村木屋"),
                }],
                assets: Vec::<ProposalAssetDecl>::new(),
                explanation: "Bind A".into(),
                requested_tools: vec!["propose_changeset".into()],
                requested_grants: vec!["graphics".into(), "input".into()],
            }))
        })),
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: notes_unbound_source()
                        .replace("filter_bound bool = false", "filter_bound bool = true")
                        .replace("pending 006", "filtered")
                        .replace("Awaiting first filter (006)", "filtered"),
                }],
                assets: Vec::<ProposalAssetDecl>::new(),
                explanation: "Bind B".into(),
                requested_tools: vec!["propose_changeset".into()],
                requested_grants: vec!["graphics".into(), "input".into()],
            }))
        })),
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: game_bound_source("水车竹林"),
                }],
                assets: Vec::<ProposalAssetDecl>::new(),
                explanation: "Bind A updated".into(),
                requested_tools: vec!["propose_changeset".into()],
                requested_grants: vec!["graphics".into(), "input".into()],
            }))
        })),
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: game_bound_source("清风渡口"),
                }],
                assets: Vec::<ProposalAssetDecl>::new(),
                explanation: "Bind A after delete".into(),
                requested_tools: vec!["propose_changeset".into()],
                requested_grants: vec!["graphics".into(), "input".into()],
            }))
        })),
    ]);

    let mut coord = ProgressiveCoordinator::new();
    let cancel = CancelToken::new();
    let slot_a2 = make_game_slot(&session_a2.project);
    coord
        .trigger_slot(
            &mut session_a2,
            slot_a2,
            true,
            false,
            Some("建立首场景"),
            &mem_a2,
            &replay,
            &cancel,
        )
        .unwrap();
    {
        let prompts = replay.recorded_prompts.lock().unwrap();
        assert!(prompts[0].contains("偏好安静山村与暖色木屋"));
        assert!(!prompts[0].contains("sk-top-secret-999"));
    }

    // Open B -> isolated memory, zero A leakage.
    let mut session_b = ForgeAppSession::open(&proj_b_dir).unwrap();
    let mem_b = ProjectMemoryStore::open(&session_b.project).unwrap();
    assert!(mem_b
        .valid_preferences_for_context(&session_b.project)
        .is_empty());
    let slot_b = make_filter_slot(&session_b.project);
    coord
        .trigger_slot(
            &mut session_b,
            slot_b,
            true,
            false,
            Some("绑定收藏筛选"),
            &mem_b,
            &replay,
            &cancel,
        )
        .unwrap();
    {
        let prompts = replay.recorded_prompts.lock().unwrap();
        assert!(!prompts[1].contains("偏好安静山村与暖色木屋"));
    }
    session_b.close();

    // Correct preference in A -> verify updated prompt carries correction.
    let mut coord2 = ProgressiveCoordinator::new();
    let mut mem_a2 = mem_a2;
    mem_a2
        .correct(&session_a2.project, &pref.id, "偏好河畔水车与竹林", &[])
        .unwrap();
    let slot_a2_c = make_game_slot(&session_a2.project);
    coord2
        .trigger_slot(
            &mut session_a2,
            slot_a2_c,
            true,
            false,
            Some("再次建立首场景"),
            &mem_a2,
            &replay,
            &cancel,
        )
        .unwrap();
    {
        let prompts = replay.recorded_prompts.lock().unwrap();
        assert!(prompts[2].contains("偏好河畔水车与竹林"));
        assert!(!prompts[2].contains("偏好安静山村与暖色木屋"));
    }

    // Delete preference in A -> ordinary .at source bytes remain identical, next call excludes it.
    let app_sha_before = session_a2
        .project
        .revision
        .files
        .get("src/front/app.at")
        .cloned();
    assert!(mem_a2.delete(&pref.id).unwrap());
    let mut coord3 = ProgressiveCoordinator::new();
    let slot_a2_d = make_game_slot(&session_a2.project);
    coord3
        .trigger_slot(
            &mut session_a2,
            slot_a2_d,
            true,
            false,
            Some("无偏好新建首场景"),
            &mem_a2,
            &replay,
            &cancel,
        )
        .unwrap();
    assert_eq!(
        session_a2
            .project
            .revision
            .files
            .get("src/front/app.at")
            .cloned(),
        app_sha_before
    );
    {
        let prompts = replay.recorded_prompts.lock().unwrap();
        assert!(!prompts[3].contains("偏好河畔水车与竹林"));
    }

    // Re-confirm preference, externally edit `.at` file on disk + reload -> stale preference ignored!
    mem_a2
        .confirm(
            &session_a2.project,
            "旧版本偏好不应跨外部改动",
            vec![make_game_slot(&session_a2.project).owner_key],
            &[],
        )
        .unwrap();
    let modified_src = game_unbound_source().replace("山村物语", "外部编辑山村");
    fs::write(proj_a_dir.join("src/front/app.at"), modified_src).unwrap();
    session_a2.project.reload_from_disk().unwrap();
    assert!(
        mem_a2
            .valid_preferences_for_context(&session_a2.project)
            .is_empty(),
        "externally modified source must invalidate stale preference"
    );
    session_a2.close();
}

#[test]
fn v_flow_late() {
    let tmp = TempDir::new().unwrap();
    let proj_a_dir = tmp.path().join("late_a");
    let proj_b_dir = tmp.path().join("late_b");
    write_project_app(&proj_a_dir, game_unbound_source());
    write_project_app(&proj_b_dir, notes_unbound_source());

    let mut session_a = ForgeAppSession::open(&proj_a_dir).unwrap();
    let mut session_b = ForgeAppSession::open(&proj_b_dir).unwrap();
    let mem_a = ProjectMemoryStore::open(&session_a.project).unwrap();
    let slot_a = make_game_slot(&session_a.project);

    let mut coord = ProgressiveCoordinator::new();
    let cancel = CancelToken::new();
    let ask = coord
        .trigger_slot(
            &mut session_a,
            slot_a.clone(),
            true,
            false,
            None,
            &mem_a,
            &ReplayProvider::new(vec![]),
            &cancel,
        )
        .unwrap();
    let q_id = match ask {
        SlotTriggerOutcome::NeedsQuestion(q) => q.question_id,
        other => panic!("expected question, got {other:?}"),
    };

    // 1. Simulate closing project A while late model proposal returns -> must be ignored cleanly
    // and never touch A or newly open B.
    let sha_a_before = session_a.project.revision.content_digest();
    let sha_b_before = session_b.project.revision.content_digest();
    let late_provider = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(
        |job_id, ctx, cancel| {
            // Mid-flight cancel / close signal
            cancel.cancel();
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: game_bound_source("迟到场景"),
                }],
                assets: Vec::<ProposalAssetDecl>::new(),
                explanation: "Late completion".into(),
                requested_tools: vec!["propose_changeset".into()],
                requested_grants: vec!["graphics".into(), "input".into()],
            }))
        },
    ))]);
    let cancel_late = CancelToken::new();
    let err_late = coord
        .answer_question(
            &mut session_a,
            &q_id,
            SlotAnswer::Describe("安静山村".into()),
            &mem_a,
            &late_provider,
            &cancel_late,
        )
        .expect_err("late completion after cancel/close must fail cleanly");
    assert!(matches!(err_late, ProgressiveError::Cancelled(_)));
    coord.close_project(&session_a.project.revision.project_id);
    session_b.project.reload_from_disk().unwrap();
    assert_eq!(session_b.project.revision.content_digest(), sha_b_before);
    session_a.project.reload_from_disk().unwrap();
    assert_eq!(session_a.project.revision.content_digest(), sha_a_before);
    session_b.close();

    // 2. Reopen A -> trigger + answer with UseRecommendation + inject publish fault -> atomic recovery!
    coord.reopen_project(&session_a.project.revision.project_id);
    let mut coord_clean = ProgressiveCoordinator::new();
    let cancel_ok = CancelToken::new();
    let q_fault = match coord_clean
        .trigger_slot(
            &mut session_a,
            slot_a.clone(),
            true,
            false,
            None,
            &mem_a,
            &ReplayProvider::new(vec![]),
            &cancel_ok,
        )
        .unwrap()
    {
        SlotTriggerOutcome::NeedsQuestion(q) => q,
        other => panic!("expected question, got {other:?}"),
    };

    let rec_provider = ReplayProvider::new(vec![
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: game_bound_source("推荐山村河畔"),
                }],
                assets: Vec::<ProposalAssetDecl>::new(),
                explanation: "Use recommendation".into(),
                requested_tools: vec!["propose_changeset".into()],
                requested_grants: vec!["graphics".into(), "input".into()],
            }))
        })),
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: game_bound_source("推荐山村河畔"),
                }],
                assets: Vec::<ProposalAssetDecl>::new(),
                explanation: "Retry recommendation".into(),
                requested_tools: vec!["propose_changeset".into()],
                requested_grants: vec!["graphics".into(), "input".into()],
            }))
        })),
    ]);

    let job_fault = match coord_clean
        .answer_question(
            &mut session_a,
            &q_fault.question_id,
            SlotAnswer::UseRecommendation,
            &mem_a,
            &rec_provider,
            &cancel_ok,
        )
        .unwrap()
    {
        SlotAnswerOutcome::PreviewReady { job_id, .. } => job_id,
        other => panic!("expected PreviewReady, got {other:?}"),
    };

    let err_fault = coord_clean
        .accept_slot_proposal(
            &mut session_a,
            &job_fault,
            Some(PublishFault::FailAtFile(0)),
        )
        .expect_err("injected publish fault must error cleanly");
    let _ = err_fault;
    session_a.close();

    // Recover journal: entry & target roll back together cleanly!
    ForgeProject::recover(&proj_a_dir).expect("recover interrupted publish");
    let mut recovered_session = ForgeAppSession::open(&proj_a_dir).unwrap();
    assert_eq!(
        resolve_slot_binding(&recovered_session.project, &slot_a),
        SlotBindingState::Unbound
    );

    // 3. Retry cleanly using recommendation -> commits cleanly & runs real AV scene!
    let slot_retry = make_game_slot(&recovered_session.project);
    let q_retry = match coord_clean
        .trigger_slot(
            &mut recovered_session,
            slot_retry,
            true,
            false,
            None,
            &mem_a,
            &rec_provider,
            &cancel_ok,
        )
        .unwrap()
    {
        SlotTriggerOutcome::NeedsQuestion(q) => q,
        other => panic!("expected question, got {other:?}"),
    };
    let job_retry = match coord_clean
        .answer_question(
            &mut recovered_session,
            &q_retry.question_id,
            SlotAnswer::UseRecommendation,
            &mem_a,
            &rec_provider,
            &cancel_ok,
        )
        .unwrap()
    {
        SlotAnswerOutcome::PreviewReady { job_id, .. } => job_id,
        other => panic!("expected PreviewReady, got {other:?}"),
    };

    coord_clean
        .accept_slot_proposal(&mut recovered_session, &job_retry, None)
        .expect("clean retry binds slot");
    assert!(matches!(
        resolve_slot_binding(
            &recovered_session.project,
            &make_game_slot(&recovered_session.project)
        ),
        SlotBindingState::Bound { .. }
    ));
    let obs = recovered_session
        .live
        .dispatch_event("EnterGame", &[])
        .unwrap();
    assert_eq!(
        obs.states.get("scene_name").map(|s| s.as_str()),
        Some("推荐山村河畔")
    );
    let registry_ref = recovered_session.registry.clone();
    recovered_session.close();
    assert_eq!(registry_ref.snapshot().active_sessions, 0);
    assert_eq!(registry_ref.snapshot().active_staging_dirs, 0);
}

#[test]
fn plan043_slot_tokens_and_preferences_survive_undo_then_process_restart() {
    // Each child starts with a fresh process-local counter, as after a Studio restart.
    const CHILD: &str = "FORGE_TEST_REOPEN_SLOT_PROJECT";
    if let Some(path) = std::env::var_os(CHILD) {
        let mut session = ForgeAppSession::open(std::path::Path::new(&path)).unwrap();
        let mut memory = ProjectMemoryStore::open(&session.project).unwrap();
        let phase = memory.list().len();
        memory
            .confirm(
                &session.project,
                &format!("Preference {phase}"),
                vec![],
                &[],
            )
            .unwrap();
        let slot = make_game_slot(&session.project);
        let mut coord = ProgressiveCoordinator::new();
        let SlotTriggerOutcome::PreviewReady { job_id, .. } = coord
            .trigger_slot(
                &mut session,
                slot,
                true,
                false,
                Some("Create scene"),
                &memory,
                &slot_reply(game_bound_source("木桥")),
                &CancelToken::new(),
            )
            .unwrap()
        else {
            panic!("expected game preview")
        };
        coord
            .accept_slot_proposal(&mut session, &job_id, None)
            .unwrap();
        if phase == 0 {
            session.undo().unwrap();
        }
        session.close();
        return;
    }
    let tmp = TempDir::new().unwrap();
    write_project_app(tmp.path(), game_unbound_source());
    for _ in 0..2 {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "plan043_slot_tokens_and_preferences_survive_undo_then_process_restart",
                "--nocapture",
            ])
            .env(CHILD, tmp.path())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let session = ForgeAppSession::open(tmp.path()).unwrap();
    let memory = ProjectMemoryStore::open(&session.project).unwrap();
    assert_eq!(memory.list().len(), 2);
    assert_ne!(memory.list()[0].id, memory.list()[1].id);
    assert!(matches!(
        resolve_slot_binding(&session.project, &make_game_slot(&session.project)),
        SlotBindingState::Bound { .. }
    ));
    session.close();
}
