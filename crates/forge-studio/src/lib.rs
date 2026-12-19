//! AutoForge Desktop Studio shell (`auto-forge.exe`).
//!
//! Hosts [`StudioShell`], [`StudioRuntime`], [`LauncherSurfaceUi`], and
//! [`StudioCompositor`] over a single shared `agp::renderer::GpuDevice`,
//! rendering both the zero-argument Launcher and active project workspaces into
//! offscreen GPU targets composited with `PortalQuadPipeline`.

pub mod anim_studio;
pub mod authoring;
pub mod canvas2d;
pub mod character_studio;
pub mod cli;
pub mod compositor;
pub mod editor_highlight;
pub mod export_modal;
pub mod file_dialog;
pub mod fx_debug_studio;
pub mod gameplay3d_studio;
mod icons;
pub mod jobs;
pub mod launcher;
pub mod product_pick;
pub mod rig_studio;
pub mod script;
pub mod settings;
pub mod studio_app;
pub mod theme;
pub mod tilemap_studio;
mod toolkit;
pub mod workbench;

pub use cli::StudioCliArgs;
pub use compositor::{
    run_headless_smoke, run_windowed_studio, StudioCompositor, StudioError, StudioShell,
    WindowClickOutcome,
};
pub use file_dialog::{FileDialogPort, NativeFileDialog};
pub use launcher::{
    create_prototype_from_launcher, LauncherSurfaceUi, LauncherTrialSummary, StarterTemplateAgent,
};
pub use script::{ActionTrace, SmokeReport, StudioScriptAction};
pub use settings::{
    load_settings, recent_store_path, resolve_studio_home, save_settings, LauncherSettings,
};
pub use studio_app::{StudioModeLabel, StudioRuntime};
