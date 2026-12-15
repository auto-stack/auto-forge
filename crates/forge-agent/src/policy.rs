use crate::protocol::{AgentError, ContextSnapshot, Proposal, TargetScope};
use forge_project::{
    check_path_within_root, AssetEdit, Changeset, FileEdit, FileEditKind, ProjectRevision,
    SourceIndex,
};
use std::collections::BTreeMap;
use std::path::Path;

pub const MAX_PROPOSAL_FILES: usize = 16;
pub const MAX_PATCH_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug)]
pub struct ProposalPolicy {
    pub max_files: usize,
    pub max_patch_bytes: usize,
    pub allowed_tools: Vec<String>,
    pub allowed_grants: Vec<String>,
}

impl Default for ProposalPolicy {
    fn default() -> Self {
        Self {
            max_files: MAX_PROPOSAL_FILES,
            max_patch_bytes: MAX_PATCH_BYTES,
            allowed_tools: vec![
                "read_authorized_source".into(),
                "propose_changeset".into(),
                "verify_compile".into(),
                "run_isolated_preview".into(),
            ],
            allowed_grants: vec!["graphics".into(), "input".into()],
        }
    }
}

/// Validates an untrusted [`Proposal`] against project revision, context hash,
/// authorization roots, file/byte budgets, requested permissions, and target scope.
pub fn validate_proposal(
    root: &Path,
    current_rev: &ProjectRevision,
    current_files: &BTreeMap<String, String>,
    current_index: &SourceIndex,
    ctx: &ContextSnapshot,
    proposal: &Proposal,
    policy: &ProposalPolicy,
) -> Result<Changeset, AgentError> {
    if proposal.base_revision.seq != current_rev.seq
        || proposal.base_revision.content_digest() != current_rev.content_digest()
        || proposal.context_hash != ctx.context_hash
    {
        return Err(AgentError::StaleContext {
            expected_seq: proposal.base_revision.seq,
            actual_seq: current_rev.seq,
            expected_hash: proposal.context_hash.clone(),
            actual_hash: ctx.context_hash.clone(),
        });
    }

    for tool in &proposal.requested_tools {
        if !policy.allowed_tools.iter().any(|a| a == tool) {
            return Err(AgentError::UnauthorizedTool(tool.clone()));
        }
    }
    for grant in &proposal.requested_grants {
        if !policy.allowed_grants.iter().any(|a| a == grant) {
            return Err(AgentError::UnauthorizedGrant(grant.clone()));
        }
    }

    // Scope confirmation check
    match &ctx.scope {
        TargetScope::ExplicitCollection {
            confirmed: false, ..
        }
        | TargetScope::GeneratorRule {
            confirmed: false, ..
        }
        | TargetScope::ProjectWide { confirmed: false } => {
            return Err(AgentError::ClarificationRequired(
                "collection, generator-rule, or project-wide scope requires explicit user confirmation".into(),
            ));
        }
        TargetScope::ExplicitCollection {
            keys,
            confirmed: true,
        } if keys.is_empty() => {
            return Err(AgentError::ScopeViolation(
                "explicit collection scope is empty; clarify targets or fall back to SingleInstance".into(),
            ));
        }
        TargetScope::GeneratorRule {
            rule_key,
            confirmed: true,
            ..
        } if rule_key.decl.trim().is_empty() || current_index.get(rule_key).is_none() => {
            return Err(AgentError::ScopeViolation(format!(
                "generator-rule target `{}` is missing or ambiguous; clarify or fall back to SingleInstance",
                rule_key.canonical()
            )));
        }
        _ => {}
    }

    let total_files = proposal.edits.len() + proposal.assets.len();
    if total_files > policy.max_files {
        return Err(AgentError::PolicyBudgetExceeded {
            kind: "max_files".into(),
            limit: policy.max_files,
            actual: total_files,
        });
    }

    let total_bytes: usize = proposal
        .edits
        .iter()
        .map(|e| e.new_content.len())
        .sum::<usize>()
        + proposal.assets.iter().map(|a| a.bytes.len()).sum::<usize>();
    if total_bytes > policy.max_patch_bytes {
        return Err(AgentError::PolicyBudgetExceeded {
            kind: "max_patch_bytes".into(),
            limit: policy.max_patch_bytes,
            actual: total_bytes,
        });
    }

    let mut file_edits = Vec::with_capacity(proposal.edits.len());
    let mut asset_edits = Vec::with_capacity(proposal.assets.len());
    for patch in &proposal.edits {
        check_path_within_root(root, &patch.rel_path)?;
        if patch.rel_path.starts_with(".forge/") || patch.rel_path.contains("/.forge/") {
            return Err(AgentError::ScopeViolation(format!(
                "proposals cannot modify internal metadata `{}`",
                patch.rel_path
            )));
        }

        let is_source = patch.rel_path.ends_with(".at") || patch.rel_path == "pac.at";
        if !is_source {
            let allow_asset_patch = match &ctx.scope {
                TargetScope::EmptyBaseline { .. }
                | TargetScope::ProjectWide { .. }
                | TargetScope::GeneratorRule { .. } => true,
                TargetScope::SingleInstance { .. } => {
                    patch.rel_path == "app_data.json" || patch.rel_path.starts_with("assets/")
                }
                TargetScope::ExplicitCollection { .. } => false,
            };
            if !allow_asset_patch {
                return Err(AgentError::ScopeViolation(format!(
                    "scope does not permit modifying non-source file `{}`",
                    patch.rel_path
                )));
            }
            asset_edits.push(AssetEdit {
                rel_path: patch.rel_path.clone(),
                new_bytes: patch.new_content.as_bytes().to_vec(),
                license: "MIT".to_string(),
            });
            continue;
        }

        // Enforce scope boundaries per tier.
        match &ctx.scope {
            TargetScope::SingleInstance { key } => {
                if let Some(target_entry) = current_index.get(key) {
                    if patch.rel_path != target_entry.span.rel_path {
                        return Err(AgentError::ScopeViolation(format!(
                            "single-instance edit to `{}` cannot modify unrelated file `{}`",
                            key.canonical(),
                            patch.rel_path
                        )));
                    }
                }
            }
            TargetScope::ExplicitCollection { keys, .. } => {
                let allowed = keys.iter().any(|k| {
                    current_index
                        .get(k)
                        .is_some_and(|e| e.span.rel_path == patch.rel_path)
                });
                if !allowed {
                    return Err(AgentError::ScopeViolation(format!(
                        "explicit-collection edit cannot modify out-of-scope file `{}`",
                        patch.rel_path
                    )));
                }
            }
            TargetScope::GeneratorRule { rule_key, .. } => {
                let rule_file_match = current_index
                    .get(rule_key)
                    .is_some_and(|e| e.span.rel_path == patch.rel_path);
                let existing_source =
                    patch.rel_path.ends_with(".at") && current_files.contains_key(&patch.rel_path);
                if !rule_file_match && !existing_source {
                    return Err(AgentError::ScopeViolation(format!(
                        "generator-rule edit to `{}` cannot touch non-source or unlisted file `{}`",
                        rule_key.canonical(),
                        patch.rel_path
                    )));
                }
            }
            TargetScope::ProjectWide { .. } | TargetScope::EmptyBaseline { .. } => {}
        }

        let expected_base_sha = match patch.kind {
            FileEditKind::Modify => current_rev.files.get(&patch.rel_path).cloned(),
            FileEditKind::Create => {
                if current_files.contains_key(&patch.rel_path) {
                    return Err(AgentError::ScopeViolation(format!(
                        "Create patch refused: `{}` already exists",
                        patch.rel_path
                    )));
                }
                None
            }
        };

        file_edits.push(FileEdit {
            rel_path: patch.rel_path.clone(),
            kind: patch.kind,
            new_bytes: patch.new_content.as_bytes().to_vec(),
            expected_base_sha,
        });
    }

    for asset in &proposal.assets {
        check_path_within_root(root, &asset.rel_path)?;
        asset_edits.push(AssetEdit {
            rel_path: asset.rel_path.clone(),
            new_bytes: asset.bytes.clone(),
            license: asset.license.clone(),
        });
    }

    Ok(Changeset {
        base_revision: current_rev.clone(),
        edits: file_edits,
        assets: asset_edits,
        description: proposal.explanation.clone(),
        commit_token: format!("agent-{}", proposal.job_id),
    })
}
