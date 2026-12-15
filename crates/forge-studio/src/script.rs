//! Script actions and JSON telemetry contracts for `auto-forge --smoke-frames`.

use agp::renderer::AdapterInfoReport;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Serializable/deserializable snapshot of the host GPU adapter report.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StudioAdapterReport {
    pub name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    pub driver_info: String,
    pub vendor: u32,
    pub device: u32,
}

impl From<&AdapterInfoReport> for StudioAdapterReport {
    fn from(info: &AdapterInfoReport) -> Self {
        Self {
            name: info.name.clone(),
            backend: info.backend.clone(),
            device_type: info.device_type.clone(),
            driver: info.driver.clone(),
            driver_info: info.driver_info.clone(),
            vendor: info.vendor,
            device: info.device,
        }
    }
}

/// Deterministic input / command step executed during `--smoke-frames --script`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum StudioScriptAction {
    /// Click inside the product viewport (`norm_x`, `norm_y` in `0.0..=1.0`),
    /// optionally targeting a logical element label/event when testing headless scripts.
    ClickProduct {
        norm_x: f32,
        norm_y: f32,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        event_name: Option<String>,
    },
    /// Click an interactive Studio overlay button by widget container id
    /// (`mode-create`, `mode-edit`, `mode-play`, `mode-pick`, `accept-preview`, `export-ac`, `export-a2r`).
    ClickOverlayButton { id: String },
    /// Apply or stage a literal edit to a node's member field in Edit/Create mode.
    EditProperty {
        module: String,
        node: String,
        member: String,
        value: String,
        #[serde(default = "default_true")]
        accept: bool,
    },
    /// Edit the currently selected node's primary editable literal field.
    SetSelectedValue {
        value: String,
        #[serde(default = "default_true")]
        accept: bool,
    },
    /// Host command / `Escape` key used to exit `Play` mode back into `Create`.
    HostEscape,
    /// Send a host or product keystroke (`Escape`, `ArrowUp`, `w`, `Space`, `z` with `ctrl: true`, etc.).
    SendKey {
        key: String,
        #[serde(default)]
        ctrl: bool,
    },
    /// Request an AI proposal with an explicit three-tier scope (`single`, `collection`, `generator`).
    RequestScopedAi {
        prompt: String,
        scope_kind: String,
        #[serde(default)]
        targets: Vec<String>,
        #[serde(default)]
        rule_summary: Option<String>,
    },
    /// Type text into a Launcher/Studio text input by widget id (or active field fallback).
    TypeInput { id: String, text: String },
    /// Click an interactive Launcher button by widget id
    /// (`kind-app`, `kind-game2d`, `kind-game3d`, `launcher-create`, `launcher-settings-toggle`, `settings-save`, `recent-0`, ...).
    ClickLauncherButton { id: String },
    /// Return from active project workspace back to Launcher (`Home`).
    ReturnHome,
    /// Orbit active 3D viewport camera around its target (`view-3d` projects).
    OrbitCamera { delta_yaw: f32, delta_pitch: f32 },
    /// Pan active 3D viewport camera in view-plane screen space (`view-3d` projects).
    PanCamera { dx: f32, dy: f32 },
    /// Zoom active 3D viewport camera (`delta > 0` zooms in).
    ZoomCamera { delta: f32 },
    /// Perform same-frame 3D viewport `raycast` pick at normalized screen coordinates.
    Pick3d { norm_x: f32, norm_y: f32 },
    /// Paint / autotile / erase a single TileMap grid cell `(cx, cy)` using current `TileMapEditorState`.
    PaintTileCell { cx: i32, cy: i32 },
    /// Advance 2D real-time fixed-step Play loop for `frames` ticks while holding `keys`.
    StepPlay {
        frames: u32,
        #[serde(default)]
        keys: Vec<String>,
        #[serde(default = "default_play_dt")]
        dt: f32,
    },
    /// Advance `SpriteAnimStudioState` preview clock cleanly in headless tests.
    StepAnimPreview {
        frames: u32,
        #[serde(default = "default_play_dt")]
        dt: f32,
    },
    /// Move `ForgeRigDoc::ik_target` and invoke active 2D/3D IK solver.
    SetRigIkTarget { x: f32, y: f32 },
    /// Paint skin weights near `(x, y)` in rig coordinates onto active selected bone.
    PaintRigWeight { x: f32, y: f32 },
    /// Toggle `F3` Play Debug Overlay in active 2D Play session.
    TogglePlayDebug,
    /// Dispatch a structured App UI action (`@page:...`, `@list:add:...`, `@kv:set:...`, etc.).
    AppAction { command: String },
    /// Advance active App countdown timers (`@timer:*`) by `secs`.
    TickAppTimers { secs: f32 },
    /// Resize the compositor surface and all attached 2D/3D viewports cleanly.
    ResizeViewport { width: u32, height: u32 },
    /// Capture the composited GPU frame to a PNG file immediately after rendering.
    CapturePng { path: PathBuf },
}

fn default_true() -> bool {
    true
}

fn default_play_dt() -> f32 {
    1.0 / 60.0
}

/// Recorded routing & state evidence for one executed script step.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActionTrace {
    pub step: usize,
    pub kind: String,
    pub receiver: String,
    pub overlay_drawn: bool,
    pub mode_before: String,
    pub mode_after: String,
    pub product_events_before: usize,
    pub product_events_after: usize,
    pub selected_node_after: Option<String>,
    pub revision_after: String,
    pub png_sha256: Option<String>,
    pub error: Option<String>,
}

/// Complete report emitted by `auto-forge --report <path>`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SmokeReport {
    pub adapter: StudioAdapterReport,
    pub device_token: String,
    pub frames_rendered: u64,
    pub composite_png: Option<String>,
    pub composite_png_sha256: String,
    pub distinct_rgb_samples: usize,
    pub non_uniform_pixels: bool,
    pub portal_upload_bytes: u64,
    pub final_mode: String,
    pub final_revision: String,
    pub overlay_drawn_final: bool,
    pub selected_node: Option<String>,
    pub actions: Vec<ActionTrace>,
}
