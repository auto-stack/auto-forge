//! Structured App data persistence (`app_data.json`), dynamic lists, conditional
//! evaluation, and interactive App action dispatch (`PLAN-034`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const APP_DATA_SCHEMA: &str = "forge.app_data.v1";
pub const DEFAULT_APP_DATA_REL: &str = "app_data.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppListItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub tag: String,
}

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

pub const APP_TAG_CYCLE: &[&str] = &["Focus", "Work", "Study", "Personal", "UI", "App"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppDataStore {
    pub schema: String,
    #[serde(default)]
    pub kv: BTreeMap<String, String>,
    #[serde(default)]
    pub lists: BTreeMap<String, Vec<AppListItem>>,
    #[serde(default)]
    pub timers: BTreeMap<String, AppTimerState>,
}

impl Default for AppDataStore {
    fn default() -> Self {
        let mut kv = BTreeMap::new();
        kv.insert("active_page".to_string(), "tasks".to_string());
        kv.insert("filter".to_string(), "All".to_string());
        kv.insert("tag_filter".to_string(), "All".to_string());
        kv.insert("new_tag".to_string(), "Focus".to_string());
        kv.insert("search".to_string(), String::new());
        kv.insert("sessions_done".to_string(), "0".to_string());
        kv.insert("compact_mode".to_string(), "false".to_string());
        kv.insert("notify_enabled".to_string(), "true".to_string());
        kv.insert("font_scale".to_string(), "16".to_string());

        let mut lists = BTreeMap::new();
        lists.insert(
            "todos".to_string(),
            vec![
                AppListItem {
                    id: "1".to_string(),
                    title: "Design AutoUI theme tokens".to_string(),
                    done: true,
                    tag: "UI".to_string(),
                },
                AppListItem {
                    id: "2".to_string(),
                    title: "Wire dynamic scrollable list".to_string(),
                    done: false,
                    tag: "App".to_string(),
                },
            ],
        );

        let mut timers = BTreeMap::new();
        timers.insert("pomodoro".to_string(), AppTimerState::default());

        Self {
            schema: APP_DATA_SCHEMA.to_string(),
            kv,
            lists,
            timers,
        }
    }
}

impl AppDataStore {
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::default();
        };
        serde_json::from_slice::<Self>(&bytes)
            .ok()
            .filter(|d| d.schema == APP_DATA_SCHEMA)
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| format!("create app_data dir: {e}"))?;
            }
        }
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize app_data: {e}"))?;
        fs::write(path, json).map_err(|e| format!("write {}: {e}", path.display()))
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.kv.get(key).map(String::as_str)
    }

    pub fn set_str(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.kv.insert(key.into(), value.into());
    }

    pub fn get_bool(&self, key: &str, default_val: bool) -> bool {
        self.kv
            .get(key)
            .map(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "true" | "1" | "yes" | "on"
                )
            })
            .unwrap_or(default_val)
    }

    pub fn set_bool(&mut self, key: impl Into<String>, value: bool) {
        self.kv
            .insert(key.into(), if value { "true" } else { "false" }.to_string());
    }

    pub fn get_f32(&self, key: &str, default_val: f32) -> f32 {
        self.kv
            .get(key)
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(default_val)
    }

    pub fn set_f32(&mut self, key: impl Into<String>, value: f32) {
        let formatted = if (value.fract()).abs() < 0.05 {
            format!("{:.0}", value)
        } else {
            format!("{:.2}", value)
        };
        self.kv.insert(key.into(), formatted);
    }

    pub fn delete_key(&mut self, key: &str) -> bool {
        self.kv.remove(key).is_some()
    }

    pub fn list_items(&self, list_name: &str) -> &[AppListItem] {
        self.lists.get(list_name).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn add_list_item(&mut self, list_name: &str, title: &str, tag: &str) -> Option<String> {
        let clean = title.trim();
        if clean.is_empty() {
            return None;
        }
        let entries = self.lists.entry(list_name.to_string()).or_default();
        let next_num = entries
            .iter()
            .filter_map(|it| it.id.parse::<u64>().ok())
            .max()
            .unwrap_or(entries.len() as u64)
            + 1;
        let id = next_num.to_string();
        entries.push(AppListItem {
            id: id.clone(),
            title: clean.to_string(),
            done: false,
            tag: if tag.trim().is_empty() {
                "Task".to_string()
            } else {
                tag.trim().to_string()
            },
        });
        Some(id)
    }

    pub fn toggle_list_item(&mut self, list_name: &str, id: &str) -> bool {
        let Some(entries) = self.lists.get_mut(list_name) else {
            return false;
        };
        if let Some(item) = entries.iter_mut().find(|it| it.id == id) {
            item.done = !item.done;
            true
        } else {
            false
        }
    }

    pub fn delete_list_item(&mut self, list_name: &str, id: &str) -> bool {
        let Some(entries) = self.lists.get_mut(list_name) else {
            return false;
        };
        let before = entries.len();
        entries.retain(|it| it.id != id);
        entries.len() < before
    }

    pub fn clear_done(&mut self, list_name: &str) -> usize {
        let Some(entries) = self.lists.get_mut(list_name) else {
            return 0;
        };
        let before = entries.len();
        entries.retain(|it| !it.done);
        before - entries.len()
    }

    pub fn completion_counts(&self, list_name: &str) -> (usize, usize) {
        let items = self.list_items(list_name);
        let done = items.iter().filter(|it| it.done).count();
        (done, items.len())
    }

    pub fn completion_ratio(&self, list_name: &str) -> f32 {
        let (done, total) = self.completion_counts(list_name);
        if total == 0 {
            0.0
        } else {
            done as f32 / total as f32
        }
    }

    pub fn filtered_list_items(&self, list_name: &str) -> Vec<&AppListItem> {
        let filter = self
            .kv
            .get("filter")
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| "all".to_string());
        let tag_filter = self
            .kv
            .get("tag_filter")
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "all".to_string());
        let search = self
            .kv
            .get("search")
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        self.list_items(list_name)
            .iter()
            .filter(|it| match filter.as_str() {
                "active" => !it.done,
                "done" => it.done,
                _ => true,
            })
            .filter(|it| {
                tag_filter.is_empty()
                    || tag_filter == "all"
                    || it.tag.eq_ignore_ascii_case(&tag_filter)
            })
            .filter(|it| {
                search.is_empty()
                    || it.title.to_ascii_lowercase().contains(&search)
                    || it.tag.to_ascii_lowercase().contains(&search)
            })
            .collect()
    }

    pub fn cycle_list_item_tag(&mut self, list_name: &str, id: &str) -> bool {
        let Some(entries) = self.lists.get_mut(list_name) else {
            return false;
        };
        if let Some(item) = entries.iter_mut().find(|it| it.id == id) {
            let cur_idx = APP_TAG_CYCLE
                .iter()
                .position(|t| t.eq_ignore_ascii_case(&item.tag));
            let next_idx = cur_idx.map(|i| (i + 1) % APP_TAG_CYCLE.len()).unwrap_or(0);
            item.tag = APP_TAG_CYCLE[next_idx].to_string();
            true
        } else {
            false
        }
    }

    pub fn has_running_timers(&self) -> bool {
        self.timers.values().any(|t| t.running)
    }

    pub fn tick_timers(&mut self, dt: f32) -> Vec<String> {
        let step = if dt.is_finite() && dt > 0.0 {
            dt.min(3600.0)
        } else {
            0.0
        };
        if step <= 0.0 {
            return Vec::new();
        }
        let mut completed = Vec::new();
        for (id, t) in &mut self.timers {
            if !t.running {
                continue;
            }
            t.remaining_secs = (t.remaining_secs - step).max(0.0);
            if t.remaining_secs <= 0.001 {
                t.running = false;
                t.remaining_secs = t.duration_secs.max(1.0);
                t.completed_count += 1;
                completed.push(id.clone());
            }
        }
        if !completed.is_empty() {
            let cur = self
                .kv
                .get("sessions_done")
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(0);
            self.kv.insert(
                "sessions_done".to_string(),
                (cur + completed.len() as i64).to_string(),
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
        let dur = t.duration_secs.max(1.0);
        (1.0 - (t.remaining_secs / dur)).clamp(0.0, 1.0)
    }

    /// Evaluates simple widget conditional expressions such as `compact_mode == true`,
    /// `active_page == tasks`, `!notify_enabled`, or bare truthy key `compact_mode`.
    pub fn eval_condition(&self, cond: &str, states: &BTreeMap<String, String>) -> bool {
        let expr = cond.trim();
        if expr.is_empty() {
            return true;
        }
        let lookup = |k: &str| -> String {
            let clean = k.trim().trim_start_matches("kv.").trim_start_matches('.');
            self.kv
                .get(clean)
                .or_else(|| states.get(clean))
                .cloned()
                .unwrap_or_default()
        };
        if let Some((lhs, rhs)) = expr.split_once("==") {
            let lv = lookup(lhs);
            let rv = rhs.trim().trim_matches('"').trim_matches('\'');
            return lv.eq_ignore_ascii_case(rv);
        }
        if let Some((lhs, rhs)) = expr.split_once("!=") {
            let lv = lookup(lhs);
            let rv = rhs.trim().trim_matches('"').trim_matches('\'');
            return !lv.eq_ignore_ascii_case(rv);
        }
        if let Some(rest) = expr.strip_prefix('!') {
            let lv = lookup(rest);
            return matches!(
                lv.trim().to_ascii_lowercase().as_str(),
                "" | "false" | "0" | "no" | "off"
            );
        }
        let lv = lookup(expr);
        !matches!(
            lv.trim().to_ascii_lowercase().as_str(),
            "" | "false" | "0" | "no" | "off"
        )
    }

    /// Replaces `${kv.key}`, `#{kv.key}`, and `${@list.*}` / `#{list.*}` (`done`, `total`, `pct`) tokens.
    pub fn interpolate_template(&self, input: &str) -> String {
        let mut out = input.to_string();
        for (k, v) in &self.kv {
            for pat in [format!("${{kv.{k}}}"), format!("#{{kv.{k}}}")] {
                if out.contains(&pat) {
                    out = out.replace(&pat, v);
                }
            }
        }
        for (list_name, items) in &self.lists {
            let done = items.iter().filter(|it| it.done).count();
            let total = items.len();
            let pct = ((done * 100) + total / 2).checked_div(total).unwrap_or(0);
            for prefix in ["${@", "#{", "${"] {
                out = out
                    .replace(&format!("{prefix}{list_name}.done}}"), &done.to_string())
                    .replace(&format!("{prefix}{list_name}.total}}"), &total.to_string())
                    .replace(&format!("{prefix}{list_name}.pct}}"), &format!("{pct}%"));
            }
        }
        for (timer_id, timer) in &self.timers {
            let mmss = self.timer_mmss(timer_id);
            let state = if timer.running { "Running" } else { "Paused" };
            let pct = (self.timer_ratio(timer_id) * 100.0).round() as u32;
            let ratio_str = format!("{:.2}", self.timer_ratio(timer_id));
            let completed = timer.completed_count.to_string();
            for prefix in ["#{", "${"] {
                out = out
                    .replace(&format!("{prefix}timer.{timer_id}.mmss}}"), &mmss)
                    .replace(&format!("{prefix}timer.{timer_id}.state}}"), state)
                    .replace(&format!("{prefix}timer.{timer_id}.completed}}"), &completed)
                    .replace(
                        &format!("{prefix}timer.{timer_id}.pct}}"),
                        &format!("{pct}%"),
                    )
                    .replace(&format!("{prefix}timer.{timer_id}.ratio}}"), &ratio_str);
            }
        }
        out
    }

    /// Dispatches declarative `@...` UI actions across Studio and cold `forge-player`.
    pub fn dispatch_action(&mut self, action: &str, drafts: &mut BTreeMap<String, String>) -> bool {
        let act = action.trim();
        if let Some(page) = act.strip_prefix("@page:") {
            self.set_str("active_page", page.trim());
            return true;
        }
        if let Some(rest) = act.strip_prefix("@list:add:") {
            // Format: `@list:add:<list_name>:<input_field_or_literal_title>[:<tag_kv>]`
            let mut parts = rest.splitn(3, ':');
            let list_name = parts.next().unwrap_or("todos");
            let source = parts.next().unwrap_or("new_task");
            let tag_source = parts.next();
            let title = drafts
                .get(source)
                .cloned()
                .or_else(|| self.kv.get(source).cloned())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    if let Some(lit) = source.strip_prefix('=') {
                        lit.to_string()
                    } else {
                        String::new()
                    }
                });
            let tag = tag_source
                .and_then(|ts| {
                    drafts
                        .get(ts)
                        .cloned()
                        .or_else(|| self.kv.get(ts).cloned())
                        .or_else(|| {
                            ts.strip_prefix('=')
                                .map(str::to_string)
                                .or_else(|| (!ts.trim().is_empty()).then(|| ts.trim().to_string()))
                        })
                })
                .filter(|t| !t.trim().is_empty() && !t.eq_ignore_ascii_case("all"))
                .unwrap_or_else(|| "Task".to_string());
            if self.add_list_item(list_name, &title, &tag).is_some() {
                drafts.insert(source.to_string(), String::new());
                self.set_str(source, "");
                return true;
            }
            return false;
        }
        if let Some(rest) = act.strip_prefix("@list:cycle_tag:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            if parts.len() == 2 {
                return self.cycle_list_item_tag(parts[0], parts[1]);
            }
            return false;
        }
        if let Some(rest) = act.strip_prefix("@timer:start:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            let id = parts.first().copied().unwrap_or("pomodoro").trim();
            let custom_secs = parts
                .get(1)
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v > 0.0);
            let entry = self.timers.entry(id.to_string()).or_default();
            if let Some(secs) = custom_secs {
                if !entry.running
                    && ((entry.duration_secs - secs).abs() > 0.1
                        || entry.remaining_secs <= 0.001
                        || (entry.remaining_secs - entry.duration_secs).abs() < 0.1)
                {
                    entry.duration_secs = secs;
                    entry.remaining_secs = secs;
                }
            }
            if entry.remaining_secs <= 0.001 {
                entry.remaining_secs = entry.duration_secs.max(1.0);
            }
            entry.running = true;
            return true;
        }
        if let Some(id) = act.strip_prefix("@timer:pause:") {
            if let Some(t) = self.timers.get_mut(id.trim()) {
                t.running = false;
                return true;
            }
            return false;
        }
        if let Some(rest) = act.strip_prefix("@timer:reset:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            let id = parts.first().copied().unwrap_or("pomodoro").trim();
            let custom_secs = parts
                .get(1)
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v > 0.0);
            let entry = self.timers.entry(id.to_string()).or_default();
            if let Some(secs) = custom_secs {
                entry.duration_secs = secs;
            }
            entry.running = false;
            entry.remaining_secs = entry.duration_secs.max(1.0);
            return true;
        }
        if let Some(rest) = act.strip_prefix("@kv:inc:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            if parts.len() == 2 {
                let key = parts[0].trim();
                let delta = parts[1].trim().parse::<i64>().unwrap_or(1);
                let cur = self
                    .kv
                    .get(key)
                    .and_then(|v| v.trim().parse::<i64>().ok())
                    .unwrap_or(0);
                self.set_str(key, (cur + delta).to_string());
                return true;
            }
            return false;
        }
        if let Some(rest) = act.strip_prefix("@list:toggle:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            if parts.len() == 2 {
                return self.toggle_list_item(parts[0], parts[1]);
            }
            return false;
        }
        if let Some(rest) = act.strip_prefix("@list:delete:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            if parts.len() == 2 {
                return self.delete_list_item(parts[0], parts[1]);
            }
            return false;
        }
        if let Some(list_name) = act.strip_prefix("@list:clear_done:") {
            return self.clear_done(list_name.trim()) > 0;
        }
        if let Some(rest) = act.strip_prefix("@kv:set:") {
            if let Some((k, v)) = rest.split_once('=') {
                self.set_str(k.trim(), v.trim());
                return true;
            }
            return false;
        }
        if let Some(k) = act.strip_prefix("@kv:toggle:") {
            let cur = self.get_bool(k.trim(), false);
            self.set_bool(k.trim(), !cur);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_json_path(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("autoforge_plan034_{tag}_{nanos}.json"))
    }

    #[test]
    fn kv_list_crud_persist_and_reload_roundtrip() {
        let path = tmp_json_path("roundtrip");
        let mut store = AppDataStore::default();
        store.set_str("filter", "Active");
        store.set_bool("compact_mode", true);
        store.set_f32("font_scale", 20.0);

        let mut drafts = BTreeMap::new();
        drafts.insert("new_task".to_string(), "Ship App persistence".to_string());
        assert!(store.dispatch_action("@list:add:todos:new_task", &mut drafts));
        assert_eq!(store.list_items("todos").len(), 3);
        assert!(store.dispatch_action("@list:toggle:todos:3", &mut drafts));
        assert!(store.dispatch_action("@page:settings", &mut drafts));
        store.save(&path).expect("save app_data.json");

        let reloaded = AppDataStore::load_or_default(&path);
        assert_eq!(reloaded.get_str("active_page"), Some("settings"));
        assert!(reloaded.get_bool("compact_mode", false));
        assert!((reloaded.get_f32("font_scale", 14.0) - 20.0).abs() < 0.01);
        assert_eq!(reloaded.list_items("todos").len(), 3);
        assert!(reloaded.list_items("todos")[2].done);
        assert_eq!(reloaded.completion_counts("todos"), (2, 3));

        let empty = BTreeMap::new();
        assert!(reloaded.eval_condition("compact_mode == true", &empty));
        assert!(!reloaded.eval_condition("compact_mode == false", &empty));
        assert_eq!(
            reloaded.interpolate_template("Done ${@todos.done}/${@todos.total}"),
            "Done 2/3"
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn timers_search_tag_cycle_and_kv_inc_work() {
        let mut store = AppDataStore::default();
        let mut drafts = BTreeMap::new();
        assert_eq!(store.timer_mmss("pomodoro"), "25:00");
        assert!(store.dispatch_action("@timer:start:pomodoro:120", &mut drafts));
        assert_eq!(store.timer_mmss("pomodoro"), "02:00");
        let done_none = store.tick_timers(30.0);
        assert!(done_none.is_empty());
        assert_eq!(store.timer_mmss("pomodoro"), "01:30");
        assert!((store.timer_ratio("pomodoro") - 0.25).abs() < 0.02);
        assert_eq!(
            store.interpolate_template("#{timer.pomodoro.mmss} #{timer.pomodoro.state}"),
            "01:30 Running"
        );
        assert!(store.dispatch_action("@timer:pause:pomodoro", &mut drafts));
        assert!(store.tick_timers(10.0).is_empty());
        assert!(store.dispatch_action("@timer:start:pomodoro", &mut drafts));
        let finished = store.tick_timers(95.0);
        assert_eq!(finished, vec!["pomodoro"]);
        assert_eq!(store.timers["pomodoro"].completed_count, 1);
        assert_eq!(store.get_str("sessions_done"), Some("1"));
        assert_eq!(store.timer_mmss("pomodoro"), "02:00");

        assert!(store.dispatch_action("@kv:inc:sessions_done:2", &mut drafts));
        assert_eq!(store.get_str("sessions_done"), Some("3"));

        drafts.insert("new_task".into(), "Deep work sprint".into());
        store.set_str("new_tag", "Focus");
        assert!(store.dispatch_action("@list:add:todos:new_task:new_tag", &mut drafts));
        assert_eq!(store.list_items("todos")[2].tag, "Focus");

        store.set_str("search", "sprint");
        assert_eq!(store.filtered_list_items("todos").len(), 1);
        store.set_str("search", "");
        store.set_str("tag_filter", "Focus");
        assert_eq!(store.filtered_list_items("todos").len(), 1);
        assert!(store.dispatch_action("@list:cycle_tag:todos:3", &mut drafts));
        assert_ne!(store.list_items("todos")[2].tag, "Focus");
        assert_eq!(store.filtered_list_items("todos").len(), 0);
    }
}
