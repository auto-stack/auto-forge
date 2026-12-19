use crate::protocol::{AgentError, ContextSnapshot, Proposal, ProposalFilePatch, TargetScope};
use forge_project::{
    check_path_within_root, AssetEdit, Changeset, FileEdit, FileEditKind, ProjectRevision,
    SourceEntry, SourceEntryKind, SourceIndex, SourceKey,
};
use std::collections::BTreeMap;
use std::path::Path;

pub const MAX_PROPOSAL_FILES: usize = 16;
pub const MAX_PATCH_BYTES: usize = 256 * 1024;

pub(crate) fn target_entry<'a>(
    index: &'a SourceIndex,
    key: &SourceKey,
) -> Result<&'a SourceEntry, AgentError> {
    let mut found = index.entries.iter().filter(|entry| &entry.key == key);
    match (found.next(), found.next()) {
        (Some(entry), None) if entry.readonly_reason.is_some() => Err(AgentError::ScopeViolation(
            format!("Target `{key}` is read-only."),
        )),
        (Some(entry), None) => Ok(entry),
        _ => Err(AgentError::ScopeViolation(format!(
            "Target `{key}` is missing or ambiguous. Select a concrete object."
        ))),
    }
}

/// Match each selected span against the candidate's parsed node at that
/// position. A rename or a longer UTF-8 label changes subsequent offsets.
/// Every byte between selected nodes must still be identical, even when
/// several siblings have the same spelling.
fn check_selected_edits(
    index: &SourceIndex,
    current: &BTreeMap<String, String>,
    revision: &ProjectRevision,
    keys: &[SourceKey],
    patch: &ProposalFilePatch,
) -> Result<(), AgentError> {
    let denied = || {
        AgentError::ScopeViolation(format!(
            "Only selected source spans may change in `{}`.",
            patch.rel_path
        ))
    };
    let mut selected: Vec<_> = keys
        .iter()
        .filter_map(|key| index.get(key))
        .filter(|entry| entry.span.rel_path == patch.rel_path)
        .collect();
    if selected.is_empty() {
        return Err(denied());
    }
    // A whole component selection in a single-component module authorizes
    // coordinated changes to messages, handlers and the view. Package indices
    // expose just the declaration head, not the entire component body.
    if selected
        .iter()
        .any(|e| matches!(e.kind, SourceEntryKind::ComponentDecl { .. }))
        && index
            .entries
            .iter()
            .filter(|e| {
                e.span.rel_path == patch.rel_path
                    && matches!(e.kind, SourceEntryKind::ComponentDecl { .. })
            })
            .count()
            == 1
    {
        return Ok(());
    }
    let source = current.get(&patch.rel_path).ok_or_else(denied)?;
    let mut files = current.clone();
    files.insert(patch.rel_path.clone(), patch.new_content.clone());
    let candidate =
        SourceIndex::build(&revision.project_id, revision.seq, &files).map_err(|_| denied())?;
    selected.sort_by_key(|e| (e.span.start, std::cmp::Reverse(e.span.end)));
    let (mut before, mut after) = (0, 0);
    for entry in selected {
        let span = &entry.span;
        if span.end <= before {
            // A duplicate selection or a child covered by its selected parent.
            continue;
        }
        let gap = source.get(before..span.start).ok_or_else(denied)?;
        if !patch
            .new_content
            .get(after..)
            .is_some_and(|rest| rest.starts_with(gap))
        {
            return Err(denied());
        }
        let start = after + gap.len();
        let replacement = candidate
            .entries
            .iter()
            .find(|new| {
                new.span.rel_path == patch.rel_path
                    && new.span.start == start
                    && std::mem::discriminant(&new.kind) == std::mem::discriminant(&entry.kind)
            })
            .ok_or_else(denied)?;
        before = span.end;
        after = replacement.span.end;
    }
    if source.get(before..).ok_or_else(denied)?
        != patch.new_content.get(after..).ok_or_else(denied)?
    {
        return Err(denied());
    }
    Ok(())
}

fn validate_asset(scope: &TargetScope, path: &str, bytes: &[u8]) -> Result<(), AgentError> {
    if !matches!(
        scope,
        TargetScope::ProjectWide { confirmed: true } | TargetScope::EmptyBaseline { .. }
    ) || !(path == forge_runtime::DEFAULT_APP_DATA_REL || path.starts_with("assets/"))
        || path.ends_with(".at")
        || path
            .split(['/', '\\'])
            .any(|segment| segment.starts_with('.'))
    {
        return Err(AgentError::ScopeViolation(format!(
            "Scope does not permit asset `{path}`."
        )));
    }
    // Runtime data is deliberately excluded from source undo. A proposed
    // replacement must be readable by the app before it can reach preview.
    if path == forge_runtime::DEFAULT_APP_DATA_REL
        && !serde_json::from_slice::<forge_runtime::AppDataStore>(bytes)
            .is_ok_and(|data| data.schema == forge_runtime::APP_DATA_SCHEMA)
    {
        return Err(AgentError::ScopeViolation(format!(
            "Expected a valid {} document for `{path}`.",
            forge_runtime::APP_DATA_SCHEMA
        )));
    }
    Ok(())
}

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
    if &proposal.base_revision != current_rev
        || &ctx.base_revision != current_rev
        || proposal.context_hash != ctx.context_hash
    {
        return Err(AgentError::StaleContext {
            expected_seq: proposal.base_revision.seq,
            actual_seq: current_rev.seq,
            expected_hash: proposal.context_hash.clone(),
            actual_hash: ctx.context_hash.clone(),
        });
    }
    if proposal.job_id != ctx.request_id || proposal.scope != ctx.scope {
        return Err(AgentError::ScopeViolation(
            "Proposal identity or scope does not match its request.".into(),
        ));
    }
    if ctx
        .selection
        .as_ref()
        .is_some_and(|s| s.is_readonly || s.readonly_reason.is_some())
        && !matches!(
            ctx.scope,
            TargetScope::ProjectWide { .. } | TargetScope::EmptyBaseline { .. }
        )
    {
        return Err(AgentError::ScopeViolation("Selection is read-only.".into()));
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
        TargetScope::SingleInstance { key } => {
            target_entry(current_index, key)?;
        }
        TargetScope::ExplicitCollection { keys, .. } => {
            for key in keys {
                target_entry(current_index, key)?;
            }
        }
        TargetScope::GeneratorRule {
            rule_key,
            confirmed: true,
            ..
        } if rule_key.decl.trim().is_empty() || target_entry(current_index, rule_key).is_err() => {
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
    let mut licenses = None;
    for patch in &proposal.edits {
        check_path_within_root(root, &patch.rel_path)?;
        if patch
            .rel_path
            .split(['/', '\\'])
            .any(|part| part.starts_with('.'))
        {
            return Err(AgentError::ScopeViolation(format!(
                "proposals cannot modify internal metadata `{}`",
                patch.rel_path
            )));
        }

        let is_source = patch.rel_path.ends_with(".at") || patch.rel_path == "pac.at";
        if !is_source {
            validate_asset(&ctx.scope, &patch.rel_path, patch.new_content.as_bytes())?;
            if !patch.rel_path.ends_with(".json") {
                return Err(AgentError::ScopeViolation(format!(
                    "Text asset patch must be a JSON document: `{}`",
                    patch.rel_path
                )));
            }
            let unchanged = current_rev.assets.get(&patch.rel_path)
                == Some(&forge_project::model::sha256_hex(
                    patch.new_content.as_bytes(),
                ));
            if unchanged
                && licenses.is_none()
                && !matches!(ctx.scope, TargetScope::EmptyBaseline { .. })
            {
                licenses = Some(forge_project::store::read_asset_licenses(
                    root,
                    current_rev,
                )?);
            }
            asset_edits.push(AssetEdit {
                rel_path: patch.rel_path.clone(),
                new_bytes: patch.new_content.as_bytes().to_vec(),
                license: licenses
                    .as_ref()
                    .filter(|_| unchanged)
                    .and_then(|map| map.get(&patch.rel_path))
                    .cloned()
                    .unwrap_or_else(|| "NOASSERTION".to_owned()),
            });
            continue;
        }

        // Enforce scope boundaries per tier.
        match &ctx.scope {
            TargetScope::SingleInstance { key } => {
                check_selected_edits(
                    current_index,
                    current_files,
                    current_rev,
                    std::slice::from_ref(key),
                    patch,
                )?;
            }
            TargetScope::ExplicitCollection { keys, .. } => {
                check_selected_edits(current_index, current_files, current_rev, keys, patch)?;
            }
            TargetScope::GeneratorRule { rule_key, .. } => {
                let rule_file_match = current_index
                    .get(rule_key)
                    .is_some_and(|e| e.span.rel_path == patch.rel_path);
                let existing_source = ctx.authorized_files.contains_key(&patch.rel_path)
                    && current_files.contains_key(&patch.rel_path);
                if rule_file_match {
                    check_selected_edits(
                        current_index,
                        current_files,
                        current_rev,
                        std::slice::from_ref(rule_key),
                        patch,
                    )?;
                } else if !existing_source {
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
        validate_asset(&ctx.scope, &asset.rel_path, &asset.bytes)?;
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
