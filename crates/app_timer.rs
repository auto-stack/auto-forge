//! The Studio and standalone Player use the same timer and on-disk checkpoint policy.
use super::AppDataStore;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const APP_DATA_SCHEMA: &str = "forge.app_data.v1";
const CHECKPOINT_SECS: f64 = 5.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppTimerState {
    pub duration_secs: f32,
    pub remaining_secs: f32,
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub completed_count: u32,
}

impl Default for AppTimerState {
    fn default() -> Self {
        Self {
            duration_secs: 1500.0,
            remaining_secs: 1500.0,
            running: false,
            completed_count: 0,
        }
    }
}

impl AppDataStore {
    pub fn load_or_default(path: &Path) -> Self {
        AppDataCheckpoint::load(path).0
    }

    pub fn has_running_timers(&self) -> bool {
        self.timers.values().any(|t| t.running)
    }

    pub fn tick_timers(&mut self, dt: f32) -> Vec<String> {
        self.advance_timers(dt, None)
    }

    fn advance_timers(
        &mut self,
        dt: f32,
        mut precise: Option<&mut BTreeMap<String, f64>>,
    ) -> Vec<String> {
        if !dt.is_finite() || dt <= 0.0 {
            return Vec::new();
        }
        let mut completed = Vec::new();
        for (id, timer) in &mut self.timers {
            if !timer.running {
                continue;
            }
            // Retain sub-frame precision in the live session without changing the v1 JSON schema.
            let previous = precise
                .as_ref()
                .and_then(|m| m.get(id))
                .copied()
                .filter(|&value| value as f32 == timer.remaining_secs)
                .unwrap_or(f64::from(timer.remaining_secs));
            let remaining = (previous - f64::from(dt)).max(0.0);
            timer.remaining_secs = remaining as f32;
            if remaining <= 0.000001 {
                timer.running = false;
                timer.remaining_secs = timer.duration_secs.max(1.0);
                timer.completed_count = timer.completed_count.saturating_add(1);
                completed.push(id.clone());
                if let Some(times) = precise.as_deref_mut() {
                    times.remove(id);
                }
            } else if let Some(times) = precise.as_deref_mut() {
                if let Some(value) = times.get_mut(id) {
                    *value = remaining;
                } else {
                    times.insert(id.clone(), remaining);
                }
            }
        }
        if !completed.is_empty() {
            let count = self
                .kv
                .get("sessions_done")
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(0);
            self.kv.insert(
                "sessions_done".into(),
                count.saturating_add(completed.len() as i64).to_string(),
            );
        }
        completed
    }

    pub fn timer_mmss(&self, id: &str) -> String {
        let secs = self
            .timers
            .get(id)
            .map(|t| t.remaining_secs.ceil().max(0.0) as u32)
            .unwrap_or(0);
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    pub fn timer_ratio(&self, id: &str) -> f32 {
        let Some(t) = self.timers.get(id) else {
            return 0.0;
        };
        (1.0 - (t.remaining_secs / t.duration_secs.max(1.0))).clamp(0.0, 1.0)
    }
}

#[derive(Debug)]
pub struct AppDataCheckpoint {
    path: PathBuf,
    baseline: Result<Option<Vec<u8>>, String>,
    precise: BTreeMap<String, f64>,
    dirty: bool,
    elapsed: f64,
}

impl AppDataCheckpoint {
    /// App startup must surface invalid data before the first action or timer tick.
    /// A separate data file inherits a validated seed only when it does not exist.
    pub fn load_for_app(path: &Path, seed: Option<&Path>) -> Result<(AppDataStore, Self), String> {
        let (data, mut checkpoint) = Self::load(path);
        let missing = checkpoint
            .baseline
            .as_ref()
            .map_err(Clone::clone)?
            .is_none();
        if let Some(seed) = seed.filter(|s| missing && *s != path) {
            let (initial, source) = Self::load(seed);
            if let Some(bytes) = source.baseline? {
                checkpoint.baseline = Ok(Some(save_atomic(path, None, bytes)?));
                return Ok((initial, checkpoint));
            }
        }
        Ok((data, checkpoint))
    }

    pub fn load(path: &Path) -> (AppDataStore, Self) {
        let mut baseline = read_existing(path);
        let data = match &baseline {
            Ok(Some(bytes)) => serde_json::from_slice::<AppDataStore>(bytes)
                .ok()
                .filter(|d| d.schema == APP_DATA_SCHEMA),
            _ => Some(AppDataStore::default()),
        };
        if data.is_none() {
            baseline = Err(format!(
                "Invalid app data at {}. Original file preserved.",
                path.display()
            ));
        }
        (
            data.unwrap_or_default(),
            Self {
                path: path.to_owned(),
                baseline,
                precise: BTreeMap::new(),
                dirty: false,
                elapsed: 0.0,
            },
        )
    }

    /// Return completed timer IDs and whether this frame requires a checkpoint.
    pub fn tick(&mut self, data: &mut AppDataStore, dt: f32) -> (Vec<String>, bool) {
        if !dt.is_finite() || dt <= 0.0 || !data.has_running_timers() {
            return (Vec::new(), false);
        }
        let completed = data.advance_timers(dt, Some(&mut self.precise));
        self.dirty = true;
        self.elapsed += f64::from(dt);
        let due = !completed.is_empty() || self.elapsed >= CHECKPOINT_SECS;
        if due {
            // Throttle retries on disk errors, even when the window keeps rendering.
            self.elapsed = 0.0;
        }
        (completed, due)
    }

    /// Explicit actions (including pause and reset) are durable immediately.
    pub fn save_changes(&mut self, data: &AppDataStore) -> Result<(), String> {
        self.dirty = true;
        self.flush(data)
    }

    /// Flush the last fraction of a checkpoint interval on exit. A clean exit does no I/O.
    pub fn flush(&mut self, data: &AppDataStore) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        let baseline = self.baseline.as_ref().map_err(Clone::clone)?;
        let bytes =
            serde_json::to_vec_pretty(data).map_err(|e| format!("Serialize app data: {e}"))?;
        let bytes = save_atomic(&self.path, baseline.as_deref(), bytes)?;
        self.baseline = Ok(Some(bytes));
        self.dirty = false;
        self.elapsed = 0.0;
        Ok(())
    }
}

fn read_existing(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("Read {}: {err}", path.display())),
    }
}

fn save_atomic(path: &Path, expected: Option<&[u8]>, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let current = read_existing(path)?;
    if current.as_deref() == Some(bytes.as_slice()) {
        return Ok(bytes);
    }
    let conflict = || format!("{} changed on disk. Reload before saving.", path.display());
    if current.as_deref() != expected {
        return Err(conflict());
    }
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(|e| format!("Create {}: {e}", dir.display()))?;
    }
    // Place the temporary file beside the target to keep the rename on a single volume.
    let temp = path.with_file_name(format!(
        ".forge-app-{}-{}.tmp",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let write_error = |e: io::Error| format!("Write {}: {e}", path.display());
    let mut file = fs::File::create_new(&temp).map_err(write_error)?;
    let result = (|| {
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(write_error)?;
        drop(file);
        if read_existing(path)?.as_deref() != expected {
            return Err(conflict());
        }
        fs::rename(&temp, path).map_err(write_error)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map(|_| bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_file(label: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "forge-plan047-{}-{label}-{stamp}.json",
            std::process::id()
        ))
    }

    fn action(data: &mut AppDataStore, checkpoint: &mut AppDataCheckpoint, command: &str) {
        assert!(data.dispatch_action(command, &mut BTreeMap::new()));
        checkpoint.save_changes(data).unwrap();
    }

    #[test]
    fn plan047_ticks_coalesce_and_exit_flushes_partial_interval() {
        let path = test_file("exit");
        let (mut data, mut checkpoint) = AppDataCheckpoint::load(&path);
        checkpoint.flush(&data).unwrap();
        assert!(!path.exists());
        action(&mut data, &mut checkpoint, "@timer:start:pomodoro:1500");
        let start = fs::read(&path).unwrap();
        for _ in 0..60 {
            let (done, due) = checkpoint.tick(&mut data, 1.0 / 60.0);
            assert!(!due && done.is_empty());
        }
        assert_eq!(data.timer_mmss("pomodoro"), "24:59");
        assert_eq!(fs::read(&path).unwrap(), start);
        assert!(checkpoint.tick(&mut data, 4.0).1);
        checkpoint.flush(&data).unwrap();
        assert_eq!(
            AppDataStore::load_or_default(&path).timer_mmss("pomodoro"),
            "24:55"
        );
        assert!(!checkpoint.tick(&mut data, 0.25).1);
        checkpoint.flush(&data).unwrap();
        let on_exit = AppDataStore::load_or_default(&path);
        assert_eq!(on_exit.timers["pomodoro"].remaining_secs, 1494.75);
        assert!(on_exit.has_running_timers());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn plan047_long_frame_pause_and_finish_once() {
        let path = test_file("pause");
        let (mut data, mut checkpoint) = AppDataCheckpoint::load(&path);
        action(&mut data, &mut checkpoint, "@timer:start:pomodoro:7200");
        for invalid in [0.0, -1.0, f32::INFINITY, f32::NAN] {
            assert_eq!(checkpoint.tick(&mut data, invalid), (vec![], false));
        }
        assert!(checkpoint.tick(&mut data, 7198.5).1);
        checkpoint.flush(&data).unwrap();
        assert_eq!(data.timers["pomodoro"].remaining_secs, 1.5);
        assert!(!checkpoint.tick(&mut data, 0.25).1);
        action(&mut data, &mut checkpoint, "@timer:pause:pomodoro");
        assert_eq!(checkpoint.tick(&mut data, 10.0), (vec![], false));
        let paused = AppDataStore::load_or_default(&path);
        assert!(!paused.has_running_timers());
        assert_eq!(paused.timers["pomodoro"].remaining_secs, 1.25);
        action(&mut data, &mut checkpoint, "@timer:start:pomodoro");
        assert_eq!(
            checkpoint.tick(&mut data, 2.0),
            (vec!["pomodoro".into()], true)
        );
        checkpoint.flush(&data).unwrap();
        let done = AppDataStore::load_or_default(&path);
        assert_eq!(done.timers["pomodoro"].completed_count, 1);
        assert_eq!(done.kv["sessions_done"], "1");
        assert!(!done.has_running_timers());
        // Another session can now write to the file. Neither idle ticks nor exit may replace it.
        fs::write(&path, b"newer data").unwrap();
        assert_eq!(checkpoint.tick(&mut data, 3600.0), (vec![], false));
        checkpoint.flush(&data).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"newer data");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn plan047_app_startup_validates_data_before_seeding_or_saving() {
        let seed = test_file("seed");
        let path = test_file("copy");
        let (defaults, _) = AppDataCheckpoint::load_for_app(&path, Some(&seed)).unwrap();
        assert_eq!(defaults, AppDataStore::default());
        assert!(!path.exists());
        fs::write(&seed, b"invalid").unwrap();
        let error = AppDataCheckpoint::load_for_app(&path, Some(&seed)).unwrap_err();
        assert!(error.contains(&seed.display().to_string()));
        assert!(!path.exists());

        let bytes = br#"{"schema":"forge.app_data.v1","kv":{"search":"seed"}}"#;
        fs::write(&seed, bytes).unwrap();
        let (mut data, mut checkpoint) =
            AppDataCheckpoint::load_for_app(&path, Some(&seed)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        data.set_str("search", "local");
        checkpoint.save_changes(&data).unwrap();
        fs::write(&seed, b"bad seed").unwrap();
        let (local, _) = AppDataCheckpoint::load_for_app(&path, Some(&seed)).unwrap();
        assert_eq!(local, data);
        let newer = br#"{"schema":"forge.app_data.v2"}"#;
        fs::write(&path, newer).unwrap();
        let error = AppDataCheckpoint::load_for_app(&path, Some(&seed)).unwrap_err();
        assert!(error.contains(&path.display().to_string()));
        assert_eq!(fs::read(&path).unwrap(), newer);
        fs::remove_file(path).unwrap();
        fs::remove_file(seed).unwrap();
    }

    #[test]
    fn plan047_stale_or_invalid_data_cannot_be_overwritten_on_exit() {
        let path = test_file("conflict");
        let (mut data, mut checkpoint) = AppDataCheckpoint::load(&path);
        action(&mut data, &mut checkpoint, "@timer:start:pomodoro:120");
        checkpoint.tick(&mut data, 1.0);
        let (mut newer, mut external) = AppDataCheckpoint::load(&path);
        newer.set_str("search", "saved in another window");
        external.save_changes(&newer).unwrap();
        assert!(checkpoint.flush(&data).is_err());
        assert_eq!(AppDataStore::load_or_default(&path), newer);
        fs::write(&path, b"invalid").unwrap();
        let (fallback, mut invalid) = AppDataCheckpoint::load(&path);
        assert!(invalid.save_changes(&fallback).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"invalid");
        fs::remove_file(path).unwrap();
    }
}
