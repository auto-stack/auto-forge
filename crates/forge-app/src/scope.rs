use crate::session::ForgeAppError;
use forge_agent::TargetScope;
use forge_project::{build_multifile_reference_graph, ForgeProject, SourceKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScopeTier {
    SingleInstance,
    Collection,
    GeneratorRule,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopePreview {
    pub tier: ScopeTier,
    pub description: String,
    pub requires_confirmation: bool,
    pub affected_files: Vec<String>,
    pub affected_keys: Vec<SourceKey>,
    pub rule_summary: Option<String>,
    pub target_scope: TargetScope,
}

pub struct ScopeCoordinator;

impl ScopeCoordinator {
    pub fn preview_single_instance(
        project: &ForgeProject,
        key: &SourceKey,
    ) -> Result<ScopePreview, ForgeAppError> {
        let entry = project.source_index.get(key).ok_or_else(|| {
            ForgeAppError::Scope(format!(
                "single-instance key `{}` not found; check SourceIndex",
                key.canonical()
            ))
        })?;

        Ok(ScopePreview {
            tier: ScopeTier::SingleInstance,
            description: format!("Edit single target `{}`", key.canonical()),
            requires_confirmation: false,
            affected_files: vec![entry.span.rel_path.clone()],
            affected_keys: vec![key.clone()],
            rule_summary: None,
            target_scope: TargetScope::SingleInstance { key: key.clone() },
        })
    }

    pub fn preview_collection(
        project: &ForgeProject,
        keys: Vec<SourceKey>,
        confirmed: bool,
    ) -> Result<ScopePreview, ForgeAppError> {
        if keys.is_empty() {
            return Err(ForgeAppError::Scope(
                "collection scope cannot be empty; clarify selection or fall back to SingleInstance"
                    .into(),
            ));
        }
        let mut files = BTreeSet::new();
        for key in &keys {
            let entry = project.source_index.get(key).ok_or_else(|| {
                ForgeAppError::Scope(format!(
                    "collection target `{}` does not exist; clarify selection or fall back to SingleInstance",
                    key.canonical()
                ))
            })?;
            files.insert(entry.span.rel_path.clone());
        }

        let affected_files: Vec<String> = files.into_iter().collect();
        Ok(ScopePreview {
            tier: ScopeTier::Collection,
            description: format!(
                "Modify explicit collection of {} target(s) across {} file(s)",
                keys.len(),
                affected_files.len()
            ),
            requires_confirmation: !confirmed,
            affected_files,
            affected_keys: keys.clone(),
            rule_summary: None,
            target_scope: TargetScope::ExplicitCollection { keys, confirmed },
        })
    }

    pub fn preview_generator_rule(
        project: &ForgeProject,
        rule_key: SourceKey,
        affected_summary: impl Into<String>,
        confirmed: bool,
    ) -> Result<ScopePreview, ForgeAppError> {
        if rule_key.decl.trim().is_empty() {
            return Err(ForgeAppError::Scope(
                "generator-rule scope requires a concrete rule declaration; fall back to SingleInstance"
                    .into(),
            ));
        }
        let entry = project.source_index.get(&rule_key).ok_or_else(|| {
            ForgeAppError::Scope(format!(
                "generator-rule target `{}` is missing; clarify or fall back to SingleInstance",
                rule_key.canonical()
            ))
        })?;

        let mut files = BTreeSet::new();
        files.insert(entry.span.rel_path.clone());
        if let Ok(refs) = build_multifile_reference_graph(project, &rule_key.module, &rule_key.decl)
        {
            for r in refs {
                files.insert(r.rel_path);
            }
        }

        let summary = affected_summary.into();
        let affected_files: Vec<String> = files.into_iter().collect();
        Ok(ScopePreview {
            tier: ScopeTier::GeneratorRule,
            description: format!(
                "Apply generator rule `{}` ({summary}) across {} file(s)",
                rule_key.canonical(),
                affected_files.len()
            ),
            requires_confirmation: !confirmed,
            affected_files,
            affected_keys: vec![rule_key.clone()],
            rule_summary: Some(summary.clone()),
            target_scope: TargetScope::GeneratorRule {
                rule_key,
                affected_summary: summary,
                confirmed,
            },
        })
    }
}
