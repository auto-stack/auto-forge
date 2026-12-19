//! Collapsible left Project Workbench drawer (`Files`, `Hierarchy`, `Diagnostics`,
//! `Assets`, `Memory`) for `StudioOverlayUi`, strictly hidden in `Play` mode and
//! excluding `.forge/` from source trees & exports.

use forge_agent::SecretString;
use forge_app::assets::{AssetImportRequest, AssetKind, AssetWorkbench};
use forge_app::mode::InteractionMode;
use forge_app::{ForgeAppError, ForgeAppSession, ProjectMemoryStore};
use forge_project::model::sha256_hex as sha256_bytes_hex;
use forge_project::{
    plan_cross_file_rename, Changeset, FileEdit, FileEditKind, ForgeProject, ProjectError,
    ProjectRevision, SourceEntryKind, SourceIndex, SourceKey,
};
use forge_runtime::live::{AssetCompletionOutcome, AssetGenerationManager, LiveAcceptOutcome};
use forge_runtime::{LanguagePort, ProjectProfileKind, VerifiedKind, VerifiedWidgetElement};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WorkbenchTab {
    #[default]
    Files,
    Hierarchy,
    Diagnostics,
    Assets,
    Memory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbenchFileEntry {
    pub rel_path: String,
    pub symbols: Vec<String>,
    pub preview_snippet: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbenchDiagnostic {
    pub rel_path: String,
    pub line: usize,
    pub col: usize,
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HierarchyNode {
    pub label: String,
    pub kind_tag: String,
    pub instance_name: String,
    pub rel_path: String,
    pub line: usize,
    pub source_key: Option<SourceKey>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbenchMemoryEntry {
    pub id: String,
    pub text: String,
    pub draft: String,
    pub confirmed_at_seq: u64,
}

#[derive(Clone, Debug)]
pub struct WorkbenchRenamePreview {
    pub old_name: String,
    pub new_name: String,
    pub target_module: String,
    pub affected_files: Vec<String>,
    pub reference_count: usize,
    pub changeset: Changeset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbenchAssetEntry {
    pub rel_path: String,
    pub byte_len: usize,
    pub sha256_prefix: String,
    pub live_generation: Option<u64>,
}

/// The overlay is cloned during layout. Share revision metadata, never asset bytes.
#[derive(Debug)]
struct ProjectSnapshot {
    root: PathBuf,
    load_generation: u64,
    revision: ProjectRevision,
    asset_count: usize,
    generations: BTreeMap<String, u64>,
}

/// A Studio tool may save design data before the next project transaction.
/// This display-only digest must never change the revision used for licensing.
#[derive(Clone, Debug)]
struct AssetWrite {
    load_generation: u64,
    seq: u64,
    base_digest: Option<String>,
    digest: String,
}

#[derive(Clone, Debug, Default)]
struct WorkbenchCache {
    snapshot: Option<Arc<ProjectSnapshot>>,
    writes: Arc<BTreeMap<String, AssetWrite>>,
    assets_dirty: bool,
    hierarchy_profile: Option<ProjectProfileKind>,
    #[cfg(test)]
    file_builds: usize,
    #[cfg(test)]
    asset_builds: usize,
    #[cfg(test)]
    asset_hashes: usize,
}

/// The editor may outlive several refreshes of the file list. Keep the
/// source identity that produced its buffer until the draft is resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EditorBase {
    root: PathBuf,
    rel_path: String,
    sha256: String,
}

impl EditorBase {
    fn capture(project: &ForgeProject, rel_path: &str) -> Option<Self> {
        Some(Self {
            root: project.roots.root.clone(),
            rel_path: rel_path.to_owned(),
            sha256: project.revision.files.get(rel_path)?.clone(),
        })
    }
}

/// Complete state of the collapsible left Workbench drawer.
#[derive(Clone, Debug)]
pub struct WorkbenchUiState {
    cache: WorkbenchCache,
    editor_base: Option<EditorBase>,
    pub open: bool,
    pub tab: WorkbenchTab,
    pub files: Vec<WorkbenchFileEntry>,
    pub selected_file_idx: usize,
    pub editor_rel_path: Option<String>,
    pub editor_buffer: String,
    pub editor_dirty: bool,
    pub editor_focus_line: Option<usize>,
    pub editor_status: String,
    pub editor_error: Option<String>,
    pub diagnostics: Vec<WorkbenchDiagnostic>,
    pub hierarchy_nodes: Vec<HierarchyNode>,
    pub selected_hierarchy_idx: Option<usize>,
    pub rename_module: String,
    pub rename_old: String,
    pub rename_new: String,
    pub rename_preview: Option<WorkbenchRenamePreview>,
    pub refactor_status: String,
    pub refactor_error: Option<String>,
    pub assets: Vec<WorkbenchAssetEntry>,
    pub tracked_generations: BTreeMap<String, u64>,
    pub asset_source_path: String,
    pub asset_kind: AssetKind,
    pub asset_rel_path: String,
    pub asset_license: String,
    pub last_imported_rel: Option<String>,
    pub asset_status: String,
    pub asset_error: Option<String>,
    pub memory_entries: Vec<WorkbenchMemoryEntry>,
    pub memory_new_draft: String,
    pub memory_status: String,
    pub memory_error: Option<String>,
}

impl Default for WorkbenchUiState {
    fn default() -> Self {
        Self {
            cache: WorkbenchCache::default(),
            editor_base: None,
            open: false,
            tab: WorkbenchTab::Files,
            files: Vec::new(),
            selected_file_idx: 0,
            editor_rel_path: None,
            editor_buffer: String::new(),
            editor_dirty: false,
            editor_focus_line: None,
            editor_status: String::new(),
            editor_error: None,
            diagnostics: Vec::new(),
            hierarchy_nodes: Vec::new(),
            selected_hierarchy_idx: None,
            rename_module: String::new(),
            rename_old: String::new(),
            rename_new: String::new(),
            rename_preview: None,
            refactor_status: String::new(),
            refactor_error: None,
            assets: Vec::new(),
            tracked_generations: BTreeMap::new(),
            asset_source_path: String::new(),
            asset_kind: AssetKind::Png,
            asset_rel_path: "assets/new_asset.png".to_string(),
            asset_license: "NOASSERTION".to_string(),
            last_imported_rel: None,
            asset_status: String::new(),
            asset_error: None,
            memory_entries: Vec::new(),
            memory_new_draft: String::new(),
            memory_status: String::new(),
            memory_error: None,
        }
    }
}

pub fn byte_offset_to_line_col(source: &str, byte_offset: usize) -> (usize, usize) {
    let clamped = byte_offset.min(source.len());
    let mut line = 1usize;
    let mut col = 1usize;
    for (idx, ch) in source.char_indices() {
        if idx >= clamped {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

fn collect_widget_hierarchy(
    el: &VerifiedWidgetElement,
    depth: usize,
    session: &ForgeAppSession,
    out: &mut Vec<HierarchyNode>,
) {
    let indent = "  ".repeat(depth);
    let label_part = el
        .label
        .as_deref()
        .or(el.onclick_msg.as_deref())
        .or(el.bind_field.as_deref())
        .unwrap_or(&el.tag);
    let project = &session.project;
    let key = session.live.ui_source_key(&el.member_path);
    let entry = key.as_ref().and_then(|k| project.source_index.get(k));
    let line = entry
        .and_then(|e| {
            project
                .source_files
                .get(&e.span.rel_path)
                .map(|src| byte_offset_to_line_col(src, e.span.start).0)
        })
        .unwrap_or(1);
    out.push(HierarchyNode {
        label: format!("{indent}{} ({})", label_part, el.tag),
        kind_tag: format!("UI/{}", el.tag),
        instance_name: label_part.to_string(),
        rel_path: entry.map(|e| e.span.rel_path.clone()).unwrap_or_default(),
        line,
        source_key: entry.map(|e| e.key.clone()),
    });
    for child in el.children.iter().chain(&el.else_children) {
        collect_widget_hierarchy(child, depth + 1, session, out);
    }
}

impl WorkbenchUiState {
    pub fn note_asset_write(&mut self, project: &ForgeProject, rel: &str, bytes: &[u8]) {
        let revision = &project.revision;
        #[cfg(test)]
        {
            self.cache.asset_hashes += 1;
        }
        let digest = sha256_bytes_hex(bytes);
        let writes = Arc::make_mut(&mut self.cache.writes);
        if revision.assets.get(rel) == Some(&digest) {
            writes.remove(rel);
        } else {
            writes.insert(
                rel.to_owned(),
                AssetWrite {
                    load_generation: project.load_generation,
                    seq: revision.seq,
                    base_digest: revision.assets.get(rel).cloned(),
                    digest,
                },
            );
        }
        self.cache.assets_dirty = true;
    }

    /// Synchronize visible project files (strictly excluding `.forge/`) and managed `assets/`.
    pub fn sync_from_project(&mut self, project: &ForgeProject) {
        let rev = &project.revision;
        let previous = self.cache.snapshot.as_deref();
        let same_project = previous.filter(|p| {
            p.root == project.roots.root
                && p.revision.project_id == rev.project_id
                && p.revision.schema_id == rev.schema_id
        });
        if previous.is_some() && same_project.is_none() {
            self.tracked_generations.clear();
            self.last_imported_rel = None;
        }
        // Reopening after an external edit can change digests without advancing seq.
        let same_files = same_project.is_some_and(|p| p.revision.files == rev.files);
        let same_seq = same_project.is_some_and(|p| p.revision.seq == rev.seq);
        let same_load = same_project.is_some_and(|p| p.load_generation == project.load_generation);
        let same_generations =
            same_project.is_some_and(|p| p.generations == self.tracked_generations);
        let same_assets = !self.cache.assets_dirty
            // A reload can restore the original bytes at the very same revision.
            && ((same_seq && same_load) || self.cache.writes.is_empty())
            && same_project.is_some_and(|p| {
                p.asset_count == project.asset_files.len() && p.revision.assets == rev.assets
            });
        if same_files && same_assets && same_seq && same_generations {
            return;
        }
        if !same_files {
            self.rebuild_files(project);
        } else if !same_seq && !self.editor_dirty {
            // Keep a clean editor synchronized across asset-only revisions.
            if let Some(source) = self
                .editor_rel_path
                .as_ref()
                .and_then(|rel| project.source_files.get(rel))
            {
                self.editor_buffer.clone_from(source);
            }
        }
        if !same_assets {
            self.rebuild_assets(project);
        } else if !same_generations {
            for row in &mut self.assets {
                row.live_generation = self.tracked_generations.get(&row.rel_path).copied();
            }
        }
        if !same_files || !same_seq {
            self.cache.hierarchy_profile = None;
        }
        self.cache.snapshot = Some(Arc::new(ProjectSnapshot {
            root: project.roots.root.clone(),
            load_generation: project.load_generation,
            revision: rev.clone(),
            asset_count: project.asset_files.len(),
            generations: self.tracked_generations.clone(),
        }));
    }

    fn rebuild_files(&mut self, project: &ForgeProject) {
        #[cfg(test)]
        {
            self.cache.file_builds += 1;
        }
        let mut symbols = BTreeMap::<&str, BTreeSet<&str>>::new();
        for entry in &project.source_index.entries {
            if !entry.key.decl.trim().is_empty()
                && !matches!(entry.kind, SourceEntryKind::Handler { .. })
            {
                symbols
                    .entry(&entry.span.rel_path)
                    .or_default()
                    .insert(&entry.key.decl);
            }
        }
        let mut files = Vec::new();
        for (rel, content) in &project.source_files {
            if rel.starts_with(".forge/") || rel.contains("/.forge/") {
                continue;
            }
            let preview_snippet = content.lines().take(8).collect::<Vec<_>>().join("\n");
            files.push(WorkbenchFileEntry {
                rel_path: rel.clone(),
                symbols: symbols
                    .remove(rel.as_str())
                    .unwrap_or_default()
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                preview_snippet,
            });
        }
        if files.is_empty() {
            self.selected_file_idx = 0;
            if !self.editor_dirty {
                self.editor_rel_path = None;
                self.editor_base = None;
                self.editor_buffer.clear();
            }
        } else {
            if let Some(cur_rel) = self.editor_rel_path.as_deref() {
                if let Some(pos) = files.iter().position(|f| f.rel_path == cur_rel) {
                    self.selected_file_idx = pos;
                } else {
                    self.selected_file_idx = 0;
                }
            } else if self.selected_file_idx >= files.len() {
                self.selected_file_idx = 0;
            }
            if !self.editor_dirty {
                let target_rel = files[self.selected_file_idx].rel_path.clone();
                self.load_editor_source(project, target_rel);
            }
        }
        self.files = files;
    }

    fn rebuild_assets(&mut self, project: &ForgeProject) {
        #[cfg(test)]
        {
            self.cache.asset_builds += 1;
        }
        let rev = &project.revision;
        let writes = Arc::make_mut(&mut self.cache.writes);
        writes.retain(|rel, w| {
            w.load_generation == project.load_generation
                && w.seq == rev.seq
                && w.base_digest.as_ref() == rev.assets.get(rel)
                && project.asset_files.contains_key(rel)
        });
        let mut assets = Vec::new();
        for (rel, bytes) in &project.asset_files {
            if rel.starts_with(".forge/") || rel.contains("/.forge/") {
                continue;
            }
            let digest = if let Some(write) = writes.get(rel) {
                &write.digest
            } else if let Some(digest) = rev.assets.get(rel) {
                digest
            } else {
                // An in-memory asset may predate the first revision containing it.
                #[cfg(test)]
                {
                    self.cache.asset_hashes += 1;
                }
                &writes
                    .entry(rel.clone())
                    .or_insert_with(|| AssetWrite {
                        load_generation: project.load_generation,
                        seq: rev.seq,
                        base_digest: None,
                        digest: sha256_bytes_hex(bytes),
                    })
                    .digest
            };
            let sha256_prefix = digest.chars().take(12).collect();
            assets.push(WorkbenchAssetEntry {
                rel_path: rel.clone(),
                byte_len: bytes.len(),
                sha256_prefix,
                live_generation: self.tracked_generations.get(rel).copied(),
            });
        }
        self.assets = assets;
        self.cache.assets_dirty = false;
    }

    /// Hidden drawers defer all work until opened. Explicit commands may still
    /// use `sync_from_project` or `sync_runtime_panels` unconditionally.
    pub fn sync_visible_panels(
        &mut self,
        session: &mut ForgeAppSession,
        memory: Option<&ProjectMemoryStore>,
    ) -> bool {
        if !self.open || session.dispatcher.mode == InteractionMode::Play {
            self.cache.hierarchy_profile = None;
            return false;
        }
        self.sync_from_project(&session.project);
        if self.cache.hierarchy_profile == Some(session.live.profile) {
            self.sync_hierarchy_selection(session);
        } else {
            self.sync_hierarchy(session);
            self.cache.hierarchy_profile = Some(session.live.profile);
        }
        self.sync_memory(memory);
        true
    }

    pub fn sync_runtime_panels(
        &mut self,
        session: &mut ForgeAppSession,
        memory: Option<&ProjectMemoryStore>,
    ) {
        self.sync_from_project(&session.project);
        self.sync_hierarchy(session);
        self.sync_memory(memory);
    }

    pub fn sync_hierarchy(&mut self, session: &mut ForgeAppSession) {
        let mut nodes = Vec::new();
        let mut seen_instances = BTreeSet::new();

        for entry in &session.project.source_index.entries {
            if entry.span.rel_path.starts_with(".forge/") {
                continue;
            }
            if let SourceEntryKind::SceneInstance { kind, .. } = &entry.kind {
                let inst_name = entry
                    .key
                    .instance_path
                    .last()
                    .cloned()
                    .unwrap_or_else(|| entry.key.decl.clone());
                if seen_instances.insert(inst_name.clone()) {
                    let line = session
                        .project
                        .source_files
                        .get(&entry.span.rel_path)
                        .map(|src| byte_offset_to_line_col(src, entry.span.start).0)
                        .unwrap_or(1);
                    nodes.push(HierarchyNode {
                        label: format!("{inst_name} ({kind})"),
                        kind_tag: kind.clone(),
                        instance_name: inst_name,
                        rel_path: entry.span.rel_path.clone(),
                        line,
                        source_key: Some(entry.key.clone()),
                    });
                }
            }
        }

        if nodes.is_empty() {
            match session.live.profile {
                ProjectProfileKind::UiWidget => {
                    for root in session.live.view_tree() {
                        collect_widget_hierarchy(root, 0, session, &mut nodes);
                    }
                    // Model fields have no canvas bounds. Authors can select
                    // them explicitly in the source hierarchy instead.
                    for entry in &session.project.source_index.entries {
                        let SourceEntryKind::ModelField { ty, .. } = &entry.kind else {
                            continue;
                        };
                        let Some(name) = entry.key.member_path.last() else {
                            continue;
                        };
                        let line = session
                            .project
                            .source_files
                            .get(&entry.span.rel_path)
                            .map(|src| byte_offset_to_line_col(src, entry.span.start).0)
                            .unwrap_or(1);
                        nodes.push(HierarchyNode {
                            label: format!("{}.{} ({ty})", entry.key.decl, name),
                            kind_tag: "UI/model".into(),
                            instance_name: name.clone(),
                            rel_path: entry.span.rel_path.clone(),
                            line,
                            source_key: Some(entry.key.clone()),
                        });
                    }
                }
                ProjectProfileKind::Scene2D => {
                    if let Ok(obs) = session.live.observe() {
                        for s in &obs.scene_shapes {
                            nodes.push(HierarchyNode {
                                label: format!("{} ({})", s.instance_name, s.kind),
                                kind_tag: s.kind.clone(),
                                instance_name: s.instance_name.clone(),
                                rel_path: "src/main.at".to_string(),
                                line: 1,
                                source_key: None,
                            });
                        }
                    }
                }
                ProjectProfileKind::View3d => {
                    if let Ok(verified) =
                        LanguagePort::verify_project(&session.project.source_files)
                    {
                        if let VerifiedKind::View3d { observed, .. } = verified.kind {
                            for light in &observed.directionals {
                                let name = light.name.clone();
                                nodes.push(HierarchyNode {
                                    label: format!("{name} (dir light)"),
                                    kind_tag: "directionalLight".to_string(),
                                    instance_name: name,
                                    rel_path: "src/main.at".to_string(),
                                    line: 1,
                                    source_key: None,
                                });
                            }
                            for light in &observed.points {
                                let name = light.name.clone();
                                nodes.push(HierarchyNode {
                                    label: format!("{name} (point light)"),
                                    kind_tag: "pointLight".to_string(),
                                    instance_name: name,
                                    rel_path: "src/main.at".to_string(),
                                    line: 1,
                                    source_key: None,
                                });
                            }
                            if let Some(proc_scene) = &observed.procedural {
                                for prim in &proc_scene.primitives {
                                    let name = prim.name.clone();
                                    nodes.push(HierarchyNode {
                                        label: format!("{name} ({})", prim.spec.kind),
                                        kind_tag: prim.spec.kind.clone(),
                                        instance_name: name,
                                        rel_path: "src/main.at".to_string(),
                                        line: 1,
                                        source_key: None,
                                    });
                                }
                                for inst in &proc_scene.instanced {
                                    let name = inst.name.clone();
                                    nodes.push(HierarchyNode {
                                        label: format!("{name} (instanced {})", inst.spec.kind),
                                        kind_tag: inst.spec.kind.clone(),
                                        instance_name: name,
                                        rel_path: "src/main.at".to_string(),
                                        line: 1,
                                        source_key: None,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        self.hierarchy_nodes = nodes;
        self.sync_hierarchy_selection(session);
    }

    fn sync_hierarchy_selection(&mut self, session: &ForgeAppSession) {
        let nodes = &self.hierarchy_nodes;
        self.selected_hierarchy_idx = session.selection.as_ref().and_then(|selection| {
            if let Some(key) = &selection.source_key {
                if let Some(idx) = nodes
                    .iter()
                    .position(|node| node.source_key.as_ref() == Some(key))
                {
                    return Some(idx);
                }
            }
            if session.live.profile == ProjectProfileKind::UiWidget {
                return None;
            }
            let name = selection.instance_path.last()?;
            nodes.iter().position(|node| node.instance_name == *name)
        });
    }

    pub fn sync_memory(&mut self, memory: Option<&ProjectMemoryStore>) {
        let Some(store) = memory else {
            self.memory_entries.clear();
            return;
        };
        if self.memory_entries.len() == store.list().len()
            && self
                .memory_entries
                .iter()
                .zip(store.list())
                .all(|(row, p)| {
                    row.id == p.id
                        && row.text == p.text
                        && row.confirmed_at_seq == p.confirmed_at_seq
                })
        {
            return;
        }
        let prev_drafts: BTreeMap<String, String> = self
            .memory_entries
            .iter()
            .map(|e| (e.id.clone(), e.draft.clone()))
            .collect();
        self.memory_entries = store
            .list()
            .iter()
            .map(|p| WorkbenchMemoryEntry {
                id: p.id.clone(),
                text: p.text.clone(),
                draft: prev_drafts
                    .get(&p.id)
                    .cloned()
                    .unwrap_or_else(|| p.text.clone()),
                confirmed_at_seq: p.confirmed_at_seq,
            })
            .collect();
    }

    fn load_editor_source(&mut self, project: &ForgeProject, rel_path: String) {
        self.editor_base = EditorBase::capture(project, &rel_path);
        self.editor_buffer = project
            .source_files
            .get(&rel_path)
            .cloned()
            .unwrap_or_default();
        self.editor_rel_path = Some(rel_path);
        self.editor_dirty = false;
    }

    pub fn select_file(&mut self, project: &ForgeProject, idx: usize) {
        self.sync_from_project(project);
        if self.editor_dirty {
            self.editor_status = "Save or revert the current draft before switching files.".into();
            return;
        }
        let Some(entry) = self.files.get(idx) else {
            return;
        };
        self.selected_file_idx = idx;
        self.load_editor_source(project, entry.rel_path.clone());
        self.editor_focus_line = None;
        self.editor_error = None;
    }

    pub fn set_editor_buffer(&mut self, content: String) {
        self.editor_buffer = content;
        self.editor_dirty = true;
    }

    pub fn revert_editor(&mut self, project: &ForgeProject) {
        if let Some(rel) = self.editor_rel_path.clone() {
            self.load_editor_source(project, rel);
        }
        self.editor_dirty = false;
        self.editor_error = None;
        self.editor_focus_line = None;
        self.editor_status = "Reverted unsaved source edits.".to_string();
    }

    pub fn save_source_editor(
        &mut self,
        session: &mut ForgeAppSession,
    ) -> Result<bool, ForgeAppError> {
        if session.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        if !self.editor_dirty {
            return Ok(false);
        }
        // A scripted edit can precede the first layout of the drawer.
        if self.editor_rel_path.is_none() && self.cache.snapshot.is_none() {
            self.sync_from_project(&session.project);
            self.editor_rel_path = self
                .files
                .get(self.selected_file_idx)
                .map(|file| file.rel_path.clone());
            self.editor_base = self
                .editor_rel_path
                .as_deref()
                .and_then(|rel| EditorBase::capture(&session.project, rel));
        }
        let Some(rel_path) = self.editor_rel_path.clone() else {
            self.editor_error = Some("No source file selected.".to_string());
            return Ok(false);
        };
        if rel_path.starts_with(".forge/") || rel_path.contains("/.forge/") {
            return Err(ForgeAppError::Project(ProjectError::PathUnauthorized {
                path: rel_path,
                reason: ".forge metadata files are never editable as source".into(),
            }));
        }
        let Some(base) = self.editor_base.as_ref().filter(|base| {
            base.root == session.project.roots.root
                && base.rel_path == rel_path
                && session.project.revision.files.get(&rel_path) == Some(&base.sha256)
        }) else {
            self.editor_status.clear();
            self.editor_error = Some(format!(
                "{rel_path} changed since editing began. Your draft is preserved. Copy it before reverting to the current source."
            ));
            return Ok(false);
        };

        let mut candidate_files = session.project.source_files.clone();
        candidate_files.insert(rel_path.clone(), self.editor_buffer.clone());

        // Pre-validate syntax & full runtime compile BEFORE mutating disk or live preview.
        if let Err(err) = SourceIndex::build(
            &session.project.revision.project_id,
            session.project.revision.seq + 1,
            &candidate_files,
        ) {
            match &err {
                ProjectError::SourceParseError {
                    rel_path: err_rel,
                    start,
                    message,
                    ..
                } => {
                    let src = candidate_files
                        .get(err_rel)
                        .map(String::as_str)
                        .unwrap_or("");
                    let (line, col) = byte_offset_to_line_col(src, *start);
                    self.diagnostics = vec![WorkbenchDiagnostic {
                        rel_path: err_rel.clone(),
                        line,
                        col,
                        code: "source.parse".to_string(),
                        message: message.clone(),
                    }];
                    self.editor_error = Some(format!("{err_rel}:{line}:{col}: {message}"));
                }
                other => {
                    self.diagnostics = vec![WorkbenchDiagnostic {
                        rel_path: rel_path.clone(),
                        line: 1,
                        col: 1,
                        code: "source.index".to_string(),
                        message: other.to_string(),
                    }];
                    self.editor_error = Some(other.to_string());
                }
            }
            self.editor_status = "Save blocked: syntax errors recorded in Diagnostics.".into();
            return Ok(false);
        }

        if let Err(diags) = LanguagePort::verify_project(&candidate_files) {
            if !diags.is_empty() {
                self.diagnostics = diags
                    .iter()
                    .map(|d| {
                        let src = candidate_files
                            .get(&d.rel_path)
                            .map(String::as_str)
                            .unwrap_or("");
                        let (line, col) = byte_offset_to_line_col(src, d.start);
                        WorkbenchDiagnostic {
                            rel_path: d.rel_path.clone(),
                            line,
                            col,
                            code: d.code.clone(),
                            message: d.message.clone(),
                        }
                    })
                    .collect();
                if let Some(first) = self.diagnostics.first() {
                    self.editor_error = Some(format!(
                        "{}:{}:{}: {}",
                        first.rel_path, first.line, first.col, first.message
                    ));
                }
                self.editor_status = format!(
                    "Save blocked: {} diagnostic(s) recorded.",
                    self.diagnostics.len()
                );
                return Ok(false);
            }
        }

        let new_bytes = self.editor_buffer.as_bytes().to_vec();
        let cs = Changeset {
            base_revision: session.project.revision.clone(),
            edits: vec![FileEdit {
                rel_path: rel_path.clone(),
                kind: FileEditKind::Modify,
                new_bytes,
                expected_base_sha: Some(base.sha256.clone()),
            }],
            assets: Vec::new(),
            description: format!("Manual source edit `{rel_path}`"),
            commit_token: format!("wb-src-r{}-{}", session.project.revision.seq, rel_path),
        };
        if session.live_edit.is_some() {
            match session.apply_changeset_live(cs, None)? {
                LiveAcceptOutcome::Swapped { .. } => {}
                LiveAcceptOutcome::NeedsResetConfirmation { reset_scope, .. } => {
                    self.editor_status = format!(
                        "Confirm reset of {} or keep editing.",
                        reset_scope.join(", ")
                    );
                    return Ok(false);
                }
            }
        } else {
            let _ = session.project.apply_changeset(&cs, None)?;
            session.restart_live_session_public()?;
        }
        let seq = session.project.revision.seq;
        self.diagnostics.clear();
        self.editor_dirty = false;
        self.editor_error = None;
        self.editor_focus_line = None;
        self.editor_status = format!("Saved `{rel_path}` and reloaded live (r{seq}).");
        self.sync_from_project(&session.project);
        Ok(true)
    }

    pub fn jump_to_diagnostic(&mut self, project: &ForgeProject, idx: usize) -> Option<usize> {
        let diag = self.diagnostics.get(idx)?.clone();
        if self.editor_dirty && self.editor_rel_path.as_deref() != Some(&diag.rel_path) {
            self.editor_status = "Save or revert the current draft before switching files.".into();
            return None;
        }
        self.tab = WorkbenchTab::Files;
        self.open = true;
        if let Some(pos) = self.files.iter().position(|f| f.rel_path == diag.rel_path) {
            self.selected_file_idx = pos;
        }
        let same_unsaved_file =
            self.editor_dirty && self.editor_rel_path.as_deref() == Some(diag.rel_path.as_str());
        if !same_unsaved_file {
            self.load_editor_source(project, diag.rel_path.clone());
        }
        self.editor_focus_line = Some(diag.line.max(1));
        self.editor_status = format!(
            "Jumped to {}:{}:{} ({})",
            diag.rel_path, diag.line, diag.col, diag.code
        );
        self.editor_focus_line
    }

    pub fn add_memory(
        &mut self,
        session: &ForgeAppSession,
        memory_store: &mut Option<ProjectMemoryStore>,
    ) {
        self.memory_error = None;
        let text = self.memory_new_draft.trim().to_string();
        if text.is_empty() {
            self.memory_error = Some("Enter a preference before adding.".to_string());
            return;
        }
        if memory_store.is_none() {
            match ProjectMemoryStore::open(&session.project) {
                Ok(store) => *memory_store = Some(store),
                Err(e) => {
                    self.memory_error = Some(e.to_string());
                    return;
                }
            }
        }
        if let Some(store) = memory_store.as_mut() {
            let keys: Vec<SourceKey> = session
                .selection
                .as_ref()
                .and_then(|s| s.source_key.clone())
                .into_iter()
                .collect();
            let empty_secrets: [SecretString; 0] = [];
            match store.confirm(&session.project, &text, keys, &empty_secrets) {
                Ok(entry) => {
                    self.memory_new_draft.clear();
                    self.memory_status = format!("Added memory `{}`.", entry.id);
                    self.sync_memory(Some(store));
                }
                Err(e) => {
                    self.memory_error = Some(e.to_string());
                }
            }
        }
    }

    pub fn save_memory_entry(
        &mut self,
        idx: usize,
        session: &ForgeAppSession,
        memory_store: &mut Option<ProjectMemoryStore>,
    ) {
        self.memory_error = None;
        let Some(item) = self.memory_entries.get(idx).cloned() else {
            return;
        };
        let Some(store) = memory_store.as_mut() else {
            self.memory_error = Some("No memory store open.".to_string());
            return;
        };
        let empty_secrets: [SecretString; 0] = [];
        match store.correct(&session.project, &item.id, &item.draft, &empty_secrets) {
            Ok(updated) => {
                self.memory_status = format!("Updated memory `{}`.", updated.id);
                self.sync_memory(Some(store));
            }
            Err(e) => {
                self.memory_error = Some(e.to_string());
            }
        }
    }

    pub fn delete_memory_entry(
        &mut self,
        idx: usize,
        memory_store: &mut Option<ProjectMemoryStore>,
    ) {
        self.memory_error = None;
        let Some(item) = self.memory_entries.get(idx).cloned() else {
            return;
        };
        let Some(store) = memory_store.as_mut() else {
            return;
        };
        match store.delete(&item.id) {
            Ok(true) => {
                self.memory_status = format!("Deleted memory `{}`.", item.id);
                self.sync_memory(Some(store));
            }
            Ok(false) => {
                self.memory_error = Some(format!("Memory `{}` not found.", item.id));
            }
            Err(e) => {
                self.memory_error = Some(e.to_string());
            }
        }
    }

    pub fn preview_rename(&mut self, project: &ForgeProject) {
        self.refactor_error = None;
        let module = self.rename_module.trim();
        let old_name = self.rename_old.trim();
        let new_name = self.rename_new.trim();
        if module.is_empty() || old_name.is_empty() || new_name.is_empty() {
            self.rename_preview = None;
            self.refactor_error =
                Some("Module, old symbol, and new symbol must all be non-empty.".into());
            return;
        }
        let token = format!(
            "wb-rename-{}-{}-r{}",
            old_name, new_name, project.revision.seq
        );
        match plan_cross_file_rename(project, module, old_name, new_name, token) {
            Ok(preview) => {
                self.refactor_status = format!(
                    "Preview `{}` -> `{}` across {} file(s) ({} refs)",
                    preview.old_name,
                    preview.new_name,
                    preview.affected_files.len(),
                    preview.references.len()
                );
                self.rename_preview = Some(WorkbenchRenamePreview {
                    old_name: preview.old_name,
                    new_name: preview.new_name,
                    target_module: preview.target_module,
                    affected_files: preview.affected_files,
                    reference_count: preview.references.len(),
                    changeset: preview.changeset,
                });
            }
            Err(e) => {
                self.rename_preview = None;
                self.refactor_error = Some(e.to_string());
            }
        }
    }

    pub fn apply_rename(&mut self, session: &mut ForgeAppSession) {
        self.refactor_error = None;
        let Some(preview) = self.rename_preview.take() else {
            self.refactor_error = Some("No cross-file rename preview staged.".into());
            return;
        };
        match session.project.apply_changeset(&preview.changeset, None) {
            Ok(rev) => {
                let _ = session.restart_live_session_public();
                self.refactor_status = format!(
                    "Applied `{}` -> `{}` across {} file(s) (r{})",
                    preview.old_name,
                    preview.new_name,
                    preview.affected_files.len(),
                    rev.seq
                );
                self.sync_from_project(&session.project);
            }
            Err(e) => {
                self.refactor_error = Some(e.to_string());
            }
        }
    }

    pub fn import_asset(
        &mut self,
        session: &mut ForgeAppSession,
        live_assets: &mut AssetGenerationManager,
    ) {
        self.asset_error = None;
        let src_path = self.asset_source_path.trim();
        if src_path.is_empty() {
            self.asset_error = Some("Enter a source file path before importing.".into());
            return;
        }
        let bytes = match fs::read(src_path) {
            Ok(b) => b,
            Err(e) => {
                self.asset_error = Some(format!("Cannot read `{src_path}`: {e}"));
                return;
            }
        };
        let rel_path = self.asset_rel_path.trim().to_string();
        let req = AssetImportRequest {
            rel_path: rel_path.clone(),
            object_key: Some(rel_path.clone()),
            kind: self.asset_kind,
            bytes,
            license: self.asset_license.trim().to_string(),
            commit_token: format!("wb-asset-r{}", session.project.revision.seq),
        };
        match AssetWorkbench::import_asset(&mut session.project, Some(live_assets), &req, None) {
            Ok(receipt) => {
                if let Some(AssetCompletionOutcome::Activated { generation, .. }) =
                    receipt.live_outcome
                {
                    self.tracked_generations
                        .insert(receipt.rel_path.clone(), generation);
                }
                self.last_imported_rel = Some(receipt.rel_path.clone());
                self.asset_status = format!(
                    "Imported `{}` ({} bytes, r{})",
                    receipt.rel_path, receipt.byte_len, receipt.revision.seq
                );
                self.sync_from_project(&session.project);
            }
            Err(e) => {
                self.asset_error = Some(e.to_string());
            }
        }
    }

    pub fn undo_last_asset(
        &mut self,
        session: &mut ForgeAppSession,
        live_assets: &mut AssetGenerationManager,
    ) {
        self.asset_error = None;
        let rel = self.last_imported_rel.clone();
        match AssetWorkbench::undo_last_asset(
            &mut session.project,
            Some(live_assets),
            rel.as_deref(),
            rel.as_deref(),
        ) {
            Ok(out) => {
                if let Some(r) = rel.as_ref() {
                    if session.project.asset_files.contains_key(r) {
                        let next_gen = self.tracked_generations.get(r).copied().unwrap_or(0) + 1;
                        self.tracked_generations.insert(r.clone(), next_gen);
                    } else {
                        self.tracked_generations.remove(r);
                    }
                }
                self.asset_status = format!("Undid asset revision -> r{}", out.revision.seq);
                self.sync_from_project(&session.project);
            }
            Err(e) => {
                self.asset_error = Some(e.to_string());
            }
        }
    }

    pub fn insert_glb_asset(
        &mut self,
        session: &mut ForgeAppSession,
        idx: usize,
    ) -> Option<String> {
        self.asset_error = None;
        if session.dispatcher.mode == InteractionMode::Play {
            self.asset_error = Some("Cannot insert 3D asset during Play mode.".into());
            return None;
        }
        if session.live.profile != ProjectProfileKind::View3d {
            self.asset_error = Some("Insert 3D is only available in `view-3d` projects.".into());
            return None;
        }
        let Some(asset_rel) = self.assets.get(idx).map(|a| a.rel_path.clone()) else {
            self.asset_error = Some("Selected GLB asset index out of range.".into());
            return None;
        };
        let lower = asset_rel.to_ascii_lowercase();
        if !lower.ends_with(".glb") && !lower.ends_with(".gltf") {
            self.asset_error = Some(format!(
                "Asset `{asset_rel}` is not a `.glb`/`.gltf` model."
            ));
            return None;
        }
        let target_rel = if session.project.source_files.contains_key("src/main.at") {
            "src/main.at".to_string()
        } else {
            match session
                .project
                .source_files
                .keys()
                .find(|k| !k.starts_with(".forge/") && k.ends_with(".at") && *k != "pac.at")
                .cloned()
            {
                Some(r) => r,
                None => {
                    self.asset_error = Some("No editable `.at` source file found.".into());
                    return None;
                }
            }
        };
        let orig_src = session.project.source_files.get(&target_rel).cloned()?;
        let Some(insert_pos) = find_view3d_closing_brace(&orig_src) else {
            self.asset_error = Some(format!(
                "Cannot locate `view-3d {{ ... }}` block inside `{target_rel}`."
            ));
            return None;
        };

        let existing =
            forge_runtime::gltf_asset::declared_primitive3d_names(&session.project.source_files);
        let raw_stem = Path::new(&asset_rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("glb_model");
        let mut base_ident: String = raw_stem
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if base_ident.is_empty()
            || base_ident
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
        {
            base_ident = format!("m_{base_ident}");
        }
        let mut inst_name = base_ident.clone();
        let mut suffix = 2usize;
        while existing.iter().any(|n| n == &inst_name) {
            inst_name = format!("{base_ident}_{suffix}");
            suffix += 1;
        }

        let snippet = format!(
            "\n        // @glb {inst_name} {asset_rel}\n        primitive3d {inst_name} {{\n            kind: \"box\"\n            width: 1.0\n            height: 1.0\n            depth: 1.0\n            position: (0.0, 1.0, 0.0)\n            scale: (1.0, 1.0, 1.0)\n            color: (1.0, 1.0, 1.0)\n        }}\n"
        );
        let mut new_src = String::with_capacity(orig_src.len() + snippet.len());
        new_src.push_str(&orig_src[..insert_pos]);
        if !new_src.ends_with('\n') {
            new_src.push('\n');
        }
        new_src.push_str(&snippet);
        new_src.push_str(&orig_src[insert_pos..]);

        let mut candidate_files = session.project.source_files.clone();
        candidate_files.insert(target_rel.clone(), new_src.clone());
        if let Err(err) = SourceIndex::build(
            &session.project.revision.project_id,
            session.project.revision.seq + 1,
            &candidate_files,
        ) {
            self.asset_error = Some(format!("Insert 3D parse validation failed: {err}"));
            return None;
        }
        if let Err(diags) = LanguagePort::verify_project(&candidate_files) {
            if !diags.is_empty() {
                self.asset_error = Some(format!(
                    "Insert 3D verification failed: {}",
                    diags[0].message
                ));
                return None;
            }
        }

        let cs = Changeset {
            base_revision: session.project.revision.clone(),
            edits: vec![FileEdit {
                rel_path: target_rel.clone(),
                kind: FileEditKind::Modify,
                new_bytes: new_src.into_bytes(),
                expected_base_sha: Some(sha256_bytes_hex(orig_src.as_bytes())),
            }],
            assets: Vec::new(),
            description: format!("Insert 3D GLB `{inst_name}` from `{asset_rel}`"),
            commit_token: format!("wb-insert-3d-r{}-{inst_name}", session.project.revision.seq),
        };
        match session.project.apply_changeset(&cs, None) {
            Ok(rev) => {
                let _ = session.restart_live_session_public();
                self.asset_status =
                    format!("Inserted `{inst_name}` from `{asset_rel}` (r{})", rev.seq);
                self.sync_from_project(&session.project);
                Some(inst_name)
            }
            Err(e) => {
                self.asset_error = Some(e.to_string());
                None
            }
        }
    }
}

fn find_view3d_closing_brace(src: &str) -> Option<usize> {
    let idx = src.find("view-3d")?;
    let brace_rel = src[idx..].find('{')?;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in src[idx + brace_rel..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_string {
            match ch {
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(idx + brace_rel + offset);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = include_str!("../../../fixtures/plan001/counter/src/front/app.at");
    const FILE: &str = "src/front/app.at";
    const ASSET: &str = "assets/tile.bin";

    fn project_dir(root: &Path) {
        fs::create_dir_all(root.join("src/front")).unwrap();
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(root.join(FILE), APP).unwrap();
        fs::write(root.join(ASSET), b"icon").unwrap();
    }

    #[test]
    fn plan044_hidden_editor_cannot_overwrite_a_changed_source_on_reopen() {
        let dir = tempfile::tempdir().unwrap();
        project_dir(dir.path());
        let file = dir.path().join(FILE);
        let mut session = ForgeAppSession::open(dir.path()).unwrap();
        let mut ui = WorkbenchUiState {
            open: true,
            ..Default::default()
        };
        ui.sync_visible_panels(&mut session, None);
        let mut clean = ui.clone();
        let draft = APP.replace("Counter:", "Draft:");
        ui.set_editor_buffer(draft.clone());
        ui.open = false;
        let seq = session.project.revision.seq;
        let current = APP.replace("Counter:", "New:");
        fs::write(&file, &current).unwrap();
        session.project.reload_from_disk().unwrap();
        assert_eq!(session.project.revision.seq, seq);
        assert!(!clean.save_source_editor(&mut session).unwrap());
        assert!(!ui.save_source_editor(&mut session).unwrap());
        ui.open = true;
        ui.sync_visible_panels(&mut session, None);
        assert!(!ui.save_source_editor(&mut session).unwrap());
        assert!(ui.editor_error.as_deref().unwrap().contains("changed"));
        assert!(ui.editor_dirty);
        assert_eq!(ui.editor_buffer, draft);
        assert_eq!(fs::read_to_string(&file).unwrap(), current);
        assert_eq!(session.project.revision.seq, seq);

        ui.revert_editor(&session.project);
        assert_eq!(ui.editor_buffer, current);
        let updated = current.replace("New:", "Saved:");
        ui.set_editor_buffer(updated.clone());
        assert!(ui.save_source_editor(&mut session).unwrap());
        assert_eq!(fs::read_to_string(file).unwrap(), updated);
        assert!(!ui.editor_dirty);
        session.close();
    }

    #[test]
    fn plan047_hidden_workbench_defers_refresh_and_preserves_drafts() {
        let dir = tempfile::tempdir().unwrap();
        project_dir(dir.path());
        let mut session = ForgeAppSession::open(dir.path()).unwrap();
        let mut ui = WorkbenchUiState::default();
        assert!(!ui.sync_visible_panels(&mut session, None));
        assert_eq!((ui.cache.file_builds, ui.cache.asset_builds), (0, 0));
        ui.open = true;
        for _ in 0..16 {
            assert!(ui.sync_visible_panels(&mut session, None));
        }
        assert_eq!((ui.cache.file_builds, ui.cache.asset_builds), (1, 1));
        assert_eq!(ui.cache.asset_hashes, 0);
        assert_eq!(ui.files[0].symbols, ["App"]);
        assert!(!ui.hierarchy_nodes.is_empty());
        ui.set_editor_buffer("unfinished draft".into());
        ui.memory_new_draft = "memory draft".into();
        ui.open = false;
        let seq = session.project.revision.seq;
        let next = format!("// externally edited\n{APP}");
        fs::write(dir.path().join(FILE), &next).unwrap();
        session.project.reload_from_disk().unwrap();
        assert_eq!(session.project.revision.seq, seq);
        assert!(!ui.sync_visible_panels(&mut session, None));
        assert_eq!(ui.cache.file_builds, 1);
        ui.open = true;
        assert!(ui.sync_visible_panels(&mut session, None));
        assert_eq!((ui.cache.file_builds, ui.cache.asset_builds), (2, 1));
        assert!(ui.files[0]
            .preview_snippet
            .starts_with("// externally edited"));
        assert_eq!(ui.editor_buffer, "unfinished draft");
        assert_eq!(ui.memory_new_draft, "memory draft");
        ui.revert_editor(&session.project);
        assert_eq!(ui.editor_buffer, next);
        session.set_mode(InteractionMode::Play);
        assert!(!ui.sync_visible_panels(&mut session, None));
        session.close();
    }

    #[test]
    fn plan047_asset_cache_tracks_generations_and_direct_tool_writes() {
        let dir = tempfile::tempdir().unwrap();
        project_dir(dir.path());
        let mut project = ForgeProject::open(dir.path()).unwrap();
        let mut ui = WorkbenchUiState::default();
        ui.sync_from_project(&project);
        let original = project.revision.clone();
        assert_eq!(ui.assets[0].sha256_prefix, &original.assets[ASSET][..12]);
        for generation in [1, 2] {
            ui.tracked_generations.insert(ASSET.into(), generation);
            ui.sync_from_project(&project);
            assert_eq!(ui.assets[0].live_generation, Some(generation));
        }
        ui.tracked_generations.remove(ASSET);
        ui.sync_from_project(&project);
        assert_eq!(ui.assets[0].live_generation, None);
        assert_eq!(ui.cache.asset_builds, 1);
        assert_eq!(ui.cache.asset_hashes, 0);
        assert_eq!(ui.cache.file_builds, 1);
        let changed = b"hero";
        ui.note_asset_write(&project, ASSET, changed);
        project.asset_files.insert(ASSET.into(), changed.to_vec());
        ui.sync_from_project(&project);
        assert_eq!(ui.assets[0].sha256_prefix, &sha256_bytes_hex(changed)[..12]);
        assert_eq!(project.revision, original);
        let builds = ui.cache.asset_builds;
        for _ in 0..16 {
            ui.sync_from_project(&project);
        }
        assert_eq!(ui.cache.asset_builds, builds);
        assert_eq!(ui.cache.asset_hashes, 1);

        fs::write(dir.path().join(ASSET), b"redo").unwrap();
        project.reload_from_disk().unwrap();
        assert_eq!(original.seq, project.revision.seq);
        ui.sync_from_project(&project);
        assert_eq!(
            ui.assets[0].sha256_prefix,
            &project.revision.assets[ASSET][..12]
        );
        assert!(ui.cache.writes.is_empty());
        assert_eq!(ui.cache.asset_hashes, 1);
    }

    #[test]
    fn plan047_reload_discards_tool_digests_even_when_revision_is_identical() {
        let dir = tempfile::tempdir().unwrap();
        project_dir(dir.path());
        let mut project = ForgeProject::open(dir.path()).unwrap();
        let original = project.revision.clone();
        let mut ui = WorkbenchUiState::default();
        ui.sync_from_project(&project);

        // A tool saved another four-byte value, then an external restore put
        // the original file back. Neither the revision nor file sizes differ.
        for reopen in [false, true] {
            ui.note_asset_write(&project, ASSET, b"hero");
            project.asset_files.insert(ASSET.into(), b"hero".to_vec());
            ui.sync_from_project(&project);
            assert_eq!(ui.assets[0].sha256_prefix, &sha256_bytes_hex(b"hero")[..12]);
            if reopen {
                project = ForgeProject::open(dir.path()).unwrap();
            } else {
                project.reload_from_disk().unwrap();
            }
            assert_eq!(project.revision, original);
            ui.sync_from_project(&project);
            assert_eq!(ui.assets[0].sha256_prefix, &original.assets[ASSET][..12]);
            assert!(ui.cache.writes.is_empty());
            let builds = ui.cache.asset_builds;
            ui.sync_from_project(&project);
            assert_eq!(ui.cache.asset_builds, builds);
        }
        // A hidden drawer may not have built a single snapshot before reload.
        let mut hidden = WorkbenchUiState::default();
        hidden.note_asset_write(&project, ASSET, b"hero");
        project.asset_files.insert(ASSET.into(), b"hero".to_vec());
        project.reload_from_disk().unwrap();
        hidden.sync_from_project(&project);
        assert_eq!(
            hidden.assets[0].sha256_prefix,
            &original.assets[ASSET][..12]
        );
        assert_eq!(hidden.cache.asset_hashes, 1);
        assert_eq!(ui.cache.asset_hashes, 2);
    }

    #[test]
    fn plan047_project_switch_isolates_equal_ids_and_revisions() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a/game");
        let b = dir.path().join("b/game");
        project_dir(&a);
        project_dir(&b);
        let mut first = ForgeProject::open(&a).unwrap();
        let second = ForgeProject::open(&b).unwrap();
        assert_eq!(first.revision, second.revision);
        let mut ui = WorkbenchUiState::default();
        ui.sync_from_project(&first);
        ui.note_asset_write(&first, ASSET, b"mine");
        first.asset_files.insert(ASSET.into(), b"mine".to_vec());
        ui.tracked_generations.insert(ASSET.into(), 4);
        ui.sync_from_project(&first);
        ui.sync_from_project(&second);
        assert_eq!(ui.cache.file_builds, 2);
        assert_eq!(
            ui.assets[0].sha256_prefix,
            &second.revision.assets[ASSET][..12]
        );
        assert_eq!(ui.assets[0].live_generation, None);
        assert!(ui.cache.writes.is_empty());
    }
}
