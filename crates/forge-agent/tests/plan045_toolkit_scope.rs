use forge_agent::{
    validate_proposal, AgentError, AgentOrchestrator, Proposal, ProposalFilePatch, ProposalPolicy,
    TargetScope,
};
use forge_project::{Changeset, FileEditKind, ForgeProject, SourceEntryKind};
use std::fs;

const FILE: &str = "src/app.at";
const SOURCE: &str = include_str!("../../../fixtures/plan001/counter/src/front/app.at");

fn fixture() -> (tempfile::TempDir, ForgeProject) {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("src")).unwrap();
    fs::write(root.path().join(FILE), SOURCE).unwrap();
    let project = ForgeProject::open(root.path()).unwrap();
    (root, project)
}

fn propose(
    project: &ForgeProject,
    scope: TargetScope,
    rel: &str,
    text: &str,
) -> Result<Changeset, AgentError> {
    let ctx = AgentOrchestrator::default().build_context(
        project,
        "plan045",
        "App",
        None,
        scope,
        vec![],
        vec![],
    );
    let proposal = Proposal {
        job_id: ctx.request_id.clone(),
        base_revision: project.revision.clone(),
        context_hash: ctx.context_hash.clone(),
        scope: ctx.scope.clone(),
        edits: vec![ProposalFilePatch {
            rel_path: rel.to_string(),
            kind: FileEditKind::Modify,
            new_content: text.to_string(),
        }],
        assets: vec![],
        explanation: "scoped edit".to_string(),
        requested_tools: vec![],
        requested_grants: vec![],
    };
    validate_proposal(
        &project.roots.root,
        &project.revision,
        &project.source_files,
        &project.source_index,
        &ctx,
        &proposal,
        &ProposalPolicy::default(),
    )
}

#[test]
fn plan045_collection_preserves_the_unselected_middle_sibling() {
    let (_tmp, project) = fixture();
    let buttons: Vec<_> = project
        .source_index
        .entries
        .iter()
        .filter(|e| matches!(&e.kind, SourceEntryKind::ViewElement { tag, .. } if tag == "button"))
        .map(|e| e.key.clone())
        .collect();
    assert_eq!(buttons.len(), 3);
    let scope = TargetScope::ExplicitCollection {
        keys: vec![buttons[2].clone(), buttons[0].clone()],
        confirmed: true,
    };
    let edited = SOURCE
        .replace("\"-\"", "\"减少\"")
        .replace("\"+\"", "\"Add\"");
    propose(&project, scope.clone(), FILE, &edited).unwrap();
    for changed in [
        edited.replace("\"Reset\"", "\"清零\""),
        edited.replace("int = 0", "int = 8"),
        edited.replace(".count += 1", ".count += 9"),
    ] {
        assert_ne!(changed, edited);
        assert!(matches!(
            propose(&project, scope.clone(), FILE, &changed),
            Err(AgentError::ScopeViolation(_))
        ));
    }
}

#[test]
fn plan045_computed_text_is_readonly_and_model_edits_are_local() {
    let (_tmp, project) = fixture();
    let field = project
        .source_index
        .entries
        .iter()
        .find(|e| matches!(e.kind, SourceEntryKind::ModelField { .. }))
        .unwrap();
    let readonly = project
        .source_index
        .entries
        .iter()
        .find(|e| {
            e.readonly_reason.is_some()
                && e.key
                    .member_path
                    .last()
                    .is_some_and(|k| k.starts_with("text["))
        })
        .unwrap();
    let edit = SOURCE.replace("count int = 0", "count int = 42");
    assert_ne!(edit, SOURCE);
    for scope in [
        TargetScope::SingleInstance {
            key: field.key.clone(),
        },
        TargetScope::ExplicitCollection {
            keys: vec![field.key.clone()],
            confirmed: true,
        },
        TargetScope::GeneratorRule {
            rule_key: field.key.clone(),
            affected_summary: "count".into(),
            confirmed: true,
        },
    ] {
        propose(&project, scope.clone(), FILE, &edit).unwrap();
        assert!(matches!(
            propose(&project, scope, FILE, &edit.replace("\"Reset\"", "\"bad\"")),
            Err(AgentError::ScopeViolation(_))
        ));
    }
    let denied = TargetScope::SingleInstance {
        key: readonly.key.clone(),
    };
    assert!(forge_agent::context_paths(&project, &denied).is_err());
    assert!(matches!(
        propose(
            &project,
            denied,
            FILE,
            &SOURCE.replace("Counter:", "Count:")
        ),
        Err(AgentError::ScopeViolation(_))
    ));
}

#[test]
fn plan045_generated_json_has_no_invented_license() {
    let (_tmp, project) = fixture();
    let change = propose(
        &project,
        TargetScope::ProjectWide { confirmed: true },
        "assets/gameplay/default.gameplay3d.json",
        "{}",
    )
    .unwrap();
    assert_eq!(change.assets[0].license, "NOASSERTION");
}
