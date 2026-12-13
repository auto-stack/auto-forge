use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetBandsMs {
    pub first_interactive_max_ms: u64,
    pub first_scene_max_ms: u64,
    pub playable_loop_max_ms: u64,
}

impl Default for TargetBandsMs {
    fn default() -> Self {
        Self {
            first_interactive_max_ms: 3_000,
            first_scene_max_ms: 10_000,
            playable_loop_max_ms: 30_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetrySample {
    pub project_kind: String,
    pub device: String,
    pub model: String,
    pub network_mode: String,
    pub cache_state: String,
    pub first_interactive_ms: u64,
    pub first_scene_ms: u64,
    pub playable_loop_ms: u64,
    pub target_bands_ms: TargetBandsMs,
    pub meets_target_bands: bool,
    pub failure_reason: Option<String>,
}

impl TelemetrySample {
    #[allow(clippy::too_many_arguments)]
    pub fn from_measurements(
        project_kind: impl Into<String>,
        device: impl Into<String>,
        model: impl Into<String>,
        network_mode: impl Into<String>,
        cache_state: impl Into<String>,
        first_interactive_ms: u64,
        first_scene_ms: u64,
        playable_loop_ms: u64,
        failure_reason: Option<String>,
    ) -> Self {
        let target_bands_ms = TargetBandsMs::default();
        let meets_target_bands = failure_reason.is_none()
            && first_interactive_ms <= target_bands_ms.first_interactive_max_ms
            && first_scene_ms <= target_bands_ms.first_scene_max_ms
            && playable_loop_ms <= target_bands_ms.playable_loop_max_ms;
        Self {
            project_kind: project_kind.into(),
            device: device.into(),
            model: model.into(),
            network_mode: network_mode.into(),
            cache_state: cache_state.into(),
            first_interactive_ms,
            first_scene_ms,
            playable_loop_ms,
            target_bands_ms,
            meets_target_bands,
            failure_reason,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryReport {
    pub format: String,
    pub sample_count: usize,
    pub passed_count: usize,
    pub failed_count: usize,
    pub samples: Vec<TelemetrySample>,
}

#[derive(Clone, Debug, Default)]
pub struct TelemetryCollector {
    pub samples: Vec<TelemetrySample>,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_sample(&mut self, sample: TelemetrySample) {
        self.samples.push(sample);
    }

    pub fn build_report(&self) -> TelemetryReport {
        let passed_count = self.samples.iter().filter(|s| s.meets_target_bands).count();
        let failed_count = self.samples.len().saturating_sub(passed_count);
        TelemetryReport {
            format: "forge.telemetry/1".into(),
            sample_count: self.samples.len(),
            passed_count,
            failed_count,
            samples: self.samples.clone(),
        }
    }

    pub fn write_report(&self, path: &Path) -> std::io::Result<TelemetryReport> {
        let report = self.build_report();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(&report)?)?;
        Ok(report)
    }
}
