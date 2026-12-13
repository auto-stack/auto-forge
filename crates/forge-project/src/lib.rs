//! AutoForge V2 project model, CST source indexing, authorization, and
//! transactional journal persistence.
//!
//! Ordinary `.at` source files are the sole business truth. `.forge/` holds
//! only operational metadata (`manifest.json`, `journal.json`, `history.json`,
//! `staging/`, `backup/`).

pub mod auth;
pub mod journal;
pub mod model;
pub mod refactor;
pub mod source_map;
pub mod source_package;
pub mod store;

pub use auth::{check_path_within_root, normalize_rel_path, ProjectRoots};
pub use journal::{PublishFault, RecoveryReport, TransactionState};
pub use model::{
    AssetEdit, Changeset, EditIntent, EditKind, FileEdit, FileEditKind, ProjectError,
    ProjectRevision, SourceKey, SourceSpan,
};
pub use refactor::{
    build_multifile_reference_graph, plan_cross_file_rename, CrossFileRenamePreview,
    MultiFileReference, MultiFileReferenceKind,
};
pub use source_map::{plan_changeset_from_intent, SourceEntry, SourceEntryKind, SourceIndex};
pub use source_package::{
    export_source_package, import_source_package, verify_source_package, AssetPackageEntry,
    SourcePackageError, SourcePackageManifest, MANIFEST_FILENAME, SOURCE_PACKAGE_FORMAT,
    SUPPORTED_SDK_VERSION,
};
pub use store::{ForgeProject, UndoOutcome};
