//! AutoForge V2 AC and A2R cold product outputs: pre-export gate, native
//! `ac.mod/1` & `a2r.mod/1` compilation, atomic last-good preservation, cold
//! runners without AutoVM/Forge/network, and staged three-backend receipts.

pub mod a2r;
pub mod ac;
pub mod bundle;
pub mod gate;
mod project_scene;
mod publish;
pub mod receipt;
pub mod request;
pub mod scene3d;
#[path = "../../scene3d_runtime.rs"]
mod scene3d_runtime;

pub use a2r::{build_a2r_output, A2rTopdownRunner, A2rWidgetRunner};
pub use ac::{build_ac_output, AcTopdownRunner, AcWidgetRunner};
pub use bundle::{
    build_standalone_bundle, build_standalone_bundle_cancellable, BundleCharacter2d,
    BundleFxConfig2d, BundleGameplay2d, BundleRig2d, BundleSpriteAnim2d, BundleTileMap2d,
    BundleUiPresentation, StandaloneBundleManifest, StandaloneBundleRequest,
    STANDALONE_BUNDLE_FORMAT,
};
pub use gate::{
    assert_clean_output_tree, scan_unbound_creation_slot, GateError, UnboundSlotDiagnostic,
};
pub use publish::validate_output_path;
pub use receipt::{
    AcOutputReceipt, BackendRunRecord, PhaseStatus, ThreeBackendReceipt, AC_PHASE_RECEIPT_FORMAT,
    THREE_BACKEND_RECEIPT_FORMAT,
};
pub use request::{OutputBackend, OutputError, OutputManifest, OutputRequest, ProductShape};
pub use scene3d::{
    scene3d_default_vp, scene3d_source_pairs, verify_scene3d_three_backend_parity,
    Scene3dColdRunner, Scene3dParityReport, SCENE3D_DEFAULT_EYE, SCENE3D_DEFAULT_PIXELS,
};
