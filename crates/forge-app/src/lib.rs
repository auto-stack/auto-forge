//! AutoForge V2 application coordinator: Create / Edit / Play input
//! dispatch, inspector state, and isolated preview -> accept -> persist
//! workflow.

pub mod agent;
pub mod mode;
pub mod prototype;
pub mod session;

pub use mode::{
    AppDispatcher, CreationSlotEvent, DispatchAction, InteractionMode, PointerReceiver,
};
pub use prototype::{
    reopen_ordinary_project, CreationRequest, GameEntryEvent, PrototypeCandidate,
    PrototypeCoordinator, PrototypeError, PrototypeKind, PrototypeMetrics, RecentProjectEntry,
    RecentProjectsStore, TemplateRegistry, TemplateSpec,
};
pub use session::{
    CandidatePreview, ForgeAppError, ForgeAppSession, InspectorProperty, InspectorState,
};
