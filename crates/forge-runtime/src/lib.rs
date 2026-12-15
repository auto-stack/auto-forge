//! AutoForge V2 runtime host: ACE/AGE LanguagePort, isolated AV
//! PreviewSession, deterministic AV-driven observation/frame oracle, and
//! viewport-aware Selection & hit-testing.

pub mod gltf_asset;
pub mod language;
pub mod live;
pub mod preview;
pub mod selection;
pub mod sprite_anim2d;
pub mod tilemap2d;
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
pub use sprite_anim2d::{
    extract_frame_rgba, infer_action_intent, ActionIntent, AnimClipDef, AnimNotifyDef,
    AnimNotifyEvent, AnimSample, DeterministicKeyframeSynthesizer, FacingDir, ForgeSpriteAnimDoc,
    KeyframeGenPort, KeyframeGenRequest, KeyframeGenResult, SpriteAnimGraph, ANIM_DOC_SCHEMA,
    DEFAULT_ANIM_REL, DEFAULT_GENERATED_SHEET_REL,
};
pub use tilemap2d::{
    cell_key, default_tileset_v2, load_tileset_or_default, parse_cell_key,
    rebuild_tileset_for_settings, ForgeTileCell, ForgeTileLayer, ForgeTileMapDoc, MotionMode2d,
    Play2dStepResult, Play2dWorld, DEFAULT_TILEMAP_REL, DEFAULT_TILESET_REL, FIXED_PLAY_DT,
    TILEMAP_SCHEMA_V1,
};
pub use topdown::{TopdownAvSession, TopdownTickResult};
