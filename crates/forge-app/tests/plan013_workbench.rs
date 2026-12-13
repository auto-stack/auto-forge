use forge_agent::{
    validate_proposal, AgentError, AgentOrchestrator, ClarificationAnswer, JobState, Proposal,
    ProposalFilePatch, ProposalPolicy, ReplayProvider, ReplayStep, TargetScope,
};
use forge_app::{
    AssetImportRequest, AssetKind, AssetWorkbench, ForgeAppError, ScopeCoordinator, ScopeTier,
};
use forge_project::{
    build_multifile_reference_graph, plan_cross_file_rename, FileEditKind, ForgeProject,
    MultiFileReferenceKind, ProjectError, PublishFault, SourceKey,
};
use forge_runtime::live::{AssetCompletionOutcome, AssetGenerationManager};
use forge_runtime::preview::OwnerRegistry;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn copy_dir_all(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let file_type = entry.file_type().unwrap();
        let dst_path = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_all(&entry.path(), &dst_path);
        } else {
            fs::copy(entry.path(), dst_path).unwrap();
        }
    }
}

fn copy_multi_widget_fixture(dst: &Path) {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("plan001")
        .join("counter");
    copy_dir_all(&fixture, dst);
    fs::write(
        dst.join("src").join("front").join("badge.at"),
        r#"widget Badge {
    msg { Bump }
    model {
        var hits int = 0
    }
    view {
        col {
            text `Badge: ${.hits}`
            button "Bump" { onclick: .Bump }
        }
    }
    on {
        .Bump -> { .hits += 1 }
    }
}
"#,
    )
    .unwrap();
}

fn copy_topdown_fixture(dst: &Path) {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("plan003")
        .join("topdown-2d");
    copy_dir_all(&fixture, dst);
}

#[test]
fn v_multi_file_rename() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("topdown");
    copy_topdown_fixture(&dir);

    let mut project = ForgeProject::open(&dir).unwrap();

    // Verify multi-file graph finds declaration (`src/target.at`), import (`use target: Lantern`),
    // and scene instantiations (`Lantern lantern_a`, `Lantern lantern_b`) in `src/main.at`,
    // while ignoring comment mentions.
    let refs = build_multifile_reference_graph(&project, "target", "Lantern").unwrap();
    assert!(
        refs.iter().any(|r| r.rel_path == "src/target.at" && r.kind == MultiFileReferenceKind::Declaration),
        "expected Declaration reference in src/target.at, got {refs:?}"
    );
    assert!(
        refs.iter()
            .any(|r| r.rel_path == "src/main.at" && r.kind == MultiFileReferenceKind::UseImport),
        "expected UseImport reference in src/main.at, got {refs:?}"
    );
    let inst_count = refs
        .iter()
        .filter(|r| {
            r.rel_path == "src/main.at" && r.kind == MultiFileReferenceKind::SceneInstanceType
        })
        .count();
    assert_eq!(
        inst_count, 2,
        "expected 2 scene instantiations in src/main.at: {refs:?}"
    );

    // Preview + apply atomic cross-file rename `Lantern` -> `Beacon`.
    let preview = plan_cross_file_rename(
        &project,
        "target",
        "Lantern",
        "Beacon",
        "rename-lantern-beacon",
    )
    .unwrap();
    assert_eq!(preview.affected_files, vec!["src/main.at", "src/target.at"]);
    let rev = project.apply_changeset(&preview.changeset, None).unwrap();
    assert_eq!(rev.seq, 2);

    assert!(project.source_files["src/target.at"].contains("node Beacon"));
    assert!(!project.source_files["src/target.at"].contains("node Lantern"));
    assert!(project.source_files["src/main.at"].contains("use target: Beacon"));
    assert!(project.source_files["src/main.at"].contains("Beacon lantern_a"));
    assert!(project.source_files["src/main.at"].contains("Beacon lantern_b"));
    assert!(
        project
            .source_index
            .get(&SourceKey::new(
                &rev.project_id,
                "target",
                "Beacon",
                vec![],
                vec![]
            ))
            .is_some(),
        "renamed component Beacon must appear in compiled SourceIndex"
    );

    // Collision check: renaming to an existing symbol (`Scout` in `main` or `Beacon` in `target`) must fail cleanly.
    let self_collision = plan_cross_file_rename(&project, "target", "Beacon", "Beacon", "noop");
    assert!(self_collision.is_err());

    // Undo restores all touched files cleanly (sequence increases monotonically).
    let undo_out = project.undo().unwrap();
    assert_eq!(undo_out.revision.seq, 3);
    assert!(project.source_files["src/target.at"].contains("node Lantern"));
    assert!(project.source_files["src/main.at"].contains("use target: Lantern"));
    assert!(project.source_files["src/main.at"].contains("Lantern lantern_a"));
}

#[test]
fn v_scope_three_tiers() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("scope");
    copy_multi_widget_fixture(&dir);
    let mut project = ForgeProject::open(&dir).unwrap();
    let pid = project.revision.project_id.clone();

    let badge_key = SourceKey::new(&pid, "badge", "Badge", vec![], vec![]);
    let app_key = SourceKey::new(&pid, "app", "App", vec![], vec![]);

    // Tier 1: SingleInstance requires no extra confirmation and blocks unrelated file edits.
    let s1 = ScopeCoordinator::preview_single_instance(&project, &badge_key).unwrap();
    assert_eq!(s1.tier, ScopeTier::SingleInstance);
    assert!(!s1.requires_confirmation);
    assert_eq!(s1.affected_files, vec!["src/front/badge.at"]);

    let mut orch = AgentOrchestrator::default();
    let ctx_single = orch.build_context(
        &project,
        "req-single",
        "badge",
        None,
        s1.target_scope.clone(),
        Vec::new(),
        Vec::new(),
    );
    let bad_single = Proposal {
        job_id: "job-single".into(),
        base_revision: project.revision.clone(),
        context_hash: ctx_single.context_hash.clone(),
        scope: s1.target_scope.clone(),
        edits: vec![ProposalFilePatch {
            rel_path: "src/front/app.at".into(),
            kind: FileEditKind::Modify,
            new_content: project.source_files["src/front/app.at"].clone(),
        }],
        assets: vec![],
        explanation: "cross-file leak under single scope".into(),
        requested_tools: vec![],
        requested_grants: vec![],
    };
    let err = validate_proposal(
        &dir,
        &project.revision,
        &project.source_files,
        &project.source_index,
        &ctx_single,
        &bad_single,
        &ProposalPolicy::default(),
    )
    .unwrap_err();
    assert!(matches!(err, AgentError::ScopeViolation(_)));

    // Tier 2: ExplicitCollection - empty collection fails cleanly with SingleInstance guidance;
    // unconfirmed pauses for clarification; confirmed allows multi-file edits within listed files.
    let empty_err = ScopeCoordinator::preview_collection(&project, vec![], true).unwrap_err();
    assert!(empty_err.to_string().contains("SingleInstance"));

    let s2_unconfirmed = ScopeCoordinator::preview_collection(
        &project,
        vec![badge_key.clone(), app_key.clone()],
        false,
    )
    .unwrap();
    assert_eq!(s2_unconfirmed.tier, ScopeTier::Collection);
    assert!(s2_unconfirmed.requires_confirmation);
    assert_eq!(
        s2_unconfirmed.affected_files,
        vec!["src/front/app.at", "src/front/badge.at"]
    );

    let registry = OwnerRegistry::default();
    let provider_col =
        ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(|job_id, ctx, _| {
            Ok(forge_agent::ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/badge.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: ctx.authorized_files["src/front/badge.at"]
                        .replace("Badge:", "Signal:"),
                }],
                assets: vec![],
                explanation: "collection confirmed edit".into(),
                requested_tools: vec![],
                requested_grants: vec![],
            }))
        }))]);
    let sub_col = orch
        .submit_and_prepare(
            &project,
            &provider_col,
            &registry,
            "App",
            None,
            s2_unconfirmed.target_scope.clone(),
            "update Badge and App",
            Vec::new(),
        )
        .unwrap();
    let JobState::NeedsClarification(q_col) = sub_col.state else {
        panic!("expected NeedsClarification for unconfirmed collection");
    };
    let resumed_col = orch
        .answer_clarification(
            &project,
            &provider_col,
            &registry,
            &sub_col.job_id,
            &ClarificationAnswer {
                question_id: q_col.question_id,
                project_id: pid.clone(),
                base_revision: project.revision.clone(),
                response_text: "Confirmed both".into(),
                confirmed_keys: vec![badge_key.clone(), app_key.clone()],
            },
        )
        .unwrap();
    assert_eq!(resumed_col.state, JobState::PreviewReady);

    // Tier 3: GeneratorRule - requires confirmation, survives Clarification -> answer_clarification -> PreviewReady -> accept.
    let s3_unconfirmed = ScopeCoordinator::preview_generator_rule(
        &project,
        badge_key.clone(),
        "expand Badge rule parameters",
        false,
    )
    .unwrap();
    assert_eq!(s3_unconfirmed.tier, ScopeTier::GeneratorRule);
    assert!(s3_unconfirmed.requires_confirmation);
    assert_eq!(s3_unconfirmed.affected_files, vec!["src/front/badge.at"]);

    let updated_badge =
        project.source_files["src/front/badge.at"].replace("hits int = 0", "hits int = 1");
    let updated_badge_clone = updated_badge.clone();
    let provider_rule = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(
        move |job_id, ctx, _| {
            assert!(matches!(
                ctx.scope,
                TargetScope::GeneratorRule {
                    confirmed: true,
                    ..
                }
            ));
            Ok(forge_agent::ProviderReply::Proposed(Proposal {
                job_id: job_id.into(),
                base_revision: ctx.base_revision.clone(),
                context_hash: ctx.context_hash.clone(),
                scope: ctx.scope.clone(),
                edits: vec![ProposalFilePatch {
                    rel_path: "src/front/badge.at".into(),
                    kind: FileEditKind::Modify,
                    new_content: updated_badge_clone.clone(),
                }],
                assets: vec![],
                explanation: "apply confirmed generator rule".into(),
                requested_tools: vec![],
                requested_grants: vec![],
            }))
        },
    ))]);
    let sub_rule = orch
        .submit_and_prepare(
            &project,
            &provider_rule,
            &registry,
            "Badge",
            None,
            s3_unconfirmed.target_scope.clone(),
            "set Badge initial hits = 1 across rule targets",
            Vec::new(),
        )
        .unwrap();
    let JobState::NeedsClarification(q_rule) = sub_rule.state else {
        panic!("expected NeedsClarification for unconfirmed GeneratorRule");
    };
    let resumed_rule = orch
        .answer_clarification(
            &project,
            &provider_rule,
            &registry,
            &sub_rule.job_id,
            &ClarificationAnswer {
                question_id: q_rule.question_id,
                project_id: pid.clone(),
                base_revision: project.revision.clone(),
                response_text: "Confirm rule".into(),
                confirmed_keys: vec![badge_key.clone()],
            },
        )
        .unwrap();
    assert_eq!(resumed_rule.state, JobState::PreviewReady);
    orch.accept_job(&mut project, &sub_rule.job_id, None)
        .unwrap();
    assert!(project.source_files["src/front/badge.at"].contains("hits int = 1"));
}

#[test]
fn v_asset_workbench_import() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("assets_proj");
    copy_topdown_fixture(&dir);
    let mut project = ForgeProject::open(&dir).unwrap();
    let pid = project.revision.project_id.clone();

    let mut live_assets = AssetGenerationManager::new(&pid);

    // 1. Valid PNG import + live generation swap (`Activated`)
    let mut png_v1 = b"\x89PNG\r\n\x1a\n".to_vec();
    png_v1.extend_from_slice(&[0u8; 32]);
    let receipt_png1 = AssetWorkbench::import_asset(
        &mut project,
        Some(&mut live_assets),
        &AssetImportRequest {
            rel_path: "assets/beacon_albedo.png".into(),
            object_key: Some("beacon".into()),
            kind: AssetKind::Png,
            bytes: png_v1.clone(),
            license: "CC0-1.0".into(),
            commit_token: "import-png-1".into(),
        },
        None,
    )
    .unwrap();
    assert!(matches!(
        receipt_png1.live_outcome,
        Some(AssetCompletionOutcome::Activated { generation: 1, .. })
    ));
    assert!(dir.join("assets/beacon_albedo.png").exists());

    // Replace PNG with v2, then undo -> restores v1 both on disk and in AssetGenerationManager
    let mut png_v2 = b"\x89PNG\r\n\x1a\n".to_vec();
    png_v2.extend_from_slice(&[7u8; 32]);
    let receipt_png2 = AssetWorkbench::import_asset(
        &mut project,
        Some(&mut live_assets),
        &AssetImportRequest {
            rel_path: "assets/beacon_albedo.png".into(),
            object_key: Some("beacon".into()),
            kind: AssetKind::Png,
            bytes: png_v2.clone(),
            license: "CC0-1.0".into(),
            commit_token: "import-png-2".into(),
        },
        None,
    )
    .unwrap();
    assert!(matches!(
        receipt_png2.live_outcome,
        Some(AssetCompletionOutcome::Activated { generation: 2, .. })
    ));
    assert_eq!(
        fs::read(dir.join("assets/beacon_albedo.png")).unwrap(),
        png_v2
    );

    AssetWorkbench::undo_last_asset(
        &mut project,
        Some(&mut live_assets),
        Some("beacon"),
        Some("assets/beacon_albedo.png"),
    )
    .unwrap();
    assert_eq!(
        fs::read(dir.join("assets/beacon_albedo.png")).unwrap(),
        png_v1
    );
    assert_eq!(
        live_assets.active_generation("beacon").unwrap().bytes,
        png_v1
    );

    // 2. Valid MeshJson, Ogg, Wav imports
    let mesh_bytes = br#"{"meshes":[{"name":"beacon"}],"vertices":[0.0,0.0,0.0]}"#.to_vec();
    AssetWorkbench::import_asset(
        &mut project,
        None,
        &AssetImportRequest {
            rel_path: "assets/beacon.mesh.json".into(),
            object_key: None,
            kind: AssetKind::MeshJson,
            bytes: mesh_bytes,
            license: "Apache-2.0".into(),
            commit_token: "import-mesh".into(),
        },
        None,
    )
    .unwrap();

    let mut ogg_bytes = b"OggS".to_vec();
    ogg_bytes.extend_from_slice(&[1u8; 20]);
    AssetWorkbench::import_asset(
        &mut project,
        None,
        &AssetImportRequest {
            rel_path: "assets/chime.ogg".into(),
            object_key: None,
            kind: AssetKind::Ogg,
            bytes: ogg_bytes,
            license: "CC0-1.0".into(),
            commit_token: "import-ogg".into(),
        },
        None,
    )
    .unwrap();

    let mut wav_bytes = Vec::with_capacity(48);
    wav_bytes.extend_from_slice(b"RIFF");
    wav_bytes.extend_from_slice(&40u32.to_le_bytes());
    wav_bytes.extend_from_slice(b"WAVE");
    wav_bytes.extend_from_slice(&[0u8; 36]);
    AssetWorkbench::import_asset(
        &mut project,
        None,
        &AssetImportRequest {
            rel_path: "assets/pulse.wav".into(),
            object_key: None,
            kind: AssetKind::Wav,
            bytes: wav_bytes,
            license: "CC0-1.0".into(),
            commit_token: "import-wav".into(),
        },
        None,
    )
    .unwrap();

    // 3. Rejections: bad magic, empty license, traversal, non-assets path
    let bad_png = AssetWorkbench::import_asset(
        &mut project,
        None,
        &AssetImportRequest {
            rel_path: "assets/bad.png".into(),
            object_key: None,
            kind: AssetKind::Png,
            bytes: b"NOT_A_PNG_BYTES_00000000".to_vec(),
            license: "CC0-1.0".into(),
            commit_token: "bad-png".into(),
        },
        None,
    )
    .unwrap_err();
    assert!(matches!(bad_png, ForgeAppError::AssetWorkbench(_)));

    let empty_lic = AssetWorkbench::import_asset(
        &mut project,
        None,
        &AssetImportRequest {
            rel_path: "assets/unlicensed.png".into(),
            object_key: None,
            kind: AssetKind::Png,
            bytes: png_v1.clone(),
            license: "   ".into(),
            commit_token: "no-lic".into(),
        },
        None,
    )
    .unwrap_err();
    assert!(matches!(empty_lic, ForgeAppError::AssetWorkbench(_)));

    let traversal = AssetWorkbench::import_asset(
        &mut project,
        None,
        &AssetImportRequest {
            rel_path: "assets/../../escape.png".into(),
            object_key: None,
            kind: AssetKind::Png,
            bytes: png_v1.clone(),
            license: "CC0-1.0".into(),
            commit_token: "trav".into(),
        },
        None,
    )
    .unwrap_err();
    assert!(matches!(
        traversal,
        ForgeAppError::Project(ProjectError::PathUnauthorized { .. })
    ));

    let wrong_root = AssetWorkbench::import_asset(
        &mut project,
        None,
        &AssetImportRequest {
            rel_path: "src/sneaky.png".into(),
            object_key: None,
            kind: AssetKind::Png,
            bytes: png_v1,
            license: "CC0-1.0".into(),
            commit_token: "wrong-root".into(),
        },
        None,
    )
    .unwrap_err();
    assert!(matches!(wrong_root, ForgeAppError::AssetWorkbench(_)));
}

#[test]
fn v_workbench_fault_undo() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("fault_workbench");
    copy_topdown_fixture(&dir);
    let mut project = ForgeProject::open(&dir).unwrap();

    // 1. Fault on 2-file cross-file rename (`FailAtFile(1)` fails AFTER file 0 was touched):
    // recovery must restore BOTH files cleanly so neither has `Beacon`.
    let preview =
        plan_cross_file_rename(&project, "target", "Lantern", "Beacon", "rename-fault-1").unwrap();
    let err = project
        .apply_changeset(&preview.changeset, Some(PublishFault::FailAtFile(1)))
        .unwrap_err();
    assert!(matches!(err, ProjectError::PublishFailed { .. }));

    let report = ForgeProject::recover(&dir).unwrap();
    assert!(report.had_pending_journal && !report.finalized_committed);
    let mut project = ForgeProject::open(&dir).unwrap();
    assert!(project.source_files["src/main.at"].contains("Lantern"));
    assert!(project.source_files["src/target.at"].contains("node Lantern"));
    assert!(!project.source_files["src/main.at"].contains("Beacon"));
    assert!(!project.source_files["src/target.at"].contains("Beacon"));

    // Retry rename succeeds after recovery.
    let retry_preview =
        plan_cross_file_rename(&project, "target", "Lantern", "Beacon", "rename-retry-ok").unwrap();
    project
        .apply_changeset(&retry_preview.changeset, None)
        .unwrap();
    assert!(project.source_files["src/target.at"].contains("node Beacon"));

    // 2. Fault on asset import (`FailAtFile(0)`) -> recover -> reopen shows no orphan asset, retry works.
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&[9u8; 32]);
    let asset_err = AssetWorkbench::import_asset(
        &mut project,
        None,
        &AssetImportRequest {
            rel_path: "assets/fault_probe.png".into(),
            object_key: None,
            kind: AssetKind::Png,
            bytes: png.clone(),
            license: "CC0-1.0".into(),
            commit_token: "asset-fault".into(),
        },
        Some(PublishFault::FailAtFile(0)),
    )
    .unwrap_err();
    assert!(matches!(
        asset_err,
        ForgeAppError::Project(ProjectError::PublishFailed { .. })
    ));
    let asset_report = ForgeProject::recover(&dir).unwrap();
    assert!(asset_report.had_pending_journal && !asset_report.finalized_committed);
    let mut project = ForgeProject::open(&dir).unwrap();
    assert!(!dir.join("assets/fault_probe.png").exists());

    AssetWorkbench::import_asset(
        &mut project,
        None,
        &AssetImportRequest {
            rel_path: "assets/fault_probe.png".into(),
            object_key: None,
            kind: AssetKind::Png,
            bytes: png,
            license: "CC0-1.0".into(),
            commit_token: "asset-retry-ok".into(),
        },
        None,
    )
    .unwrap();
    assert!(dir.join("assets/fault_probe.png").exists());
}
