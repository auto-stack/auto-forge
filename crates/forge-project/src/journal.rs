use crate::auth::{check_path_within_root, is_reparse_or_symlink, normalize_rel_path};
use crate::model::{sha256_hex, FileEditKind, ProjectError, ProjectRevision};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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

/// Additional on-disk metadata. Keep the original public manifest and
/// history structs usable by old clients, including literal construction.
#[derive(Serialize, Deserialize)]
pub(crate) struct StoredManifest {
    #[serde(flatten)]
    pub project: ProjectManifest,
    #[serde(default)]
    pub license_revision: u64,
    #[serde(default)]
    pub licenses: BTreeMap<u64, BTreeMap<String, String>>,
}

impl StoredManifest {
    pub fn new(project: ProjectManifest) -> Self {
        Self {
            license_revision: project.revision.seq,
            project,
            licenses: BTreeMap::new(),
        }
    }

    pub fn read(root: &Path) -> Result<Option<Self>, ProjectError> {
        let p = manifest_path(root);
        if !p.exists() {
            return Ok(None);
        }
        Ok(Some(serde_json::from_slice(&fs::read(p)?)?))
    }

    pub fn current_licenses(&self, revision: &ProjectRevision) -> BTreeMap<String, String> {
        let mut current = self
            .licenses
            .get(&self.license_revision)
            .cloned()
            .unwrap_or_default();
        // A file replaced outside Forge must not inherit a previous license.
        current.retain(|path, _| {
            revision
                .assets
                .get(path)
                .is_some_and(|hash| self.project.revision.assets.get(path) == Some(hash))
        });
        current
    }

    pub fn write(&self, root: &Path) -> Result<(), ProjectError> {
        fs::create_dir_all(forge_dir(root))?;
        write_atomic(&manifest_path(root), &serde_json::to_vec_pretty(self)?)
    }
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
    let mut stored =
        StoredManifest::read(root)?.unwrap_or_else(|| StoredManifest::new(manifest.clone()));
    stored.project = manifest.clone();
    stored.write(root)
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
    write_atomic(&history_path(root), &serde_json::to_vec(history)?)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ProjectError> {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let temp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    Ok(result?)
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
    execute_transaction(params, &[], None)
}

pub(crate) fn execute_project_transaction(
    params: JournalWriteParams<'_>,
    deletions: &[(String, bool)],
    history: &ProjectHistory,
    manifest: &StoredManifest,
) -> Result<(), ProjectError> {
    execute_transaction(params, deletions, Some((history, manifest)))
}

fn acquire_writer(root: &Path) -> Result<fs::File, ProjectError> {
    let dir = forge_dir(root);
    if is_reparse_or_symlink(&dir)? {
        return Err(ProjectError::SymlinkEscape(dir.display().to_string()));
    }
    fs::create_dir_all(&dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("writer.lock"))?;
    lock.try_lock().map_err(std::io::Error::from)?;
    Ok(lock)
}

/// The display name may be shared by independent projects. Issue a stable,
/// opaque publisher ID on first export, outside source history and undo.
pub(crate) fn publisher_id(root: &Path) -> Result<String, ProjectError> {
    let _lock = acquire_writer(root)?;
    if has_pending_journal(root) {
        return Err(ProjectError::RecoveryRequired);
    }
    let path = forge_dir(root).join("publisher-id");
    if is_reparse_or_symlink(&path)? {
        return Err(ProjectError::SymlinkEscape(path.display().to_string()));
    }
    let mut seed = [0u8; 32];
    if path.try_exists()? {
        seed = fs::read(&path)?
            .try_into()
            .map_err(|_| ProjectError::ExternalModification {
                rel_path: ".forge/publisher-id".into(),
            })?;
    } else {
        getrandom::fill(&mut seed).map_err(|e| std::io::Error::other(e.to_string()))?;
        write_atomic(&path, &seed)?;
    }
    Ok(sha256_hex(&seed))
}

fn check_fault(fault: Option<PublishFault>, index: usize, path: &str) -> Result<(), ProjectError> {
    if fault == Some(PublishFault::FailAtFile(index)) {
        return Err(ProjectError::PublishFailed {
            rel_path: path.to_owned(),
            index,
            detail: "simulated publish write fault".into(),
        });
    }
    Ok(())
}

fn execute_transaction(
    params: JournalWriteParams<'_>,
    deletions: &[(String, bool)],
    metadata: Option<(&ProjectHistory, &StoredManifest)>,
) -> Result<(), ProjectError> {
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
    let _lock = acquire_writer(root)?;
    if has_pending_journal(root) {
        return Err(ProjectError::RecoveryRequired);
    }
    if let Some(current) = read_manifest(root)? {
        if current.revision.seq != base_revision.seq {
            return Err(ProjectError::StaleRevision {
                expected: base_revision.seq,
                actual: current.revision.seq,
                expected_digest: base_revision.content_digest(),
                actual_digest: current.revision.content_digest(),
            });
        }
    }
    let fdir = forge_dir(root);
    // Commit tokens may contain relative source paths. Use an opaque directory
    // component even for such tokens and keep the original in the journal.
    let tx_id = sha256_hex(tx_id.as_bytes());
    let staging = fdir.join(STAGING_DIR).join(&tx_id);
    let backup = fdir.join(BACKUP_DIR).join(&tx_id);
    for dir in [
        fdir.join(STAGING_DIR),
        fdir.join(BACKUP_DIR),
        staging.clone(),
        backup.clone(),
    ] {
        if is_reparse_or_symlink(&dir)? {
            return Err(ProjectError::SymlinkEscape(dir.display().to_string()));
        }
    }
    fs::create_dir_all(&staging)?;
    fs::create_dir_all(&backup)?;

    let mut entries = Vec::with_capacity(writes.len() + deletions.len());
    let updates = writes
        .iter()
        .map(|(path, _, bytes, asset)| (path, Some(bytes), asset));
    let removals = deletions.iter().map(|(path, asset)| (path, None, asset));
    for (idx, (rel_path, replacement, is_asset)) in updates.chain(removals).enumerate() {
        let abs = check_path_within_root(root, rel_path)?;
        // An empty staged path represents a deletion. It has the same backup
        // and recovery semantics as a replacement, even during undo.
        let (staged_rel, expected_sha) = if let Some(bytes) = replacement {
            let name = format!("{idx:04}.staged");
            fs::write(staging.join(&name), bytes)?;
            (name, sha256_hex(bytes))
        } else {
            (String::new(), String::new())
        };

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
            expected_sha,
            is_asset: *is_asset,
        });
    }

    // Stage metadata before publishing any authored bytes. Recovery restores
    // the previous history and license map if either half fails to publish.
    if let Some((history, manifest)) = metadata {
        for name in [HISTORY_FILE, MANIFEST_FILE] {
            fs::copy(fdir.join(name), backup.join(name))?;
        }
        fs::write(staging.join(HISTORY_FILE), serde_json::to_vec(history)?)?;
        fs::write(
            staging.join(MANIFEST_FILE),
            serde_json::to_vec_pretty(manifest)?,
        )?;
    }
    let mut record = JournalRecord {
        tx_id,
        commit_token: commit_token.to_string(),
        state: TransactionState::Preparing,
        base_revision: base_revision.clone(),
        target_revision: target_revision.clone(),
        description: description.to_string(),
        entries,
    };

    let jpath = journal_path(root);
    write_atomic(&jpath, &serde_json::to_vec_pretty(&record)?)?;

    record.state = TransactionState::Committing;
    write_atomic(&jpath, &serde_json::to_vec_pretty(&record)?)?;

    for (idx, entry) in record.entries.iter().enumerate() {
        check_fault(fault, idx, &entry.rel_path)?;
        let abs = check_path_within_root(root, &entry.rel_path)?;
        if entry.staged_rel.is_empty() {
            if entry.existed_before {
                fs::remove_file(abs)?;
            }
            continue;
        }
        if let Some(parent) = abs.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(staging.join(&entry.staged_rel), &abs)?;
    }

    if metadata.is_some() {
        for (idx, name) in [HISTORY_FILE, MANIFEST_FILE].iter().enumerate() {
            check_fault(fault, record.entries.len() + idx, name)?;
            fs::rename(staging.join(name), fdir.join(name))?;
        }
    } else {
        write_manifest(
            root,
            &ProjectManifest {
                project_id: target_revision.project_id.clone(),
                revision: target_revision.clone(),
            },
        )?;
    }

    record.state = TransactionState::Committed;
    write_atomic(&jpath, &serde_json::to_vec_pretty(&record)?)?;

    // Clean up transaction staging/backup/journal once fully committed.
    fs::remove_file(&jpath)?;
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_dir_all(&backup);
    Ok(())
}

pub fn recover_pending_journal(root: &Path) -> Result<RecoveryReport, ProjectError> {
    let jpath = journal_path(root);
    if !jpath.exists() {
        return Ok(RecoveryReport::default());
    }
    let _lock = acquire_writer(root)?;
    let bytes = fs::read(&jpath)?;
    let record: JournalRecord = serde_json::from_slice(&bytes)?;
    let fdir = forge_dir(root);
    let tx_id = normalize_rel_path(&record.tx_id)?;
    let staging = check_path_within_root(&fdir, &format!("{STAGING_DIR}/{tx_id}"))?;
    let backup = check_path_within_root(&fdir, &format!("{BACKUP_DIR}/{tx_id}"))?;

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
                        let bak_bytes = fs::read(check_path_within_root(&backup, b_rel)?)?;
                        if let Some(parent) = abs.parent() {
                            fs::create_dir_all(parent)?;
                        }
                        write_atomic(&abs, &bak_bytes)?;
                        report.restored_files.push(entry.rel_path.clone());
                    }
                } else if abs.exists() {
                    fs::remove_file(&abs)?;
                    report.removed_new_files.push(entry.rel_path.clone());
                }
            }
            if backup.join(MANIFEST_FILE).is_file() {
                for name in [HISTORY_FILE, MANIFEST_FILE] {
                    let bytes = fs::read(check_path_within_root(&backup, name)?)?;
                    write_atomic(&fdir.join(name), &bytes)?;
                }
            } else {
                // Journals created before PLAN-043 did not stage history.
                write_manifest(
                    root,
                    &ProjectManifest {
                        project_id: record.base_revision.project_id.clone(),
                        revision: record.base_revision.clone(),
                    },
                )?;
            }
        }
    }

    fs::remove_file(&jpath)?;
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_dir_all(&backup);
    Ok(report)
}
