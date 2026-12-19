use crate::auth::{check_path_within_root, is_reparse_or_symlink, ProjectRoots};
use crate::journal::{
    execute_project_transaction, has_pending_journal, read_history, read_manifest,
    recover_pending_journal, write_history, HistoryRevisionEntry, JournalWriteParams,
    ProjectManifest, PublishFault, RecoveryReport, StoredManifest,
};
use crate::model::{
    sha256_hex, Changeset, EditIntent, FileEdit, FileEditKind, ProjectError, ProjectRevision,
    DEFAULT_SCHEMA_ID,
};
use crate::source_map::{plan_changeset_from_intent, SourceIndex};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

fn next_load_generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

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
    /// Process-local identity of this disk load. Never used for revision or license checks.
    pub load_generation: u64,
    pub revision: ProjectRevision,
    pub source_files: BTreeMap<String, String>,
    pub asset_files: BTreeMap<String, Vec<u8>>,
    pub source_index: SourceIndex,
}

/// Known provenance for the supplied content only. Legacy projects have no
/// declared licenses until the author supplies them or imports an asset.
pub fn read_asset_licenses(
    root: &Path,
    revision: &ProjectRevision,
) -> Result<BTreeMap<String, String>, ProjectError> {
    if has_pending_journal(root) {
        return Err(ProjectError::RecoveryRequired);
    }
    Ok(StoredManifest::read(root)?
        .map(|m| m.current_licenses(revision))
        .unwrap_or_default())
}

impl ForgeProject {
    pub fn asset_licenses(&self) -> Result<BTreeMap<String, String>, ProjectError> {
        read_asset_licenses(&self.roots.root, &self.revision)
    }

    pub fn open(root: &Path) -> Result<Self, ProjectError> {
        Self::open_with_asset_licenses(root, &BTreeMap::new())
    }

    /// Seed provenance only when the project is first managed. Reopening a
    /// project cannot silently overwrite licenses that the author recorded.
    pub fn open_with_asset_licenses(
        root: &Path,
        licenses: &BTreeMap<String, String>,
    ) -> Result<Self, ProjectError> {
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
        let first_open = existing_manifest.is_none();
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
        if first_open {
            let mut manifest = StoredManifest::new(ProjectManifest {
                project_id: project_id.clone(),
                revision: revision.clone(),
            });
            for (path, license) in licenses {
                if !asset_files.contains_key(path) || license.trim().is_empty() {
                    return Err(ProjectError::MissingAssetLicense {
                        rel_path: path.clone(),
                    });
                }
            }
            manifest.licenses.insert(revision.seq, licenses.clone());
            manifest.write(&roots.root)?;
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
                assets: asset_files
                    .iter()
                    .filter(|(path, _)| !is_runtime_data(path))
                    .map(|(path, bytes)| (path.clone(), bytes.clone()))
                    .collect(),
            });
            write_history(&roots.root, &history)?;
        }

        Ok(Self {
            roots,
            load_generation: next_load_generation(),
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
        self.load_generation = next_load_generation();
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
        let scanned = self.checked_tree()?;
        self.verify_changeset_applicable(cs)?;

        let mut history = read_history(&self.roots.root)?;
        if history.applied_tokens.contains(&cs.commit_token) {
            return Err(ProjectError::AlreadyApplied(cs.commit_token.clone()));
        }

        let mut manifest = self.stored_manifest()?;
        let mut licenses = manifest.current_licenses(&self.revision);
        // The Studio can save design JSON outside this source transaction.
        // Keep provenance bound to the bytes it was declared against.
        licenses.retain(|path, _| scanned.asset_hashes.get(path) == self.revision.assets.get(path));
        let mut next_files = scanned.file_hashes;
        let mut next_source_strings = scanned.source_files;
        let mut next_assets = scanned.asset_hashes;
        let mut next_asset_bytes = scanned.asset_files;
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
            // Runtime writes are allowed while editing unrelated code. A
            // proposal touching that same data must still match its baseline.
            if next_assets.get(&asset.rel_path) != self.revision.assets.get(&asset.rel_path) {
                return Err(ProjectError::ExternalModification {
                    rel_path: asset.rel_path.clone(),
                });
            }
            licenses.insert(asset.rel_path.clone(), asset.license.trim().to_owned());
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

        // Validate the complete result before the first journaled write.
        let next_index = SourceIndex::build(
            &target_revision.project_id,
            target_revision.seq,
            &next_source_strings,
        )?;

        history.applied_tokens.push(cs.commit_token.clone());
        for entry in &history.redo_stack {
            manifest.licenses.remove(&entry.revision.seq);
        }
        history.redo_stack.clear();
        // Only explicit design edits enter history. A runtime save between
        // source commits must not appear as part of the next source edit.
        let mut historical_assets = history
            .undo_stack
            .last()
            .map(|entry| entry.assets.clone())
            .unwrap_or_default();
        historical_assets.retain(|path, _| !is_runtime_data(path));
        for asset in &cs.assets {
            if !is_runtime_data(&asset.rel_path) {
                historical_assets.insert(asset.rel_path.clone(), asset.new_bytes.clone());
            }
        }
        history.undo_stack.push(HistoryRevisionEntry {
            revision: target_revision.clone(),
            commit_token: cs.commit_token.clone(),
            description: cs.description.clone(),
            files: next_source_strings
                .iter()
                .map(|(k, v)| (k.clone(), v.as_bytes().to_vec()))
                .collect(),
            assets: historical_assets,
        });
        manifest.project.revision = target_revision.clone();
        manifest.license_revision = target_revision.seq;
        manifest.licenses.insert(target_revision.seq, licenses);
        let tx_id = format!("tx-{}-{}", target_revision.seq, cs.commit_token);
        execute_project_transaction(
            JournalWriteParams {
                root: &self.roots.root,
                tx_id: &tx_id,
                commit_token: &cs.commit_token,
                base_revision: &self.revision,
                target_revision: &target_revision,
                description: &cs.description,
                writes: &writes,
                fault,
            },
            &[],
            &history,
            &manifest,
        )?;

        self.revision = target_revision.clone();
        self.source_files = next_source_strings;
        self.asset_files = next_asset_bytes;
        self.source_index = next_index;

        Ok(target_revision)
    }

    pub fn undo(&mut self) -> Result<UndoOutcome, ProjectError> {
        self.move_history(true, None)
    }

    pub fn redo(&mut self) -> Result<UndoOutcome, ProjectError> {
        self.move_history(false, None)
    }

    fn stored_manifest(&self) -> Result<StoredManifest, ProjectError> {
        StoredManifest::read(&self.roots.root)?.ok_or_else(|| ProjectError::ExternalModification {
            rel_path: ".forge/manifest.json".into(),
        })
    }

    fn move_history(
        &mut self,
        undo: bool,
        fault: Option<PublishFault>,
    ) -> Result<UndoOutcome, ProjectError> {
        let mut disk = self.checked_tree()?;
        let mut history = read_history(&self.roots.root)?;
        let mut manifest = self.stored_manifest()?;
        let (current, target, label) = if undo {
            if history.undo_stack.len() <= 1 {
                return Err(ProjectError::NothingToUndo);
            }
            history.redo_stack.push(history.undo_stack.pop().unwrap());
            (
                history.redo_stack.last().unwrap(),
                history.undo_stack.last().unwrap(),
                "undo",
            )
        } else {
            let target = history
                .redo_stack
                .pop()
                .ok_or(ProjectError::NothingToRedo)?;
            let previous = history
                .undo_stack
                .len()
                .checked_sub(1)
                .ok_or(ProjectError::NothingToRedo)?;
            history.undo_stack.push(target);
            (
                &history.undo_stack[previous],
                history.undo_stack.last().unwrap(),
                "redo",
            )
        };

        let mut writes = Vec::new();
        let mut deletions = Vec::new();
        // Replay the difference, not the entire old directory. Preserve any
        // newer application state, newly created files and unrelated assets.
        for (before, after, asset) in [
            (&current.files, &target.files, false),
            (&current.assets, &target.assets, true),
        ] {
            let paths: BTreeSet<_> = before.keys().chain(after.keys()).collect();
            for rel in paths {
                if is_runtime_data(rel) || before.get(rel) == after.get(rel) {
                    continue;
                }
                check_path_within_root(&self.roots.root, rel)?;
                let hashes = if asset {
                    &mut disk.asset_hashes
                } else {
                    &mut disk.file_hashes
                };
                if hashes.get(rel) != before.get(rel).map(|bytes| sha256_hex(bytes)).as_ref() {
                    return Err(ProjectError::ExternalModification {
                        rel_path: rel.clone(),
                    });
                }
                if let Some(bytes) = after.get(rel) {
                    let kind = if before.contains_key(rel) {
                        FileEditKind::Modify
                    } else {
                        FileEditKind::Create
                    };
                    writes.push((rel.clone(), kind, bytes.clone(), asset));
                    hashes.insert(rel.clone(), sha256_hex(bytes));
                    if asset {
                        disk.asset_files.insert(rel.clone(), bytes.clone());
                    } else {
                        let text = String::from_utf8(bytes.clone()).map_err(|e| {
                            ProjectError::SourceParseError {
                                rel_path: rel.clone(),
                                start: 0,
                                end: 0,
                                message: e.to_string(),
                            }
                        })?;
                        disk.source_files.insert(rel.clone(), text);
                    }
                } else {
                    deletions.push((rel.clone(), asset));
                    hashes.remove(rel);
                    if asset {
                        disk.asset_files.remove(rel);
                    } else {
                        disk.source_files.remove(rel);
                    }
                }
            }
        }

        let revision = ProjectRevision {
            project_id: self.revision.project_id.clone(),
            seq: self.revision.seq + 1,
            files: disk.file_hashes,
            assets: disk.asset_hashes,
            schema_id: self.revision.schema_id.clone(),
        };
        let index = SourceIndex::build(&revision.project_id, revision.seq, &disk.source_files)?;
        manifest.license_revision = target.revision.seq;
        if let Some(licenses) = manifest.licenses.get_mut(&target.revision.seq) {
            licenses
                .retain(|path, _| target.revision.assets.get(path) == revision.assets.get(path));
        }
        manifest.project.revision = revision.clone();
        let tx_id = format!("{label}-{}", revision.seq);
        execute_project_transaction(
            JournalWriteParams {
                root: &self.roots.root,
                tx_id: &tx_id,
                commit_token: &tx_id,
                base_revision: &self.revision,
                target_revision: &revision,
                description: &format!("{label}: {}", target.description),
                writes: &writes,
                fault,
            },
            &deletions,
            &history,
            &manifest,
        )?;

        self.revision = revision.clone();
        self.source_files = disk.source_files;
        self.asset_files = disk.asset_files;
        self.source_index = index;
        Ok(UndoOutcome {
            revision,
            description: target.description.clone(),
            runtime_reset_required: true,
        })
    }

    pub fn verify_disk_matches_revision(&self) -> Result<(), ProjectError> {
        self.checked_tree().map(|_| ())
    }

    fn checked_tree(&self) -> Result<ScannedTree, ProjectError> {
        if has_pending_journal(&self.roots.root) {
            return Err(ProjectError::RecoveryRequired);
        }
        let scanned = scan_project_tree(&self.roots.root)?;
        let disk_files = &scanned.file_hashes;
        let disk_assets = &scanned.asset_hashes;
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
        Ok(scanned)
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

fn is_runtime_data(path: &str) -> bool {
    path.eq_ignore_ascii_case("app_data.json")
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
                if dir == root && (name_str == "dist" || name_str.starts_with(".forge-publish-")) {
                    continue;
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AssetEdit;

    #[test]
    fn interrupted_undo_recovers_deleted_asset_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = "assets/new.png";
        let mut project = ForgeProject::open(root).unwrap();
        let change = Changeset {
            base_revision: project.revision.clone(),
            edits: vec![],
            assets: vec![AssetEdit {
                rel_path: path.into(),
                new_bytes: b"demo".to_vec(),
                license: "MIT".into(),
            }],
            description: "asset".into(),
            commit_token: "asset".into(),
        };
        let revision = project.apply_changeset(&change, None).unwrap();
        assert!(matches!(
            project.move_history(true, Some(PublishFault::FailAtFile(2))),
            Err(ProjectError::PublishFailed { index: 2, .. })
        ));
        assert!(!root.join(path).exists());
        let report = ForgeProject::recover(root).unwrap();
        assert!(report.restored_files.contains(&path.to_string()));
        let mut recovered = ForgeProject::open(root).unwrap();
        assert_eq!(recovered.revision, revision);
        assert_eq!(recovered.asset_files[path], b"demo");
        assert_eq!(recovered.asset_licenses().unwrap()[path], "MIT");
        recovered.undo().unwrap();
        assert!(!root.join(path).exists());
        assert!(!recovered.asset_licenses().unwrap().contains_key(path));
        recovered.redo().unwrap();
        assert_eq!(recovered.asset_files[path], b"demo");
        assert_eq!(recovered.asset_licenses().unwrap()[path], "MIT");
    }
}
