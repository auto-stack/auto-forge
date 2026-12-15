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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppDataStore {
    pub schema: String,
    #[serde(default)]
    pub kv: BTreeMap<String, String>,
    #[serde(default)]
    pub lists: BTreeMap<String, Vec<AppListItem>>,
}

impl Default for AppDataStore {
    fn default() -> Self {
        let mut kv = BTreeMap::new();
        kv.insert("active_page".to_string(), "tasks".to_string());
        kv.insert("filter".to_string(), "All".to_string());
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

        Self {
            schema: APP_DATA_SCHEMA.to_string(),
            kv,
            lists,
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
        self.list_items(list_name)
            .iter()
            .filter(|it| match filter.as_str() {
                "active" => !it.done,
                "done" => it.done,
                _ => true,
            })
            .collect()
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
            // Format: `@list:add:<list_name>:<input_field_or_literal_title>`
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            let list_name = parts.first().copied().unwrap_or("todos");
            let source = parts.get(1).copied().unwrap_or("new_task");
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
            if self.add_list_item(list_name, &title, "Task").is_some() {
                drafts.insert(source.to_string(), String::new());
                self.set_str(source, "");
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
}
