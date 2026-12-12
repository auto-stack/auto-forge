//! AutoForge V2 project model, CST source indexing, authorization, and
//! transactional journal persistence.
//!
//! Ordinary `.at` source files are the sole business truth. `.forge/` holds
//! only operational metadata (`manifest.json`, `journal.json`, `history.json`,
//! `staging/`, `backup/`).

pub mod auth;
pub mod journal;
pub mod model;
pub mod source_map;
pub mod store;

pub use auth::{check_path_within_root, normalize_rel_path, ProjectRoots};
pub use journal::{PublishFault, RecoveryReport, TransactionState};
pub use model::{
    AssetEdit, Changeset, EditIntent, EditKind, FileEdit, FileEditKind, ProjectError,
    ProjectRevision, SourceKey, SourceSpan,
};
pub use source_map::{plan_changeset_from_intent, SourceEntry, SourceEntryKind, SourceIndex};
pub use store::{ForgeProject, UndoOutcome};
