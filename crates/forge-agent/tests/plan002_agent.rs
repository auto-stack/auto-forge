use forge_agent::{
    validate_proposal, AgentError, AgentOrchestrator, ClarificationAnswer, ContentBlockDelta,
    ContextSnapshot, JobState, Proposal, ProposalFilePatch, ProposalPolicy, ProviderReply,
    RealHttpProvider, ReplayProvider, ReplayStep, SecretString, StreamEvent, TargetScope,
    MAX_PATCH_BYTES, MAX_PROPOSAL_FILES,
};
use forge_project::{FileEditKind, ForgeProject, PublishFault, SourceKey};
use forge_runtime::preview::OwnerRegistry;
use forge_runtime::{PreviewGrants, PreviewRequest, PreviewSession, ViewportTransform};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

const COUNTER_SRC: &str = include_str!("../../../fixtures/plan001/counter/src/front/app.at");

fn copy_counter(root: &Path) {
    let dest = root.join("src/front/app.at");
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(dest, COUNTER_SRC).unwrap();
}

const ADDTWO_COUNTER_SRC: &str = r#"// AutoForge PLAN-001 Counter fixture (ordinary Auto Node UI)
// Author note: keep this header comment byte-for-byte intact across edits.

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
                button "Reset" { onclick: .Reset }
                button "+" { onclick: .Inc }
                button "+2" { onclick: .AddTwo }
            }
        }
    }

    on {
        .Inc -> { .count += 1 }
        .Dec -> { .count -= 1 }
        .Reset -> { .count = 0 }
        .AddTwo -> { .count += 2 }
    }
}
"#;

#[test]
fn v_agent_model() {
    let provider = RealHttpProvider::from_env_or_arkcli()
        .expect("real LLM provider must be configured via env or ~/.arkcli");

    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("real_model_counter");
    copy_counter(&dir);

    let mut project = ForgeProject::open(&dir).unwrap();
    let registry = OwnerRegistry::default();
    let mut orch = AgentOrchestrator::new(ProposalPolicy::default(), 2);
    orch.register_secret(provider.config.api_key.clone());

    let pid = project.revision.project_id.clone();
    let app_key = SourceKey::new(&pid, "app", "App", vec![], vec![]);

    let prompt = "In src/front/app.at, add a unit message `AddTwo` to `msg { ... }`, add a `button \"+2\" { onclick: .AddTwo }` inside `row { ... }`, and add `.AddTwo -> { .count += 2 }` inside `on { ... }`. Keep `Inc`, `Dec`, `Reset`, the `Counter: ${.count}` text, and existing author comments intact.";

    let sub = orch
        .submit_and_prepare(
            &project,
            &provider,
            &registry,
            "App",
            None,
            TargetScope::SingleInstance { key: app_key },
            prompt,
            Vec::new(),
        )
        .expect("real provider must produce compilable AddTwo proposal");

    assert_eq!(sub.state, JobState::PreviewReady);
    assert!(
        !sub.stream_events.is_empty(),
        "real provider must emit StreamEvents"
    );

    // Author root is still untouched until user accepts!
    assert!(!fs::read_to_string(dir.join("src/front/app.at"))
        .unwrap()
        .contains("AddTwo"));

    // Accept and execute in a real AV PreviewSession: 3x AddTwo == 6, Reset == 0
    let rev2 = orch.accept_job(&mut project, &sub.job_id, None).unwrap();
    assert_eq!(rev2.seq, 2);

    let mut live = PreviewSession::start(
        PreviewRequest {
            project_id: pid,
            revision_seq: project.revision.seq,
            candidate_files: project.source_files.clone(),
            candidate_assets: BTreeMap::new(),
            grants: PreviewGrants::default_minimal(),
            viewport: ViewportTransform::default(),
        },
        Some(registry.clone()),
    )
    .unwrap();

    live.dispatch_event("AddTwo", &[]).unwrap();
    live.dispatch_event("AddTwo", &[]).unwrap();
    let obs6 = live.dispatch_event("AddTwo", &[]).unwrap();
    assert_eq!(obs6.states.get("count").map(String::as_str), Some("6"));

    let obs0 = live.dispatch_event("Reset", &[]).unwrap();
    assert_eq!(obs0.states.get("count").map(String::as_str), Some("0"));
    live.close();

    // Reopen from disk and verify AddTwo survives persistence
    drop(project);
    let reopened = ForgeProject::open(&dir).unwrap();
    assert!(reopened.source_files["src/front/app.at"].contains("AddTwo"));

    // Ensure secret NEVER leaked into persisted job file
    let job_disk =
        fs::read_to_string(dir.join(".forge/jobs").join(format!("{}.json", sub.job_id))).unwrap();
    assert!(!job_disk.contains(provider.config.api_key.expose()));

    assert_eq!(registry.snapshot().active_sessions, 0);
    assert_eq!(registry.snapshot().active_staging_dirs, 0);
}

#[test]
fn v_agent_replay() {
    // 1. StreamEvent JSON roundtrip
    let ev = StreamEvent::ContentBlockDelta {
        index: 0,
        delta: ContentBlockDelta::InputJsonDelta {
            partial_json: "{\"edits\":[]}".into(),
        },
    };
    let round: StreamEvent = serde_json::from_str(&serde_json::to_string(&ev).unwrap()).unwrap();
    assert_eq!(round, ev);

    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("replay_proj");
    copy_counter(&dir);
    let mut project = ForgeProject::open(&dir).unwrap();
    let pid = project.revision.project_id.clone();
    let app_key = SourceKey::new(&pid, "app", "App", vec![], vec![]);

    // Context hash changes if ANY single byte of source changes
    let ctx_a = ContextSnapshot::build(
        &pid,
        project.revision.clone(),
        "r1",
        "App",
        None,
        TargetScope::SingleInstance {
            key: app_key.clone(),
        },
        &project.source_files,
        Vec::new(),
        Vec::new(),
    );
    let mut modified_files = project.source_files.clone();
    modified_files
        .get_mut("src/front/app.at")
        .unwrap()
        .push(' ');
    let ctx_b = ContextSnapshot::build(
        &pid,
        project.revision.clone(),
        "r1",
        "App",
        None,
        TargetScope::SingleInstance {
            key: app_key.clone(),
        },
        &modified_files,
        Vec::new(),
        Vec::new(),
    );
    assert_ne!(ctx_a.context_hash, ctx_b.context_hash);

    // 2. Replay bad source -> diagnostic -> repair -> success
    let registry = OwnerRegistry::default();
    let mut orch = AgentOrchestrator::new(ProposalPolicy::default(), 2);
    let provider = ReplayProvider::new(vec![
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    // Intentional error: nonexistent model field `.nonexistent_field`
                    new_content: COUNTER_SRC.replace(".count += 1", ".nonexistent_field += 1"),
                }],
                assets: vec![],
                explanation: "broken first try".into(),
                requested_tools: vec![],
                requested_grants: vec![],
            }))
        })),
        ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
            // Repair step must receive the diagnostic from the first failed compile!
            assert!(
                !ctx.diagnostics.is_empty(),
                "repair attempt must receive prior diagnostics"
            );
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: ADDTWO_COUNTER_SRC.into(),
                }],
                assets: vec![],
                explanation: "repaired AddTwo".into(),
                requested_tools: vec![],
                requested_grants: vec![],
            }))
        })),
    ]);

    let sub = orch
        .submit_and_prepare(
            &project,
            &provider,
            &registry,
            "App",
            None,
            TargetScope::SingleInstance { key: app_key },
            "add AddTwo",
            Vec::new(),
        )
        .unwrap();
    assert_eq!(sub.state, JobState::PreviewReady);
    let job_rec = &orch.jobs[&sub.job_id];
    assert_eq!(job_rec.repair_attempts, 1);

    orch.accept_job(&mut project, &sub.job_id, None).unwrap();
    assert!(project.source_files["src/front/app.at"].contains("AddTwo"));
    assert_eq!(registry.snapshot().active_sessions, 0);
}

#[test]
fn v_agent_stale() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("stale_proj");
    copy_counter(&dir);
    let mut project = ForgeProject::open(&dir).unwrap();
    let pid = project.revision.project_id.clone();
    let app_key = SourceKey::new(&pid, "app", "App", vec![], vec![]);

    let registry = OwnerRegistry::default();
    let mut orch = AgentOrchestrator::default();
    let provider = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.into(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: "src/front/app.at".into(),
                kind: FileEditKind::Modify,
                new_content: ADDTWO_COUNTER_SRC.into(),
            }],
            assets: vec![],
            explanation: "add AddTwo".into(),
            requested_tools: vec![],
            requested_grants: vec![],
        }))
    }))]);

    let sub = orch
        .submit_and_prepare(
            &project,
            &provider,
            &registry,
            "App",
            None,
            TargetScope::SingleInstance {
                key: app_key.clone(),
            },
            "add AddTwo",
            Vec::new(),
        )
        .unwrap();

    // User manually edits label while job is waiting in PreviewReady!
    let reset_key = SourceKey::new(
        &pid,
        "app",
        "App",
        vec![],
        vec![
            "view".into(),
            "col[0]".into(),
            "row[0]".into(),
            "button[Reset]".into(),
        ],
    );
    let manual_cs = project
        .plan_edit(&forge_project::EditIntent {
            base_revision: project.revision.clone(),
            target: reset_key,
            kind: forge_project::EditKind::SetLiteralString("Clear".into()),
            commit_token: "manual-concurrent".into(),
        })
        .unwrap();
    project.apply_changeset(&manual_cs, None).unwrap();

    // Attempting to accept stale job MUST fail and leave manual edit intact
    let err = orch
        .accept_job(&mut project, &sub.job_id, None)
        .unwrap_err();
    assert!(matches!(err, AgentError::StaleContext { .. }));
    assert!(project.source_files["src/front/app.at"].contains("button \"Clear\""));
    assert!(!project.source_files["src/front/app.at"].contains("AddTwo"));

    // New job against current revision recovers cleanly
    let provider2 = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.into(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: "src/front/app.at".into(),
                kind: FileEditKind::Modify,
                new_content: ADDTWO_COUNTER_SRC.replace("\"Reset\"", "\"Clear\""),
            }],
            assets: vec![],
            explanation: "add AddTwo on latest rev".into(),
            requested_tools: vec![],
            requested_grants: vec![],
        }))
    }))]);
    let sub2 = orch
        .submit_and_prepare(
            &project,
            &provider2,
            &registry,
            "App",
            None,
            TargetScope::SingleInstance { key: app_key },
            "add AddTwo",
            Vec::new(),
        )
        .unwrap();
    orch.accept_job(&mut project, &sub2.job_id, None).unwrap();

    // Duplicate apply of same job MUST be rejected
    assert!(matches!(
        orch.accept_job(&mut project, &sub2.job_id, None),
        Err(AgentError::AlreadyApplied(_))
    ));
    assert_eq!(registry.snapshot().active_sessions, 0);
}

#[test]
fn v_agent_cancel() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("cancel_proj");
    copy_counter(&dir);
    let mut project = ForgeProject::open(&dir).unwrap();
    let pid = project.revision.project_id.clone();
    let app_key = SourceKey::new(&pid, "app", "App", vec![], vec![]);

    let registry = OwnerRegistry::default();
    let mut orch = AgentOrchestrator::default();

    // 1. Cancel during streaming/provider execution -> zero publish
    let p_stream_cancel =
        ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|_, _, cancel| {
            cancel.cancel();
            Ok(ProviderReply::Cancelled)
        }))]);
    let err = orch
        .submit_and_prepare(
            &project,
            &p_stream_cancel,
            &registry,
            "App",
            None,
            TargetScope::SingleInstance {
                key: app_key.clone(),
            },
            "cancel mid-stream",
            Vec::new(),
        )
        .unwrap_err();
    assert!(matches!(err, AgentError::Cancelled(_)));
    assert_eq!(project.revision.seq, 1);

    // 2. Cancel during PreviewReady -> closes preview session, rejects late accept
    let p_preview_cancel =
        ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: ADDTWO_COUNTER_SRC.into(),
                }],
                assets: vec![],
                explanation: "candidate".into(),
                requested_tools: vec![],
                requested_grants: vec![],
            }))
        }))]);
    let sub = orch
        .submit_and_prepare(
            &project,
            &p_preview_cancel,
            &registry,
            "App",
            None,
            TargetScope::SingleInstance {
                key: app_key.clone(),
            },
            "add AddTwo",
            Vec::new(),
        )
        .unwrap();
    assert_eq!(registry.snapshot().active_sessions, 1);
    orch.cancel_job(&dir, &sub.job_id).unwrap();
    assert_eq!(registry.snapshot().active_sessions, 0);
    assert_eq!(registry.snapshot().active_staging_dirs, 0);
    assert!(matches!(
        orch.accept_job(&mut project, &sub.job_id, None),
        Err(AgentError::Cancelled(_))
    ));

    // 3. Cancel-after-apply MUST be rejected and NEVER roll back accepted revision!
    let p_apply = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.into(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: "src/front/app.at".into(),
                kind: FileEditKind::Modify,
                new_content: ADDTWO_COUNTER_SRC.into(),
            }],
            assets: vec![],
            explanation: "applied".into(),
            requested_tools: vec![],
            requested_grants: vec![],
        }))
    }))]);
    let sub2 = orch
        .submit_and_prepare(
            &project,
            &p_apply,
            &registry,
            "App",
            None,
            TargetScope::SingleInstance { key: app_key },
            "add AddTwo",
            Vec::new(),
        )
        .unwrap();
    orch.accept_job(&mut project, &sub2.job_id, None).unwrap();
    assert!(matches!(
        orch.cancel_job(&dir, &sub2.job_id),
        Err(AgentError::AlreadyApplied(_))
    ));
    assert!(project.source_files["src/front/app.at"].contains("AddTwo"));
}

#[test]
fn v_agent_policy() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("policy_proj");
    copy_counter(&dir);
    let project = ForgeProject::open(&dir).unwrap();
    let pid = project.revision.project_id.clone();
    let policy = ProposalPolicy::default();

    let ctx = ContextSnapshot::build(
        &pid,
        project.revision.clone(),
        "pol-1",
        "App",
        None,
        TargetScope::ProjectWide { confirmed: true },
        &project.source_files,
        Vec::new(),
        Vec::new(),
    );

    // 1. Exact file count boundary: 16 passes, 17 fails!
    let make_files = |n: usize| -> Vec<ProposalFilePatch> {
        (0..n)
            .map(|i| ProposalFilePatch {
                rel_path: format!("src/f{i}.at"),
                kind: FileEditKind::Create,
                new_content: "// ok\n".into(),
            })
            .collect()
    };
    let ok16 = Proposal {
        job_id: ctx.request_id.clone(),
        base_revision: project.revision.clone(),
        context_hash: ctx.context_hash.clone(),
        scope: ctx.scope.clone(),
        edits: make_files(MAX_PROPOSAL_FILES),
        assets: vec![],
        explanation: "16 files".into(),
        requested_tools: vec![],
        requested_grants: vec![],
    };
    assert!(validate_proposal(
        &dir,
        &project.revision,
        &project.source_files,
        &project.source_index,
        &ctx,
        &ok16,
        &policy
    )
    .is_ok());

    let bad17 = Proposal {
        edits: make_files(MAX_PROPOSAL_FILES + 1),
        ..ok16.clone()
    };
    assert!(matches!(
        validate_proposal(
            &dir,
            &project.revision,
            &project.source_files,
            &project.source_index,
            &ctx,
            &bad17,
            &policy
        ),
        Err(AgentError::PolicyBudgetExceeded { .. })
    ));

    // 2. Exact byte budget boundary: 256 KiB passes, 256 KiB + 1 fails!
    let ok_bytes = Proposal {
        edits: vec![ProposalFilePatch {
            rel_path: "src/big.at".into(),
            kind: FileEditKind::Create,
            new_content: "a".repeat(MAX_PATCH_BYTES),
        }],
        ..ok16.clone()
    };
    assert!(validate_proposal(
        &dir,
        &project.revision,
        &project.source_files,
        &project.source_index,
        &ctx,
        &ok_bytes,
        &policy
    )
    .is_ok());

    let bad_bytes = Proposal {
        edits: vec![ProposalFilePatch {
            rel_path: "src/big.at".into(),
            kind: FileEditKind::Create,
            new_content: "a".repeat(MAX_PATCH_BYTES + 1),
        }],
        ..ok16.clone()
    };
    assert!(matches!(
        validate_proposal(
            &dir,
            &project.revision,
            &project.source_files,
            &project.source_index,
            &ctx,
            &bad_bytes,
            &policy
        ),
        Err(AgentError::PolicyBudgetExceeded { .. })
    ));

    // 3. Path traversal, unauthorized tool, unauthorized grant all rejected
    let escape = Proposal {
        edits: vec![ProposalFilePatch {
            rel_path: "../outside.at".into(),
            kind: FileEditKind::Create,
            new_content: "bad".into(),
        }],
        ..ok16.clone()
    };
    assert!(validate_proposal(
        &dir,
        &project.revision,
        &project.source_files,
        &project.source_index,
        &ctx,
        &escape,
        &policy
    )
    .is_err());

    let bad_tool = Proposal {
        edits: vec![],
        requested_tools: vec!["shell_exec".into()],
        ..ok16.clone()
    };
    assert!(matches!(
        validate_proposal(
            &dir,
            &project.revision,
            &project.source_files,
            &project.source_index,
            &ctx,
            &bad_tool,
            &policy
        ),
        Err(AgentError::UnauthorizedTool(_))
    ));

    let bad_grant = Proposal {
        edits: vec![],
        requested_grants: vec!["net".into()],
        ..ok16
    };
    assert!(matches!(
        validate_proposal(
            &dir,
            &project.revision,
            &project.source_files,
            &project.source_index,
            &ctx,
            &bad_grant,
            &policy
        ),
        Err(AgentError::UnauthorizedGrant(_))
    ));

    // 4. Secret redaction verification
    let secret = SecretString::new("super-secret-ark-key-999");
    assert_eq!(format!("{secret:?}"), "[REDACTED]");
    assert_eq!(format!("{secret}"), "[REDACTED]");
    let mut orch = AgentOrchestrator::default();
    orch.register_secret(secret.clone());
    let p_err = ReplayProvider::new(vec![ReplayStep::Error(
        "failed with key super-secret-ark-key-999".into(),
    )]);
    let _ = orch.submit_and_prepare(
        &project,
        &p_err,
        &OwnerRegistry::default(),
        "App",
        None,
        TargetScope::ProjectWide { confirmed: true },
        "probe",
        Vec::new(),
    );
    let jid = orch.jobs.keys().next().unwrap().clone();
    let persisted = AgentOrchestrator::load_persisted_job(&dir, &jid).unwrap();
    let json = serde_json::to_string(&persisted).unwrap();
    assert!(!json.contains("super-secret-ark-key-999"));
}

#[test]
fn v_agent_recover() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("recover_proj");
    copy_counter(&dir);
    let mut project = ForgeProject::open(&dir).unwrap();
    let pid = project.revision.project_id.clone();
    let app_key = SourceKey::new(&pid, "app", "App", vec![], vec![]);
    let registry = OwnerRegistry::default();
    let mut orch = AgentOrchestrator::default();

    // 1. Simulate publish fault at accept -> project stays intact after recover -> retry succeeds
    let p = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.into(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: "src/front/app.at".into(),
                kind: FileEditKind::Modify,
                new_content: ADDTWO_COUNTER_SRC.into(),
            }],
            assets: vec![],
            explanation: "add AddTwo".into(),
            requested_tools: vec![],
            requested_grants: vec![],
        }))
    }))]);
    let sub = orch
        .submit_and_prepare(
            &project,
            &p,
            &registry,
            "App",
            None,
            TargetScope::SingleInstance {
                key: app_key.clone(),
            },
            "add AddTwo",
            Vec::new(),
        )
        .unwrap();

    let fault_err = orch
        .accept_job(&mut project, &sub.job_id, Some(PublishFault::FailAtFile(0)))
        .unwrap_err();
    assert!(matches!(fault_err, AgentError::Project(_)));
    ForgeProject::recover(&dir).unwrap();
    let mut reopened = ForgeProject::open(&dir).unwrap();
    assert!(!reopened.source_files["src/front/app.at"].contains("AddTwo"));

    // Persisted job record reflects Failed state accurately
    let persisted = AgentOrchestrator::load_persisted_job(&dir, &sub.job_id).unwrap();
    assert!(matches!(persisted.state, JobState::Failed(_)));

    // Retry with fresh job succeeds
    let p2 = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.into(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: "src/front/app.at".into(),
                kind: FileEditKind::Modify,
                new_content: ADDTWO_COUNTER_SRC.into(),
            }],
            assets: vec![],
            explanation: "retry AddTwo".into(),
            requested_tools: vec![],
            requested_grants: vec![],
        }))
    }))]);
    let sub2 = orch
        .submit_and_prepare(
            &reopened,
            &p2,
            &registry,
            "App",
            None,
            TargetScope::SingleInstance { key: app_key },
            "add AddTwo",
            Vec::new(),
        )
        .unwrap();
    orch.accept_job(&mut reopened, &sub2.job_id, None).unwrap();
    let persisted2 = AgentOrchestrator::load_persisted_job(&dir, &sub2.job_id).unwrap();
    assert_eq!(persisted2.state, JobState::Applied);
}

#[test]
fn v_agent_scope() {
    let two_btn_src = r#"widget App {
    msg { ActA, ActB }
    model { var count int = 0 }
    view {
        col {
            text `Val: ${.count}`
            row {
                button "BtnA" { onclick: .ActA }
                button "BtnB" { onclick: .ActB }
            }
        }
    }
    on {
        .ActA -> { .count += 1 }
        .ActB -> { .count += 2 }
    }
}
"#;
    let tmp = TempDir::new().unwrap();
    let dir_a = tmp.path().join("scope_proj_a");
    fs::create_dir_all(dir_a.join("src/front")).unwrap();
    fs::write(dir_a.join("src/front/app.at"), two_btn_src).unwrap();

    let dir_b = tmp.path().join("scope_proj_b");
    fs::create_dir_all(dir_b.join("src/front")).unwrap();
    fs::write(dir_b.join("src/front/app.at"), two_btn_src).unwrap();

    let mut proj_a = ForgeProject::open(&dir_a).unwrap();
    let proj_b = ForgeProject::open(&dir_b).unwrap();
    let pid_a = proj_a.revision.project_id.clone();
    let key_a = SourceKey::new(
        &pid_a,
        "app",
        "App",
        vec![],
        vec![
            "view".into(),
            "col[0]".into(),
            "row[0]".into(),
            "button[BtnA]".into(),
        ],
    );
    let key_b = SourceKey::new(
        &pid_a,
        "app",
        "App",
        vec![],
        vec![
            "view".into(),
            "col[0]".into(),
            "row[0]".into(),
            "button[BtnB]".into(),
        ],
    );

    let registry = OwnerRegistry::default();
    let mut orch = AgentOrchestrator::default();

    // 1. Single instance B selected -> only B changes, A stays "BtnA"
    let p1 = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.into(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: "src/front/app.at".into(),
                kind: FileEditKind::Modify,
                new_content: two_btn_src.replace("\"BtnB\"", "\"ConfirmB\""),
            }],
            assets: vec![],
            explanation: "rename only B".into(),
            requested_tools: vec![],
            requested_grants: vec![],
        }))
    }))]);
    let sub1 = orch
        .submit_and_prepare(
            &proj_a,
            &p1,
            &registry,
            "App",
            None,
            TargetScope::SingleInstance { key: key_b.clone() },
            "rename B to ConfirmB",
            Vec::new(),
        )
        .unwrap();
    orch.accept_job(&mut proj_a, &sub1.job_id, None).unwrap();
    assert!(proj_a.source_files["src/front/app.at"].contains("\"BtnA\""));
    assert!(proj_a.source_files["src/front/app.at"].contains("\"ConfirmB\""));

    // 2. Ask "change both" with unconfirmed ExplicitCollection -> NeedsClarification listing [A, B], zero publish!
    let key_b2 = SourceKey::new(
        &pid_a,
        "app",
        "App",
        vec![],
        vec![
            "view".into(),
            "col[0]".into(),
            "row[0]".into(),
            "button[ConfirmB]".into(),
        ],
    );
    let p2 = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.into(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: "src/front/app.at".into(),
                kind: FileEditKind::Modify,
                new_content: two_btn_src
                    .replace("\"BtnA\"", "\"GoA\"")
                    .replace("\"BtnB\"", "\"GoB\""),
            }],
            assets: vec![],
            explanation: "rename both".into(),
            requested_tools: vec![],
            requested_grants: vec![],
        }))
    }))]);
    let sub2 = orch
        .submit_and_prepare(
            &proj_a,
            &p2,
            &registry,
            "App",
            None,
            TargetScope::ExplicitCollection {
                keys: vec![key_a.clone(), key_b2.clone()],
                confirmed: false,
            },
            "都改成 Go",
            Vec::new(),
        )
        .unwrap();

    let q = match sub2.state {
        JobState::NeedsClarification(q) => q,
        other => panic!("expected NeedsClarification, got {other:?}"),
    };
    assert_eq!(q.affected_keys.len(), 2);

    // Submitting clarification answer on wrong project B MUST be rejected!
    let wrong_ans = ClarificationAnswer {
        question_id: q.question_id.clone(),
        project_id: pid_a.clone(),
        base_revision: proj_a.revision.clone(),
        response_text: "yes".into(),
        confirmed_keys: vec![key_a.clone(), key_b2.clone()],
    };
    assert!(matches!(
        orch.answer_clarification(&proj_b, &p2, &registry, &sub2.job_id, &wrong_ans),
        Err(AgentError::StaleClarification)
    ));

    // Confirming on original project A succeeds and updates both
    let sub2_ok = orch
        .answer_clarification(&proj_a, &p2, &registry, &sub2.job_id, &wrong_ans)
        .unwrap();
    assert_eq!(sub2_ok.state, JobState::PreviewReady);
    orch.accept_job(&mut proj_a, &sub2.job_id, None).unwrap();
    assert!(proj_a.source_files["src/front/app.at"].contains("\"GoA\""));
    assert!(proj_a.source_files["src/front/app.at"].contains("\"GoB\""));
}

#[test]
fn v_agent_create() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("empty_baseline");
    fs::create_dir_all(&dir).unwrap();
    let mut project = ForgeProject::open(&dir).unwrap();
    assert!(project.source_files.is_empty());

    let registry = OwnerRegistry::default();
    let mut orch = AgentOrchestrator::new(ProposalPolicy::default(), 2);

    // Attempt 1 produces bad binding (unknown msg .MissingMsg) -> author root untouched!
    // Attempt 2 receives diagnostic and produces valid Node source -> real AV preview -> accept once!
    let valid_new_app = r#"widget App {
    msg { Tap }
    model { var clicks int = 0 }
    view {
        col {
            text `Clicks: ${.clicks}`
            button "Tap" { onclick: .Tap }
        }
    }
    on {
        .Tap -> { .clicks += 1 }
    }
}
"#;
    let bad_new_app = valid_new_app.replace("onclick: .Tap", "onclick: .MissingMsg");

    let provider = ReplayProvider::new(vec![
        ReplayStep::Dynamic(Box::new(move |job_id, ctx, _| {
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Create,
                    new_content: bad_new_app.clone(),
                }],
                assets: vec![],
                explanation: "initial bad draft".into(),
                requested_tools: vec![],
                requested_grants: vec![],
            }))
        })),
        ReplayStep::Dynamic(Box::new(move |job_id, ctx, _| {
            assert!(!ctx.diagnostics.is_empty());
            Ok(ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/app.at".into(),
                    kind: FileEditKind::Create,
                    new_content: valid_new_app.into(),
                }],
                assets: vec![],
                explanation: "fixed new app".into(),
                requested_tools: vec![],
                requested_grants: vec![],
            }))
        })),
    ]);

    let sub = orch
        .submit_and_prepare(
            &project,
            &provider,
            &registry,
            "NewApp",
            None,
            TargetScope::EmptyBaseline {
                project_kind: "App".into(),
            },
            "create a tap counter app",
            Vec::new(),
        )
        .unwrap();

    assert_eq!(sub.state, JobState::PreviewReady);
    // Author root has NO file yet before accept!
    assert!(!dir.join("src/front/app.at").exists());

    // Accept once -> writes src/front/app.at and runs in real AV
    orch.accept_job(&mut project, &sub.job_id, None).unwrap();
    assert!(dir.join("src/front/app.at").exists());

    let mut live = PreviewSession::start(
        PreviewRequest {
            project_id: project.revision.project_id.clone(),
            revision_seq: project.revision.seq,
            candidate_files: project.source_files.clone(),
            candidate_assets: BTreeMap::new(),
            grants: PreviewGrants::default_minimal(),
            viewport: ViewportTransform::default(),
        },
        Some(registry.clone()),
    )
    .unwrap();
    let obs = live.dispatch_event("Tap", &[]).unwrap();
    assert_eq!(obs.states["clicks"], "1");
    assert_eq!(obs.texts[0], "Clicks: 1");
    live.close();
}
