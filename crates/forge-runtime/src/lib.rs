//! AutoForge V2 runtime host: ACE/AGE LanguagePort, isolated AV
//! PreviewSession, deterministic AV-driven observation/frame oracle, and
//! viewport-aware Selection & hit-testing.

pub mod gltf_asset;
pub mod language;
pub mod live;
pub mod preview;
pub mod selection;
pub mod topdown;
pub mod view3d_gpu;
pub mod world3d;

pub use ace_av::age_component::ComponentFieldValue;
pub use language::{
    extract_project_theme_directive, LanguagePort, ProjectProfileKind, SourceDiagnostic,
    VerifiedKind, VerifiedProject, VerifiedSceneShape, VerifiedWidgetElement,
};
pub use preview::{
    CreationSlotRef, Observation, OwnerRegistrySnapshot, PreviewGrants, PreviewRequest,
    PreviewSession, RuntimeError,
};
pub use selection::{
    pick_at, validate_selection, HitElement, HitLayer, Selection, ViewportTransform,
};
pub use topdown::{TopdownAvSession, TopdownTickResult};
