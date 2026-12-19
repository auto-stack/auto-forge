//! AutoForge V2 runtime host: ACE/AGE LanguagePort, isolated AV
//! PreviewSession, deterministic AV-driven observation/frame oracle, and
//! viewport-aware Selection & hit-testing.

pub mod app_data;
pub mod character_gear;
pub mod fx_input_audio;
pub mod gameplay2d;
pub mod gameplay3d;
pub mod gltf_asset;
pub mod language;
pub mod live;
pub mod physics3d;
#[path = "../../play_camera.rs"]
pub mod play_camera;
pub mod preview;
pub mod rig_skinning;
pub mod selection;
pub mod sprite_anim2d;
pub mod tilemap2d;
pub mod topdown;
pub mod torchkeep;
pub mod view3d_gpu;
pub mod world3d;

pub use ace_av::age_component::ComponentFieldValue;
pub use app_data::{
    AppDataStore, AppListItem, AppTimerState, APP_DATA_SCHEMA, DEFAULT_APP_DATA_REL,
};
pub use character_gear::{
    composite_paperdoll_frame, synthesize_paperdoll_atlas, CharacterAppearance, ForgeCharacterDoc,
    ForgeItemRegistryDoc, GearItemDef, GearSlot, GearStats, ItemDef, ItemQuality, ItemRegistry,
    PaperDollLayer, PaperDollRig, PaperDollSlot, CHAR_DOC_SCHEMA, DEFAULT_CHAR_REL,
    DEFAULT_ITEM_REGISTRY_REL, DEFAULT_PAPERDOLL_ATLAS_REL, EYE_PALETTE, GEAR_REGISTRY_SCHEMA,
    GEAR_TINT_PALETTE, HAIR_PALETTE, SKIN_PALETTE,
};
pub use fx_input_audio::{
    binding_summary_list, ensure_default_sfx_wavs, format_action_bindings,
    load_audio_map_or_default, load_fx_doc_or_default, load_input_map_or_default,
    normalize_key_to_input_code, project_has_audio_map, project_has_fx_doc, project_has_input_map,
    rebind_action_primary, save_audio_map, save_fx_doc, save_input_map,
    synthesize_default_event_wav, synthesize_wav_pcm16, AudioEventBinding, ForgeAudioEventMapDoc,
    ForgeFxLightingDoc, ForgePointLightDef, Fx2dPresetKind, AUDIO_MAP_SCHEMA,
    DEFAULT_AUDIO_MAP_REL, DEFAULT_FX_DOC_REL, DEFAULT_INPUT_MAP_REL, FX_DOC_SCHEMA,
};
pub use gameplay2d::{
    load_gameplay2d_doc, project_has_gameplay2d_doc, save_gameplay2d_doc, CollectibleDef,
    CollectibleKind, ForgeGameplay2dDoc, Gameplay2dDrawState, Gameplay2dOutcome, Gameplay2dRuntime,
    Gameplay2dStepEvents, GameplayBurstDot, GoalPortalDef, HazardPatrolDef, DEFAULT_GAMEPLAY2D_REL,
    GAMEPLAY2D_SCHEMA,
};
pub use gameplay3d::{
    load_gameplay3d_doc, project_has_gameplay3d_doc, save_gameplay3d_doc, Atmosphere3dPreset,
    Checkpoint3dDef, Collectible3dDef, Collectible3dKind, ForgeGameplay3dDoc, Gameplay3dBurstDot,
    Gameplay3dOutcome, Gameplay3dRuntime, Gameplay3dStepEvents, GoalBeacon3dDef, HazardPatrol3dDef,
    DEFAULT_GAMEPLAY3D_REL, GAMEPLAY3D_SCHEMA,
};
pub use language::{
    extract_project_theme_directive, LanguagePort, ProjectProfileKind, SourceDiagnostic,
    VerifiedKind, VerifiedProject, VerifiedSceneShape, VerifiedWidgetElement,
};
pub use physics3d::{
    ColliderBox3d, DynamicPrimitiveKind, DynamicVisual3d, Play3dStepResult, Play3dWorld,
    Player3dConfig, FIXED_PLAY3D_DT,
};
pub use preview::{
    CreationSlotRef, Observation, OwnerRegistrySnapshot, PreviewGrants, PreviewRequest,
    PreviewSession, RuntimeError,
};
pub use rig_skinning::{
    rasterize_skinned_rig_rgba, solve_ccd_3d, solve_two_bone_3d, Bone2d, BoneWorldPose, CcdIk2d,
    FabrikIk2d, ForgeRigDoc, ForgeSkinMesh2d, ForgeSkinVertex2d, IkSolution, RigIkSolver,
    RigKeyframe, Skeleton2d, SkeletonMeshDeformer2d, SkinVertex2d, TwoBoneIk2d,
    DEFAULT_BAKED_RIG_SHEET_REL, DEFAULT_RIG_REL, RIG_DOC_SCHEMA,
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
