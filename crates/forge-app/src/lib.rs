//! AutoForge V2 application coordinator: Create / Edit / Play input
//! dispatch, inspector state, and isolated preview -> accept -> persist
//! workflow.

pub mod agent;
pub mod assets;
pub mod journey;
pub mod mode;
pub mod progressive;
pub mod prototype;
pub mod scope;
pub mod session;
pub mod telemetry;
pub mod world3d;

pub use assets::{AssetImportRequest, AssetKind, AssetWorkbench, ImportedAssetReceipt};
pub use scope::{ScopeCoordinator, ScopePreview, ScopeTier};
pub use telemetry::{TargetBandsMs, TelemetryCollector, TelemetryReport, TelemetrySample};

pub use journey::{
    notes_favorites_starter_template, BackendAcceptanceStatus, JourneyEvidenceEntry,
    ProductAcceptanceReceipt, PRODUCT_ACCEPTANCE_RECEIPT_FORMAT,
};

pub use mode::{
    AppDispatcher, CreationSlotEvent, DispatchAction, InteractionMode, PointerReceiver,
};
pub use progressive::{
    resolve_slot_binding, ConfirmedPreference, CreationSlot, ProgressiveCoordinator,
    ProgressiveError, ProjectMemoryStore, SlotAnswer, SlotAnswerOutcome, SlotBindingState,
    SlotQuestion, SlotTriggerOutcome,
};
pub use prototype::{
    reopen_ordinary_project, CreationRequest, GameEntryEvent, PrototypeCandidate,
    PrototypeCoordinator, PrototypeError, PrototypeKind, PrototypeMetrics, RecentProjectEntry,
    RecentProjectsStore, TemplateRegistry, TemplateSpec,
};
pub use session::{
    CandidatePreview, ForgeAppError, ForgeAppSession, InspectorProperty, InspectorState,
};
