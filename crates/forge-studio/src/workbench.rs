//! Collapsible left Project Workbench drawer (`Files & Refactor` + `Assets`)
//! for `StudioOverlayUi`, strictly hidden in `Play` mode and excluding `.forge/`.

use agp::renderer::capture::sha256_hex;
use forge_app::assets::{AssetImportRequest, AssetKind, AssetWorkbench};
use forge_app::ForgeAppSession;
use forge_project::{plan_cross_file_rename, Changeset, ForgeProject, SourceEntryKind};
use forge_runtime::live::{AssetCompletionOutcome, AssetGenerationManager};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WorkbenchTab {
    #[default]
    Files,
    Assets,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbenchFileEntry {
    pub rel_path: String,
    pub symbols: Vec<String>,
    pub preview_snippet: String,
}

#[derive(Clone, Debug)]
pub struct WorkbenchRenamePreview {
    pub old_name: String,
    pub new_name: String,
    pub target_module: String,
    pub affected_files: Vec<String>,
    pub reference_count: usize,
    pub changeset: Changeset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbenchAssetEntry {
    pub rel_path: String,
    pub byte_len: usize,
    pub sha256_prefix: String,
    pub live_generation: Option<u64>,
}

/// Complete state of the collapsible left Workbench drawer.
#[derive(Clone, Debug)]
pub struct WorkbenchUiState {
    pub open: bool,
    pub tab: WorkbenchTab,
    pub files: Vec<WorkbenchFileEntry>,
    pub selected_file_idx: usize,
    pub rename_module: String,
    pub rename_old: String,
    pub rename_new: String,
    pub rename_preview: Option<WorkbenchRenamePreview>,
    pub refactor_status: String,
    pub refactor_error: Option<String>,
    pub assets: Vec<WorkbenchAssetEntry>,
    pub tracked_generations: BTreeMap<String, u64>,
    pub asset_source_path: String,
    pub asset_kind: AssetKind,
    pub asset_rel_path: String,
    pub asset_license: String,
    pub last_imported_rel: Option<String>,
    pub asset_status: String,
    pub asset_error: Option<String>,
}

impl Default for WorkbenchUiState {
    fn default() -> Self {
        Self {
            open: false,
            tab: WorkbenchTab::Files,
            files: Vec::new(),
            selected_file_idx: 0,
            rename_module: String::new(),
            rename_old: String::new(),
            rename_new: String::new(),
            rename_preview: None,
            refactor_status: String::new(),
            refactor_error: None,
            assets: Vec::new(),
            tracked_generations: BTreeMap::new(),
            asset_source_path: String::new(),
            asset_kind: AssetKind::Png,
            asset_rel_path: "assets/new_asset.png".to_string(),
            asset_license: "CC0-1.0".to_string(),
            last_imported_rel: None,
            asset_status: String::new(),
            asset_error: None,
        }
    }
}

impl WorkbenchUiState {
    /// Synchronize visible project files (strictly excluding `.forge/`) and managed `assets/`.
    pub fn sync_from_project(&mut self, project: &ForgeProject) {
        let mut files = Vec::new();
        for (rel, content) in &project.source_files {
            if rel.starts_with(".forge/") || rel.contains("/.forge/") {
                continue;
            }
            let mut syms = BTreeSet::new();
            for entry in &project.source_index.entries {
                if entry.span.rel_path == *rel
                    && !entry.key.decl.trim().is_empty()
                    && !matches!(entry.kind, SourceEntryKind::Handler { .. })
                {
                    syms.insert(entry.key.decl.clone());
                }
            }
            let preview_snippet = content.lines().take(8).collect::<Vec<_>>().join("\n");
            files.push(WorkbenchFileEntry {
                rel_path: rel.clone(),
                symbols: syms.into_iter().collect(),
                preview_snippet,
            });
        }
        files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        if !files.is_empty() && self.selected_file_idx >= files.len() {
            self.selected_file_idx = 0;
        }
        self.files = files;

        let mut assets = Vec::new();
        for (rel, bytes) in &project.asset_files {
            if rel.starts_with(".forge/") || rel.contains("/.forge/") {
                continue;
            }
            let digest = sha256_hex(bytes);
            let sha256_prefix = digest.chars().take(12).collect();
            assets.push(WorkbenchAssetEntry {
                rel_path: rel.clone(),
                byte_len: bytes.len(),
                sha256_prefix,
                live_generation: self.tracked_generations.get(rel).copied(),
            });
        }
        assets.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        self.assets = assets;
    }

    pub fn preview_rename(&mut self, project: &ForgeProject) {
        self.refactor_error = None;
        let module = self.rename_module.trim();
        let old_name = self.rename_old.trim();
        let new_name = self.rename_new.trim();
        if module.is_empty() || old_name.is_empty() || new_name.is_empty() {
            self.rename_preview = None;
            self.refactor_error =
                Some("Module, old symbol, and new symbol must all be non-empty.".into());
            return;
        }
        let token = format!(
            "wb-rename-{}-{}-r{}",
            old_name, new_name, project.revision.seq
        );
        match plan_cross_file_rename(project, module, old_name, new_name, token) {
            Ok(preview) => {
                self.refactor_status = format!(
                    "Preview `{}` -> `{}` across {} file(s) ({} refs)",
                    preview.old_name,
                    preview.new_name,
                    preview.affected_files.len(),
                    preview.references.len()
                );
                self.rename_preview = Some(WorkbenchRenamePreview {
                    old_name: preview.old_name,
                    new_name: preview.new_name,
                    target_module: preview.target_module,
                    affected_files: preview.affected_files,
                    reference_count: preview.references.len(),
                    changeset: preview.changeset,
                });
            }
            Err(e) => {
                self.rename_preview = None;
                self.refactor_error = Some(e.to_string());
            }
        }
    }

    pub fn apply_rename(&mut self, session: &mut ForgeAppSession) {
        self.refactor_error = None;
        let Some(preview) = self.rename_preview.take() else {
            self.refactor_error = Some("No cross-file rename preview staged.".into());
            return;
        };
        match session.project.apply_changeset(&preview.changeset, None) {
            Ok(rev) => {
                let _ = session.restart_live_session_public();
                self.refactor_status = format!(
                    "Applied `{}` -> `{}` across {} file(s) (r{})",
                    preview.old_name,
                    preview.new_name,
                    preview.affected_files.len(),
                    rev.seq
                );
                self.sync_from_project(&session.project);
            }
            Err(e) => {
                self.refactor_error = Some(e.to_string());
            }
        }
    }

    pub fn import_asset(
        &mut self,
        session: &mut ForgeAppSession,
        live_assets: &mut AssetGenerationManager,
    ) {
        self.asset_error = None;
        let src_path = self.asset_source_path.trim();
        if src_path.is_empty() {
            self.asset_error = Some("Enter a source file path before importing.".into());
            return;
        }
        let bytes = match fs::read(src_path) {
            Ok(b) => b,
            Err(e) => {
                self.asset_error = Some(format!("Cannot read `{src_path}`: {e}"));
                return;
            }
        };
        let rel_path = self.asset_rel_path.trim().to_string();
        let req = AssetImportRequest {
            rel_path: rel_path.clone(),
            object_key: Some(rel_path.clone()),
            kind: self.asset_kind,
            bytes,
            license: self.asset_license.trim().to_string(),
            commit_token: format!("wb-asset-r{}", session.project.revision.seq),
        };
        match AssetWorkbench::import_asset(&mut session.project, Some(live_assets), &req, None) {
            Ok(receipt) => {
                if let Some(AssetCompletionOutcome::Activated { generation, .. }) =
                    receipt.live_outcome
                {
                    self.tracked_generations
                        .insert(receipt.rel_path.clone(), generation);
                }
                self.last_imported_rel = Some(receipt.rel_path.clone());
                self.asset_status = format!(
                    "Imported `{}` ({} bytes, r{})",
                    receipt.rel_path, receipt.byte_len, receipt.revision.seq
                );
                self.sync_from_project(&session.project);
            }
            Err(e) => {
                self.asset_error = Some(e.to_string());
            }
        }
    }

    pub fn undo_last_asset(
        &mut self,
        session: &mut ForgeAppSession,
        live_assets: &mut AssetGenerationManager,
    ) {
        self.asset_error = None;
        let rel = self.last_imported_rel.clone();
        match AssetWorkbench::undo_last_asset(
            &mut session.project,
            Some(live_assets),
            rel.as_deref(),
            rel.as_deref(),
        ) {
            Ok(out) => {
                if let Some(r) = rel.as_ref() {
                    if session.project.asset_files.contains_key(r) {
                        let next_gen = self.tracked_generations.get(r).copied().unwrap_or(0) + 1;
                        self.tracked_generations.insert(r.clone(), next_gen);
                    } else {
                        self.tracked_generations.remove(r);
                    }
                }
                self.asset_status = format!("Undid asset revision -> r{}", out.revision.seq);
                self.sync_from_project(&session.project);
            }
            Err(e) => {
                self.asset_error = Some(e.to_string());
            }
        }
    }
}
