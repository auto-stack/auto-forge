use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use thiserror::Error;

pub const DEFAULT_SCHEMA_ID: &str = "ace.age.package/v1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRevision {
    pub project_id: String,
    pub seq: u64,
    /// Relative path (normalized `/`) -> SHA-256 hex digest.
    pub files: BTreeMap<String, String>,
    /// Relative asset path (normalized `/`) -> SHA-256 hex digest.
    pub assets: BTreeMap<String, String>,
    pub schema_id: String,
}

impl ProjectRevision {
    pub fn content_digest(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.project_id.as_bytes());
        hasher.update(b":");
        hasher.update(self.schema_id.as_bytes());
        for (path, sha) in &self.files {
            hasher.update(b"\nF:");
            hasher.update(path.as_bytes());
            hasher.update(b"=");
            hasher.update(sha.as_bytes());
        }
        for (path, sha) in &self.assets {
            hasher.update(b"\nA:");
            hasher.update(path.as_bytes());
            hasher.update(b"=");
            hasher.update(sha.as_bytes());
        }
        hex_digest(&hasher.finalize())
    }
}

/// Logical identity of a declaration, instance, or member in ordinary `.at` source.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceKey {
    pub package: String,
    pub module: String,
    pub decl: String,
    pub instance_path: Vec<String>,
    pub member_path: Vec<String>,
}

impl SourceKey {
    pub fn new(
        package: impl Into<String>,
        module: impl Into<String>,
        decl: impl Into<String>,
        instance_path: Vec<String>,
        member_path: Vec<String>,
    ) -> Self {
        Self {
            package: package.into(),
            module: module.into(),
            decl: decl.into(),
            instance_path,
            member_path,
        }
    }

    pub fn canonical(&self) -> String {
        let mut out = format!("{}::{}::{}", self.package, self.module, self.decl);
        if !self.instance_path.is_empty() {
            out.push('#');
            out.push_str(&self.instance_path.join("."));
        }
        if !self.member_path.is_empty() {
            out.push('@');
            out.push_str(&self.member_path.join("."));
        }
        out
    }
}

impl fmt::Display for SourceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.canonical())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSpan {
    pub rel_path: String,
    pub start: usize,
    pub end: usize,
    pub revision_seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditKind {
    SetLiteralString(String),
    SetLiteralNumber(String),
    SetLiteralBool(bool),
    SetTuple2(String, String),
    SetTuple3(String, String, String),
    ReplaceNodeElement(String),
    InsertHandlerFragment {
        msg_variant: String,
        handler_body: String,
        view_snippet: Option<String>,
    },
    RenameSymbol {
        from: String,
        to: String,
    },
    ReplaceFileContent(String),
    CreateFile(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditIntent {
    pub base_revision: ProjectRevision,
    pub target: SourceKey,
    pub kind: EditKind,
    pub commit_token: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileEditKind {
    Modify,
    Create,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEdit {
    pub rel_path: String,
    pub kind: FileEditKind,
    pub new_bytes: Vec<u8>,
    pub expected_base_sha: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetEdit {
    pub rel_path: String,
    pub new_bytes: Vec<u8>,
    pub license: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changeset {
    pub base_revision: ProjectRevision,
    pub edits: Vec<FileEdit>,
    pub assets: Vec<AssetEdit>,
    pub description: String,
    pub commit_token: String,
}

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("project root not found or invalid: {0}")]
    InvalidRoot(String),

    #[error("path authorization rejected `{path}`: {reason}")]
    PathUnauthorized { path: String, reason: String },

    #[error("reparse point / symlink escape rejected at `{0}`")]
    SymlinkEscape(String),

    #[error("project has an incomplete journal and requires recovery before opening")]
    RecoveryRequired,

    #[error("stale revision: expected seq {expected} ({expected_digest}), found seq {actual} ({actual_digest})")]
    StaleRevision {
        expected: u64,
        actual: u64,
        expected_digest: String,
        actual_digest: String,
    },

    #[error("external modification detected on `{rel_path}`")]
    ExternalModification { rel_path: String },

    #[error("duplicate commit token `{0}` already applied")]
    AlreadyApplied(String),

    #[error("target source key not found in current revision: {0}")]
    TargetNotFound(String),

    #[error("target `{key}` is read-only or unsupported for `{op}`: {reason}")]
    UnsupportedEdit {
        key: String,
        op: String,
        reason: String,
    },

    #[error("source parse error in `{rel_path}` @{start}..{end}: {message}")]
    SourceParseError {
        rel_path: String,
        start: usize,
        end: usize,
        message: String,
    },

    #[error("nothing to undo")]
    NothingToUndo,

    #[error("nothing to redo")]
    NothingToRedo,

    #[error("publish fault injected at file `{rel_path}` (index {index}): {detail}")]
    PublishFailed {
        rel_path: String,
        index: usize,
        detail: String,
    },

    #[error("asset edit `{rel_path}` missing required license metadata")]
    MissingAssetLicense { rel_path: String },

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_digest(&hasher.finalize())
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}
