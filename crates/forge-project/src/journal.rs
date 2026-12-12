use crate::auth::check_path_within_root;
use crate::model::{sha256_hex, FileEditKind, ProjectError, ProjectRevision};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const FORGE_DIR: &str = ".forge";
pub const MANIFEST_FILE: &str = "manifest.json";
pub const JOURNAL_FILE: &str = "journal.json";
pub const HISTORY_FILE: &str = "history.json";
pub const STAGING_DIR: &str = "staging";
pub const BACKUP_DIR: &str = "backup";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransactionState {
    Preparing,
    Committing,
    Committed,
}

/// Fault injection hook strictly for deterministic transaction recovery testing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublishFault {
    FailAtFile(usize),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JournalEntryRecord {
    pub rel_path: String,
    pub existed_before: bool,
    pub backup_rel: Option<String>,
    pub staged_rel: String,
    pub expected_sha: String,
    pub is_asset: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JournalRecord {
    pub tx_id: String,
    pub commit_token: String,
    pub state: TransactionState,
    pub base_revision: ProjectRevision,
    pub target_revision: ProjectRevision,
    pub description: String,
    pub entries: Vec<JournalEntryRecord>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryReport {
    pub had_pending_journal: bool,
    pub prior_state: Option<TransactionState>,
    pub restored_files: Vec<String>,
    pub removed_new_files: Vec<String>,
    pub finalized_committed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryRevisionEntry {
    pub revision: ProjectRevision,
    pub commit_token: String,
    pub description: String,
    pub files: BTreeMap<String, Vec<u8>>,
    pub assets: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProjectHistory {
    pub applied_tokens: Vec<String>,
    pub undo_stack: Vec<HistoryRevisionEntry>,
    pub redo_stack: Vec<HistoryRevisionEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectManifest {
    pub project_id: String,
    pub revision: ProjectRevision,
}

pub fn forge_dir(root: &Path) -> PathBuf {
    root.join(FORGE_DIR)
}

pub fn journal_path(root: &Path) -> PathBuf {
    forge_dir(root).join(JOURNAL_FILE)
}

pub fn manifest_path(root: &Path) -> PathBuf {
    forge_dir(root).join(MANIFEST_FILE)
}

pub fn history_path(root: &Path) -> PathBuf {
    forge_dir(root).join(HISTORY_FILE)
}

pub fn has_pending_journal(root: &Path) -> bool {
    journal_path(root).exists()
}

pub fn read_manifest(root: &Path) -> Result<Option<ProjectManifest>, ProjectError> {
    let p = manifest_path(root);
    if !p.exists() {
        return Ok(None);
    }
    let bytes = fs::read(&p)?;
    Ok(Some(serde_json::from_slice(&bytes)?))
}

pub fn write_manifest(root: &Path, manifest: &ProjectManifest) -> Result<(), ProjectError> {
    fs::create_dir_all(forge_dir(root))?;
    let bytes = serde_json::to_vec_pretty(manifest)?;
    fs::write(manifest_path(root), bytes)?;
    Ok(())
}

pub fn read_history(root: &Path) -> Result<ProjectHistory, ProjectError> {
    let p = history_path(root);
    if !p.exists() {
        return Ok(ProjectHistory::default());
    }
    let bytes = fs::read(&p)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn write_history(root: &Path, history: &ProjectHistory) -> Result<(), ProjectError> {
    fs::create_dir_all(forge_dir(root))?;
    let bytes = serde_json::to_vec_pretty(history)?;
    fs::write(history_path(root), bytes)?;
    Ok(())
}

pub struct JournalWriteParams<'a> {
    pub root: &'a Path,
    pub tx_id: &'a str,
    pub commit_token: &'a str,
    pub base_revision: &'a ProjectRevision,
    pub target_revision: &'a ProjectRevision,
    pub description: &'a str,
    pub writes: &'a [(String, FileEditKind, Vec<u8>, bool)],
    pub fault: Option<PublishFault>,
}

pub fn execute_journaled_write(params: JournalWriteParams<'_>) -> Result<(), ProjectError> {
    let JournalWriteParams {
        root,
        tx_id,
        commit_token,
        base_revision,
        target_revision,
        description,
        writes,
        fault,
    } = params;
    let fdir = forge_dir(root);
    let staging = fdir.join(STAGING_DIR).join(tx_id);
    let backup = fdir.join(BACKUP_DIR).join(tx_id);
    fs::create_dir_all(&staging)?;
    fs::create_dir_all(&backup)?;

    let mut entries = Vec::with_capacity(writes.len());
    for (idx, (rel_path, _kind, new_bytes, is_asset)) in writes.iter().enumerate() {
        let abs = check_path_within_root(root, rel_path)?;
        let staged_rel = format!("{idx:04}.staged");
        let staged_abs = staging.join(&staged_rel);
        fs::write(&staged_abs, new_bytes)?;

        let existed_before = abs.exists();
        let backup_rel = if existed_before {
            let b_rel = format!("{idx:04}.bak");
            let orig_bytes = fs::read(&abs)?;
            fs::write(backup.join(&b_rel), orig_bytes)?;
            Some(b_rel)
        } else {
            None
        };

        entries.push(JournalEntryRecord {
            rel_path: rel_path.clone(),
            existed_before,
            backup_rel,
            staged_rel,
            expected_sha: sha256_hex(new_bytes),
            is_asset: *is_asset,
        });
    }

    let mut record = JournalRecord {
        tx_id: tx_id.to_string(),
        commit_token: commit_token.to_string(),
        state: TransactionState::Preparing,
        base_revision: base_revision.clone(),
        target_revision: target_revision.clone(),
        description: description.to_string(),
        entries,
    };

    let jpath = journal_path(root);
    fs::write(&jpath, serde_json::to_vec_pretty(&record)?)?;

    record.state = TransactionState::Committing;
    fs::write(&jpath, serde_json::to_vec_pretty(&record)?)?;

    for (idx, entry) in record.entries.iter().enumerate() {
        if fault == Some(PublishFault::FailAtFile(idx)) {
            return Err(ProjectError::PublishFailed {
                rel_path: entry.rel_path.clone(),
                index: idx,
                detail: "simulated publish write fault".into(),
            });
        }
        let abs = check_path_within_root(root, &entry.rel_path)?;
        if let Some(parent) = abs.parent() {
            fs::create_dir_all(parent)?;
        }
        let staged_bytes = fs::read(staging.join(&entry.staged_rel))?;
        fs::write(&abs, staged_bytes)?;
    }

    write_manifest(
        root,
        &ProjectManifest {
            project_id: target_revision.project_id.clone(),
            revision: target_revision.clone(),
        },
    )?;

    record.state = TransactionState::Committed;
    fs::write(&jpath, serde_json::to_vec_pretty(&record)?)?;

    // Clean up transaction staging/backup/journal once fully committed.
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_dir_all(&backup);
    let _ = fs::remove_file(&jpath);
    Ok(())
}

pub fn recover_pending_journal(root: &Path) -> Result<RecoveryReport, ProjectError> {
    let jpath = journal_path(root);
    if !jpath.exists() {
        return Ok(RecoveryReport::default());
    }
    let bytes = fs::read(&jpath)?;
    let record: JournalRecord = serde_json::from_slice(&bytes)?;
    let fdir = forge_dir(root);
    let staging = fdir.join(STAGING_DIR).join(&record.tx_id);
    let backup = fdir.join(BACKUP_DIR).join(&record.tx_id);

    let mut report = RecoveryReport {
        had_pending_journal: true,
        prior_state: Some(record.state),
        restored_files: Vec::new(),
        removed_new_files: Vec::new(),
        finalized_committed: false,
    };

    match record.state {
        TransactionState::Committed => {
            write_manifest(
                root,
                &ProjectManifest {
                    project_id: record.target_revision.project_id.clone(),
                    revision: record.target_revision.clone(),
                },
            )?;
            report.finalized_committed = true;
        }
        TransactionState::Preparing | TransactionState::Committing => {
            for entry in &record.entries {
                let abs = check_path_within_root(root, &entry.rel_path)?;
                if entry.existed_before {
                    if let Some(b_rel) = &entry.backup_rel {
                        let bak_bytes = fs::read(backup.join(b_rel))?;
                        if let Some(parent) = abs.parent() {
                            fs::create_dir_all(parent)?;
                        }
                        fs::write(&abs, bak_bytes)?;
                        report.restored_files.push(entry.rel_path.clone());
                    }
                } else if abs.exists() {
                    fs::remove_file(&abs)?;
                    report.removed_new_files.push(entry.rel_path.clone());
                }
            }
            write_manifest(
                root,
                &ProjectManifest {
                    project_id: record.base_revision.project_id.clone(),
                    revision: record.base_revision.clone(),
                },
            )?;
        }
    }

    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_dir_all(&backup);
    let _ = fs::remove_file(&jpath);
    Ok(report)
}
