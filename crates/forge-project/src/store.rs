use crate::auth::{check_path_within_root, is_reparse_or_symlink, ProjectRoots};
use crate::journal::{
    execute_journaled_write, has_pending_journal, read_history, read_manifest,
    recover_pending_journal, write_history, write_manifest, HistoryRevisionEntry,
    JournalWriteParams, ProjectManifest, PublishFault, RecoveryReport,
};
use crate::model::{
    sha256_hex, Changeset, EditIntent, FileEdit, FileEditKind, ProjectError, ProjectRevision,
    DEFAULT_SCHEMA_ID,
};
use crate::source_map::{plan_changeset_from_intent, SourceIndex};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct UndoOutcome {
    pub revision: ProjectRevision,
    pub description: String,
    /// First version explicitly resets runtime business state on Stop/Run.
    pub runtime_reset_required: bool,
}

#[derive(Debug)]
pub struct ForgeProject {
    pub roots: ProjectRoots,
    pub revision: ProjectRevision,
    pub source_files: BTreeMap<String, String>,
    pub asset_files: BTreeMap<String, Vec<u8>>,
    pub source_index: SourceIndex,
}

impl ForgeProject {
    pub fn open(root: &Path) -> Result<Self, ProjectError> {
        let roots = ProjectRoots::new(root)?;
        if has_pending_journal(&roots.root) {
            return Err(ProjectError::RecoveryRequired);
        }

        let scanned = scan_project_tree(&roots.root)?;
        let source_files = scanned.source_files;
        let asset_files = scanned.asset_files;
        let file_hashes = scanned.file_hashes;
        let asset_hashes = scanned.asset_hashes;

        let existing_manifest = read_manifest(&roots.root)?;
        let (project_id, seq, schema_id) = match existing_manifest {
            Some(m) => (m.project_id, m.revision.seq, m.revision.schema_id),
            None => {
                let id = roots
                    .root
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("autoforge-project")
                    .to_string();
                (id, 1, DEFAULT_SCHEMA_ID.to_string())
            }
        };

        let revision = ProjectRevision {
            project_id: project_id.clone(),
            seq,
            files: file_hashes,
            assets: asset_hashes,
            schema_id,
        };

        let source_index = SourceIndex::build(&project_id, revision.seq, &source_files)?;

        // Ensure baseline manifest & initial history snapshot exist for managed projects.
        if read_manifest(&roots.root)?.is_none() {
            write_manifest(
                &roots.root,
                &ProjectManifest {
                    project_id: project_id.clone(),
                    revision: revision.clone(),
                },
            )?;
        }
        let mut history = read_history(&roots.root)?;
        if history.undo_stack.is_empty() {
            history.undo_stack.push(HistoryRevisionEntry {
                revision: revision.clone(),
                commit_token: "baseline".into(),
                description: "initial open".into(),
                files: source_files
                    .iter()
                    .map(|(k, v)| (k.clone(), v.as_bytes().to_vec()))
                    .collect(),
                assets: asset_files.clone(),
            });
            write_history(&roots.root, &history)?;
        }

        Ok(Self {
            roots,
            revision,
            source_files,
            asset_files,
            source_index,
        })
    }

    pub fn recover(root: &Path) -> Result<RecoveryReport, ProjectError> {
        let roots = ProjectRoots::new(root)?;
        recover_pending_journal(&roots.root)
    }

    pub fn reload_from_disk(&mut self) -> Result<(), ProjectError> {
        if has_pending_journal(&self.roots.root) {
            return Err(ProjectError::RecoveryRequired);
        }
        let scanned = scan_project_tree(&self.roots.root)?;
        let source_files = scanned.source_files;
        let asset_files = scanned.asset_files;
        let file_hashes = scanned.file_hashes;
        let asset_hashes = scanned.asset_hashes;
        let seq = read_manifest(&self.roots.root)?
            .map(|m| m.revision.seq)
            .unwrap_or(self.revision.seq);
        let revision = ProjectRevision {
            project_id: self.revision.project_id.clone(),
            seq,
            files: file_hashes,
            assets: asset_hashes,
            schema_id: self.revision.schema_id.clone(),
        };
        let index = SourceIndex::build(&self.revision.project_id, revision.seq, &source_files)?;
        self.revision = revision;
        self.source_files = source_files;
        self.asset_files = asset_files;
        self.source_index = index;
        Ok(())
    }

    pub fn plan_edit(&self, intent: &EditIntent) -> Result<Changeset, ProjectError> {
        self.verify_disk_matches_revision()?;
        plan_changeset_from_intent(
            &self.roots.root,
            &self.revision,
            &self.source_files,
            &self.source_index,
            intent,
        )
    }

    pub fn preview_files_for_changeset(
        &self,
        cs: &Changeset,
    ) -> Result<BTreeMap<String, String>, ProjectError> {
        self.verify_changeset_applicable(cs)?;
        let mut out = self.source_files.clone();
        for edit in &cs.edits {
            check_path_within_root(&self.roots.root, &edit.rel_path)?;
            if edit.rel_path.ends_with(".at") {
                let text = String::from_utf8(edit.new_bytes.clone()).map_err(|e| {
                    ProjectError::UnsupportedEdit {
                        key: edit.rel_path.clone(),
                        op: "preview".into(),
                        reason: format!("invalid UTF-8 source: {e}"),
                    }
                })?;
                out.insert(edit.rel_path.clone(), text);
            }
        }
        Ok(out)
    }

    pub fn apply_changeset(
        &mut self,
        cs: &Changeset,
        fault: Option<PublishFault>,
    ) -> Result<ProjectRevision, ProjectError> {
        self.verify_disk_matches_revision()?;
        self.verify_changeset_applicable(cs)?;

        let mut history = read_history(&self.roots.root)?;
        if history.applied_tokens.contains(&cs.commit_token) {
            return Err(ProjectError::AlreadyApplied(cs.commit_token.clone()));
        }

        let mut next_files = self.revision.files.clone();
        let mut next_source_strings = self.source_files.clone();
        let mut next_assets = self.revision.assets.clone();
        let mut next_asset_bytes = self.asset_files.clone();
        let mut writes: Vec<(String, FileEditKind, Vec<u8>, bool)> = Vec::new();

        for edit in &cs.edits {
            check_path_within_root(&self.roots.root, &edit.rel_path)?;
            if let Some(expected_sha) = &edit.expected_base_sha {
                let actual = self.revision.files.get(&edit.rel_path);
                if actual != Some(expected_sha) {
                    return Err(ProjectError::ExternalModification {
                        rel_path: edit.rel_path.clone(),
                    });
                }
            }
            next_files.insert(edit.rel_path.clone(), sha256_hex(&edit.new_bytes));
            if edit.rel_path.ends_with(".at") {
                let text = String::from_utf8(edit.new_bytes.clone()).map_err(|e| {
                    ProjectError::UnsupportedEdit {
                        key: edit.rel_path.clone(),
                        op: "apply_changeset".into(),
                        reason: format!("invalid UTF-8 source: {e}"),
                    }
                })?;
                next_source_strings.insert(edit.rel_path.clone(), text);
            }
            writes.push((
                edit.rel_path.clone(),
                edit.kind,
                edit.new_bytes.clone(),
                false,
            ));
        }

        for asset in &cs.assets {
            if asset.license.trim().is_empty() {
                return Err(ProjectError::MissingAssetLicense {
                    rel_path: asset.rel_path.clone(),
                });
            }
            check_path_within_root(&self.roots.root, &asset.rel_path)?;
            next_assets.insert(asset.rel_path.clone(), sha256_hex(&asset.new_bytes));
            next_asset_bytes.insert(asset.rel_path.clone(), asset.new_bytes.clone());
            let kind = if self.asset_files.contains_key(&asset.rel_path) {
                FileEditKind::Modify
            } else {
                FileEditKind::Create
            };
            writes.push((asset.rel_path.clone(), kind, asset.new_bytes.clone(), true));
        }

        let target_revision = ProjectRevision {
            project_id: self.revision.project_id.clone(),
            seq: self.revision.seq + 1,
            files: next_files,
            assets: next_assets,
            schema_id: self.revision.schema_id.clone(),
        };

        let tx_id = format!("tx-{}-{}", target_revision.seq, cs.commit_token);
        execute_journaled_write(JournalWriteParams {
            root: &self.roots.root,
            tx_id: &tx_id,
            commit_token: &cs.commit_token,
            base_revision: &self.revision,
            target_revision: &target_revision,
            description: &cs.description,
            writes: &writes,
            fault,
        })?;

        let next_index = SourceIndex::build(
            &target_revision.project_id,
            target_revision.seq,
            &next_source_strings,
        )?;

        history.applied_tokens.push(cs.commit_token.clone());
        history.redo_stack.clear();
        history.undo_stack.push(HistoryRevisionEntry {
            revision: target_revision.clone(),
            commit_token: cs.commit_token.clone(),
            description: cs.description.clone(),
            files: next_source_strings
                .iter()
                .map(|(k, v)| (k.clone(), v.as_bytes().to_vec()))
                .collect(),
            assets: next_asset_bytes.clone(),
        });
        write_history(&self.roots.root, &history)?;

        self.revision = target_revision.clone();
        self.source_files = next_source_strings;
        self.asset_files = next_asset_bytes;
        self.source_index = next_index;

        Ok(target_revision)
    }

    pub fn undo(&mut self) -> Result<UndoOutcome, ProjectError> {
        self.verify_disk_matches_revision()?;
        let mut history = read_history(&self.roots.root)?;
        if history.undo_stack.len() <= 1 {
            return Err(ProjectError::NothingToUndo);
        }
        let current = history.undo_stack.pop().unwrap();
        let target = history.undo_stack.last().unwrap().clone();

        self.apply_snapshot(&target, "undo")?;
        let new_rev = self.revision.clone();
        history.redo_stack.push(current);
        write_history(&self.roots.root, &history)?;

        Ok(UndoOutcome {
            revision: new_rev,
            description: target.description,
            runtime_reset_required: true,
        })
    }

    pub fn redo(&mut self) -> Result<UndoOutcome, ProjectError> {
        self.verify_disk_matches_revision()?;
        let mut history = read_history(&self.roots.root)?;
        let Some(target) = history.redo_stack.pop() else {
            return Err(ProjectError::NothingToRedo);
        };

        self.apply_snapshot(&target, "redo")?;
        let new_rev = self.revision.clone();
        history.undo_stack.push(target.clone());
        write_history(&self.roots.root, &history)?;

        Ok(UndoOutcome {
            revision: new_rev,
            description: target.description,
            runtime_reset_required: true,
        })
    }

    fn apply_snapshot(
        &mut self,
        snapshot: &HistoryRevisionEntry,
        label: &str,
    ) -> Result<(), ProjectError> {
        let mut writes = Vec::new();
        let mut next_files = BTreeMap::new();
        let mut next_source_strings = BTreeMap::new();
        let mut next_assets = BTreeMap::new();
        let mut next_asset_bytes = BTreeMap::new();

        for (rel, bytes) in &snapshot.files {
            check_path_within_root(&self.roots.root, rel)?;
            let kind = if self.source_files.contains_key(rel) {
                FileEditKind::Modify
            } else {
                FileEditKind::Create
            };
            writes.push((rel.clone(), kind, bytes.clone(), false));
            next_files.insert(rel.clone(), sha256_hex(bytes));
            if rel.ends_with(".at") {
                next_source_strings.insert(rel.clone(), String::from_utf8_lossy(bytes).to_string());
            }
        }
        for (rel, bytes) in &snapshot.assets {
            check_path_within_root(&self.roots.root, rel)?;
            let kind = if self.asset_files.contains_key(rel) {
                FileEditKind::Modify
            } else {
                FileEditKind::Create
            };
            writes.push((rel.clone(), kind, bytes.clone(), true));
            next_assets.insert(rel.clone(), sha256_hex(bytes));
            next_asset_bytes.insert(rel.clone(), bytes.clone());
        }

        // Remove any files created after snapshot that do not exist in snapshot.
        for existing in self.revision.files.keys() {
            if !snapshot.files.contains_key(existing) {
                let abs = check_path_within_root(&self.roots.root, existing)?;
                if abs.exists() {
                    fs::remove_file(abs)?;
                }
            }
        }
        for existing in self.revision.assets.keys() {
            if !snapshot.assets.contains_key(existing) {
                let abs = check_path_within_root(&self.roots.root, existing)?;
                if abs.exists() {
                    fs::remove_file(abs)?;
                }
            }
        }

        let target_revision = ProjectRevision {
            project_id: self.revision.project_id.clone(),
            seq: self.revision.seq + 1,
            files: next_files,
            assets: next_assets,
            schema_id: self.revision.schema_id.clone(),
        };

        let tx_id = format!("{label}-{}", target_revision.seq);
        execute_journaled_write(JournalWriteParams {
            root: &self.roots.root,
            tx_id: &tx_id,
            commit_token: &tx_id,
            base_revision: &self.revision,
            target_revision: &target_revision,
            description: &format!("{label}: {}", snapshot.description),
            writes: &writes,
            fault: None,
        })?;

        let next_index = SourceIndex::build(
            &target_revision.project_id,
            target_revision.seq,
            &next_source_strings,
        )?;

        self.revision = target_revision;
        self.source_files = next_source_strings;
        self.asset_files = next_asset_bytes;
        self.source_index = next_index;
        Ok(())
    }

    pub fn verify_disk_matches_revision(&self) -> Result<(), ProjectError> {
        let scanned = scan_project_tree(&self.roots.root)?;
        let disk_files = scanned.file_hashes;
        let disk_assets = scanned.asset_hashes;
        for (rel, expected_sha) in &self.revision.files {
            if disk_files.get(rel) != Some(expected_sha) {
                return Err(ProjectError::ExternalModification {
                    rel_path: rel.clone(),
                });
            }
        }
        for rel in disk_files.keys() {
            if !self.revision.files.contains_key(rel) {
                return Err(ProjectError::ExternalModification {
                    rel_path: rel.clone(),
                });
            }
        }
        for (rel, expected_sha) in &self.revision.assets {
            if rel == "app_data.json" || rel.starts_with("assets/") && rel.ends_with(".json") {
                continue;
            }
            if disk_assets.get(rel) != Some(expected_sha) {
                return Err(ProjectError::ExternalModification {
                    rel_path: rel.clone(),
                });
            }
        }
        Ok(())
    }

    fn verify_changeset_applicable(&self, cs: &Changeset) -> Result<(), ProjectError> {
        if cs.base_revision.seq != self.revision.seq
            || cs.base_revision.content_digest() != self.revision.content_digest()
        {
            return Err(ProjectError::StaleRevision {
                expected: cs.base_revision.seq,
                actual: self.revision.seq,
                expected_digest: cs.base_revision.content_digest(),
                actual_digest: self.revision.content_digest(),
            });
        }
        Ok(())
    }

    pub fn apply_file_edit_direct(
        &mut self,
        edit: FileEdit,
        token: &str,
    ) -> Result<ProjectRevision, ProjectError> {
        let cs = Changeset {
            base_revision: self.revision.clone(),
            edits: vec![edit],
            assets: vec![],
            description: "direct edit".into(),
            commit_token: token.into(),
        };
        self.apply_changeset(&cs, None)
    }
}

struct ScannedTree {
    source_files: BTreeMap<String, String>,
    asset_files: BTreeMap<String, Vec<u8>>,
    file_hashes: BTreeMap<String, String>,
    asset_hashes: BTreeMap<String, String>,
}

fn scan_project_tree(root: &Path) -> Result<ScannedTree, ProjectError> {
    let mut source_files = BTreeMap::new();
    let mut asset_files = BTreeMap::new();
    let mut file_hashes = BTreeMap::new();
    let mut asset_hashes = BTreeMap::new();

    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if is_reparse_or_symlink(&path)? {
                return Err(ProjectError::SymlinkEscape(path.display().to_string()));
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str == ".forge" || name_str == "target" || name_str == ".git" {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .map_err(|_| ProjectError::PathUnauthorized {
                    path: path.display().to_string(),
                    reason: "failed to strip authorized root".into(),
                })?
                .to_string_lossy()
                .replace('\\', "/");
            check_path_within_root(root, &rel)?;
            let bytes = fs::read(&path)?;
            let sha = sha256_hex(&bytes);
            if rel.ends_with(".at") || rel == "pac.at" {
                let text =
                    String::from_utf8(bytes).map_err(|e| ProjectError::SourceParseError {
                        rel_path: rel.clone(),
                        start: 0,
                        end: 0,
                        message: format!("invalid UTF-8: {e}"),
                    })?;
                source_files.insert(rel.clone(), text);
                file_hashes.insert(rel, sha);
            } else {
                asset_files.insert(rel.clone(), bytes);
                asset_hashes.insert(rel, sha);
            }
        }
    }

    Ok(ScannedTree {
        source_files,
        asset_files,
        file_hashes,
        asset_hashes,
    })
}
