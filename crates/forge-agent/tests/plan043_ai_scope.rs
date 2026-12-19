use forge_agent::{
    validate_proposal, AgentError, AgentOrchestrator, AsyncJobPreparation, ClarificationAnswer,
    JobState, Proposal, ProposalAssetDecl, ProposalFilePatch, ProposalPolicy, ReplayProvider,
    TargetScope,
};
use forge_project::{FileEditKind, ForgeProject, SourceEntryKind};
use forge_runtime::preview::OwnerRegistry;
use std::fs;

fn open_counter(dir: &std::path::Path) -> ForgeProject {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/app.at"),
        include_str!("../../../fixtures/plan001/counter/src/front/app.at"),
    )
    .unwrap();
    ForgeProject::open(dir).unwrap()
}

#[test]
fn scoped_context_rejects_wrong_identity_unknown_targets_and_unrelated_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let mut project = open_counter(tmp.path());
    project
        .asset_files
        .insert("app_data.json".into(), b"private".to_vec());
    project
        .asset_files
        .insert("assets/private.json".into(), b"private".to_vec());
    let agent = AgentOrchestrator::default();
    let key = project
        .source_index
        .entries
        .iter()
        .find(|e| matches!(e.kind, SourceEntryKind::ModelField { .. }))
        .unwrap()
        .key
        .clone();
    let context = |scope| agent.build_context(&project, "r", "app", None, scope, vec![], vec![]);
    let project_ctx = context(TargetScope::ProjectWide { confirmed: true });
    assert!(!project_ctx.authorized_files.contains_key("app_data.json"));
    assert!(!project_ctx
        .authorized_files
        .contains_key("assets/private.json"));
    let ctx = context(TargetScope::SingleInstance { key: key.clone() });
    assert_eq!(ctx.authorized_files.len(), 1);
    let mut proposal = Proposal {
        job_id: ctx.request_id.clone(),
        base_revision: ctx.base_revision.clone(),
        context_hash: ctx.context_hash.clone(),
        scope: ctx.scope.clone(),
        edits: vec![ProposalFilePatch {
            rel_path: "src/app.at".into(),
            kind: FileEditKind::Modify,
            new_content: project.source_files["src/app.at"]
                .replace("var count int = 0", "var count int = 4"),
        }],
        assets: vec![],
        explanation: "local change".into(),
        requested_tools: vec![],
        requested_grants: vec![],
    };
    let validate = |p: &Proposal| {
        validate_proposal(
            tmp.path(),
            &project.revision,
            &project.source_files,
            &project.source_index,
            &ctx,
            p,
            &ProposalPolicy::default(),
        )
    };
    assert_ne!(
        proposal.edits[0].new_content,
        project.source_files["src/app.at"]
    );
    validate(&proposal).unwrap();
    proposal.job_id = "another".into();
    assert!(validate(&proposal).is_err());
    proposal.job_id = ctx.request_id.clone();
    proposal.scope = TargetScope::ProjectWide { confirmed: true };
    assert!(validate(&proposal).is_err());
    proposal.scope = ctx.scope.clone();
    proposal.edits[0].new_content.push_str("\n// unrelated");
    assert!(validate(&proposal).is_err());
    proposal.edits.clear();
    proposal.assets.push(ProposalAssetDecl {
        rel_path: "assets/map.json".into(),
        bytes: vec![],
        license: "MIT".into(),
    });
    assert!(validate(&proposal).is_err());
    let mut missing = key;
    missing.decl = "does_not_exist".into();
    assert!(
        forge_agent::context_paths(&project, &TargetScope::SingleInstance { key: missing })
            .is_err()
    );
}

#[test]
fn plan043_runtime_replacements_must_load_and_cannot_inherit_an_unrelated_license() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = forge_runtime::DEFAULT_APP_DATA_REL;
    let original = r#"{"schema":"forge.app_data.v1","kv":{"item":"keep"}}"#;
    let changed = r#"{"schema":"forge.app_data.v1","kv":{"item":"updated"}}"#;
    fs::write(root.join(path), original).unwrap();
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("assets/map.json"), "{}").unwrap();
    let licenses = [
        (path.into(), "MIT".into()),
        ("assets/map.json".into(), "BSD-2-Clause".into()),
    ]
    .into_iter()
    .collect();
    let mut project = ForgeProject::open_with_asset_licenses(root, &licenses).unwrap();
    let ctx = AgentOrchestrator::default().build_context(
        &project,
        "r",
        "app",
        None,
        TargetScope::ProjectWide { confirmed: true },
        vec![],
        vec![],
    );
    assert!(!ctx.authorized_files.contains_key(path));
    let patch = |rel: &str, text: &str| ProposalFilePatch {
        rel_path: rel.into(),
        kind: FileEditKind::Modify,
        new_content: text.into(),
    };
    let validate = |text: &str, binary: bool| {
        let mut proposal = Proposal {
            job_id: ctx.request_id.clone(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![patch("assets/map.json", "{}")],
            assets: vec![],
            explanation: "Update app data".into(),
            requested_tools: vec![],
            requested_grants: vec![],
        };
        if binary {
            proposal.assets.push(ProposalAssetDecl {
                rel_path: path.into(),
                bytes: text.as_bytes().to_vec(),
                license: "Apache-2.0".into(),
            });
        } else {
            proposal.edits.push(patch(path, text));
        }
        validate_proposal(
            root,
            &project.revision,
            &project.source_files,
            &project.source_index,
            &ctx,
            &proposal,
            &ProposalPolicy::default(),
        )
    };
    for invalid in [
        "{",
        "{}",
        r#"{"schema":"forge.app_data.v2"}"#,
        r#"{"schema":"forge.app_data.v1","lists":42}"#,
    ] {
        for binary in [false, true] {
            assert!(matches!(
                validate(invalid, binary),
                Err(AgentError::ScopeViolation(_))
            ));
        }
    }
    assert_eq!(fs::read_to_string(root.join(path)).unwrap(), original);
    assert_eq!(validate(original, false).unwrap().assets[1].license, "MIT");
    assert_eq!(
        validate(changed, true).unwrap().assets[1].license,
        "Apache-2.0"
    );
    let change = validate(changed, false).unwrap();
    assert_eq!(change.assets[0].license, "BSD-2-Clause");
    assert_eq!(change.assets[1].license, "NOASSERTION");
    project.apply_changeset(&change, None).unwrap();
    assert_eq!(fs::read_to_string(root.join(path)).unwrap(), changed);
    assert_eq!(project.asset_licenses().unwrap()[path], "NOASSERTION");
}

#[test]
fn distinct_jobs_and_exact_clarification_targets() {
    let tmp = tempfile::tempdir().unwrap();
    let project = open_counter(tmp.path());
    let mut agent = AgentOrchestrator::default();
    let scope = TargetScope::ExplicitCollection {
        keys: vec![project.source_index.entries[0].key.clone()],
        confirmed: false,
    };
    let request = |agent: &mut AgentOrchestrator| {
        let AsyncJobPreparation::Immediate(job) = agent
            .prepare_async_prompt(&project, "app", None, scope.clone(), "change", vec![])
            .unwrap()
        else {
            panic!("Expected confirmation")
        };
        job
    };
    let a = request(&mut agent);
    let b = request(&mut AgentOrchestrator::default());
    assert_ne!(a.job_id, b.job_id);
    let JobState::NeedsClarification(q) = a.state else {
        panic!("Expected confirmation")
    };
    let JobState::NeedsClarification(other) = b.state else {
        panic!("Expected confirmation")
    };
    assert_ne!(q.context_hash, other.context_hash);
    let replay = ReplayProvider::new(vec![]);
    let answer = ClarificationAnswer {
        question_id: q.question_id,
        project_id: project.revision.project_id.clone(),
        base_revision: project.revision.clone(),
        response_text: "yes".into(),
        confirmed_keys: vec![project.source_index.entries[1].key.clone()],
    };
    assert!(matches!(
        agent.answer_clarification(
            &project,
            &replay,
            &OwnerRegistry::default(),
            &a.job_id,
            &answer
        ),
        Err(AgentError::ScopeViolation(_))
    ));
    assert!(replay.recorded_prompts.lock().unwrap().is_empty());
}

#[test]
fn plan043_project_access_requires_a_real_empty_baseline_or_explicit_consent() {
    let tmp = tempfile::tempdir().unwrap();
    let project = open_counter(tmp.path());
    let mut agent = AgentOrchestrator::default();
    let request = |agent: &mut AgentOrchestrator, scope| {
        agent.prepare_async_prompt(&project, "app", None, scope, "edit", vec![])
    };
    assert!(matches!(
        request(
            &mut agent,
            TargetScope::EmptyBaseline {
                project_kind: "App".into()
            }
        ),
        Err(AgentError::ScopeViolation(_))
    ));
    let AsyncJobPreparation::Immediate(job) =
        request(&mut agent, TargetScope::ProjectWide { confirmed: false }).unwrap()
    else {
        panic!("must ask")
    };
    let JobState::NeedsClarification(q) = job.state else {
        panic!("must ask")
    };
    let replay = ReplayProvider::new(vec![forge_agent::ReplayStep::Dynamic(Box::new(
        |_, ctx, _| {
            assert!(matches!(
                ctx.scope,
                TargetScope::ProjectWide { confirmed: true }
            ));
            Ok(forge_agent::ProviderReply::Cancelled)
        },
    ))]);
    let mut answer = ClarificationAnswer {
        question_id: q.question_id,
        project_id: project.revision.project_id.clone(),
        base_revision: project.revision.clone(),
        response_text: String::new(),
        confirmed_keys: vec![],
    };
    for declined in ["", "Cancel", "no", "not confirmed", "取消"] {
        answer.response_text = declined.to_string();
        assert!(matches!(
            agent.answer_clarification(
                &project,
                &replay,
                &OwnerRegistry::default(),
                &job.job_id,
                &answer
            ),
            Err(AgentError::ScopeViolation(_))
        ));
        assert!(replay.recorded_prompts.lock().unwrap().is_empty());
    }
    answer.response_text = q.options[0].clone();
    let _ = agent.answer_clarification(
        &project,
        &replay,
        &OwnerRegistry::default(),
        &job.job_id,
        &answer,
    );
    assert_eq!(replay.recorded_prompts.lock().unwrap().len(), 1);
}
