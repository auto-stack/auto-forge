//! AutoForge Desktop Studio shell (`auto-forge.exe`).
//!
//! Hosts [`StudioRuntime`] and [`StudioCompositor`] over a single shared
//! `agp::renderer::GpuDevice`, rendering both the created product viewport and
//! the Studio creation overlay into offscreen GPU targets composited with
//! `PortalQuadPipeline`, either headlessly (`--smoke-frames`) or in a live
//! `winit` desktop window (`WindowTarget` + `FullScreenBlit`).

pub mod cli;
pub mod compositor;
pub mod script;
pub mod studio_app;

pub use cli::StudioCliArgs;
pub use compositor::{run_headless_smoke, run_windowed_studio, StudioCompositor, StudioError};
pub use script::{ActionTrace, SmokeReport, StudioScriptAction};
pub use studio_app::{StudioModeLabel, StudioRuntime};
